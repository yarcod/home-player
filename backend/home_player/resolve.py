from __future__ import annotations

from home_player.models import Action, Item, Row


def resolve_item(item: Item, capabilities: set[str]) -> Item | None:
    """Resolve an item's ordered candidates to the single best action for a client.

    Returns a copy whose `action` is the first candidate the client supports and
    whose `actions` list is cleared (clients never see candidates). Returns None
    if no candidate matches. Items with no candidates (not yet migrated) pass
    through unchanged so migration can be incremental.
    """
    if not item.actions:
        return item
    for candidate in item.actions:
        if candidate.requires in capabilities:
            return item.model_copy(update={
                "action": Action(type=candidate.type, value=candidate.value),
                "actions": [],
            })
    return None


def resolve_rows(rows: list[Row], capabilities: set[str]) -> list[Row]:
    """Resolve every item in every row for a client; drop unmatched items and
    hide rows that become empty."""
    resolved: list[Row] = []
    for row in rows:
        items = [
            r for r in (resolve_item(i, capabilities) for i in row.items)
            if r is not None
        ]
        if not items:
            continue
        resolved.append(row.model_copy(update={"items": items}))
    return resolved
