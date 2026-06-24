from __future__ import annotations

from home_player.models import Capability

_VOCAB = Capability.all()


def parse_client_capabilities(header_value: str | None) -> set[str]:
    """Parse the X-Client-Capabilities header into a capability set.

    Missing/empty header => full legacy capability set (all of them), so the
    legacy QML client (which sends no header) keeps every action.
    Unknown tokens are ignored. The universally-supported "details" capability
    is ALWAYS injected into the returned set — it opens the in-UI detail
    overlay and never depends on the client announcing it.
    """
    if header_value is None or not header_value.strip():
        return Capability.all()
    tokens = (t.strip().lower() for t in header_value.split(","))
    caps = {t for t in tokens if t in _VOCAB}
    caps.add(Capability.DETAILS.value)
    return caps
