"""Whether anyone is watching, so unattended maintenance can wait."""

# The player reports progress every 10 s; a session this quiet has gone away
# without saying "stopped" (tab closed, box rebooted).
SESSION_STALE_SECONDS = 300


class PlaybackActivity:
    """Playback sessions that have reported recently and not stopped."""

    def __init__(self) -> None:
        self._last_seen: dict[str, float] = {}

    def note(self, event: str, session: str, now: float) -> None:
        if event == "stopped":
            self._last_seen.pop(session, None)
        else:
            self._last_seen[session] = now

    def active(self, now: float) -> bool:
        self._last_seen = {
            s: t for s, t in self._last_seen.items() if now - t <= SESSION_STALE_SECONDS
        }
        return bool(self._last_seen)
