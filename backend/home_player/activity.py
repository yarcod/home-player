"""Whether anyone is watching, so unattended maintenance can wait.

The rule: a session is someone watching while it reports and is not left
paused. The player reports progress every 10 s, paused or not, so
- a session silent for SESSION_STALE_SECONDS has gone away without saying
  "stopped" (tab closed, box rebooted, browser killed), and
- a session that has been paused for PAUSED_IDLE_SECONDS is a film left on
  pause, not a viewer; it counts again the moment it plays.
A short pause (the phone rang) still counts as watching.
"""

# Twelve missed reports.
SESSION_STALE_SECONDS = 120
PAUSED_IDLE_SECONDS = 600


class PlaybackActivity:
    """Playback sessions that are reporting, playing or only briefly paused."""

    def __init__(self) -> None:
        self._last_seen: dict[str, float] = {}
        # When each session's current pause began; absent while it plays.
        self._paused_since: dict[str, float] = {}

    def note(self, event: str, session: str, now: float, paused: bool = False) -> None:
        if event == "stopped":
            self._last_seen.pop(session, None)
            self._paused_since.pop(session, None)
            return
        self._last_seen[session] = now
        if paused:
            self._paused_since.setdefault(session, now)
        else:
            self._paused_since.pop(session, None)

    def active(self, now: float) -> bool:
        self._last_seen = {
            s: t for s, t in self._last_seen.items() if now - t <= SESSION_STALE_SECONDS
        }
        self._paused_since = {
            s: t for s, t in self._paused_since.items() if s in self._last_seen
        }
        return any(
            now - self._paused_since.get(s, now) < PAUSED_IDLE_SECONDS
            for s in self._last_seen
        )
