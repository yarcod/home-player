from __future__ import annotations

import threading

from home_player.models import Row


class RowCache:
    """Thread-safe cache that stores rows keyed by provider, merges on read.

    Uses threading.Lock (not asyncio.Lock) for safety in case uvicorn runs
    multiple workers or cache is accessed from a sync context.
    """

    def __init__(self):
        self._lock = threading.Lock()
        self._by_provider: dict[str, list[Row]] = {}

    def update(self, provider_id: str, rows: list[Row]) -> None:
        with self._lock:
            self._by_provider[provider_id] = rows

    def get_all(
        self, *, order: list[str] | None = None, hide_empty: bool = False
    ) -> list[Row]:
        with self._lock:
            raw_rows = [row for rows in self._by_provider.values() for row in rows]

        # Merge rows with the same ID (e.g. desktop + waydroid both emit "apps")
        merged: dict[str, Row] = {}
        for row in raw_rows:
            if row.id in merged:
                existing = merged[row.id]
                merged[row.id] = Row(
                    id=row.id,
                    title=existing.title,
                    card_style=existing.card_style,
                    priority=min(existing.priority, row.priority),
                    items=existing.items + row.items,
                )
            else:
                merged[row.id] = row

        all_rows = list(merged.values())

        if hide_empty:
            all_rows = [r for r in all_rows if r.items]

        if order:
            order_map = {name: i for i, name in enumerate(order)}

            def sort_key(row: Row) -> tuple[int, int]:
                if row.id in order_map:
                    return (0, order_map[row.id])
                for pattern_idx, pattern in enumerate(order):
                    if pattern.endswith(":*"):
                        prefix = pattern[:-1]
                        if row.id.startswith(prefix):
                            return (0, len(order_map) + pattern_idx)
                return (1, row.priority)

            all_rows.sort(key=sort_key)
        else:
            all_rows.sort(key=lambda r: r.priority)

        return all_rows

    def get(self, row_id: str) -> Row | None:
        # Use get_all to benefit from merging
        for row in self.get_all():
            if row.id == row_id:
                return row
        return None
