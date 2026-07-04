"""Cross-repo wire contract: the daemon's JSON shape must still map the way
`derive_phase` expects.

The golden string below is copied VERBATIM from the Go daemon's own marshal
test (`TestDocJSONShape`) at:
    /home/daniele/Repos/gpu-manager/internal/state/state_test.go

If that test's golden string changes, re-copy it here so this test keeps
proving that our `derive_phase` mapping still agrees with the daemon's actual
wire format, not just our own fixtures.
"""

import json

from home_player.launch import derive_phase

# Verbatim from state_test.go's `want` (the four Go string-literal pieces
# concatenated, exactly as `+`-joined in the source).
DAEMON_GOLDEN_DOC = (
    '{"seq":7,"gpu":{"layout_profile":"Q-8C","slices":[{"uuid":"u1","vm":"gaming-1"},{"uuid":"u2"}]},'
    '"vms":[{"name":"gaming-1","vmid":201,"power":"running","session":"active","slice":"u1","sunshine_reachable":true}],'
    '"claims":[{"vm":"gaming-1","profile":"Q-12C","tier":"game","status":"pending",'
    '"reason":"blocked by active session on gaming-2","blocked_by_active":["gaming-2"]}]}'
)


def test_derive_phase_matches_daemon_golden_wire_shape():
    doc = json.loads(DAEMON_GOLDEN_DOC)
    assert derive_phase(doc, "gaming-1") == (
        "pending_confirmation",
        "blocked by active session on gaming-2",
        ["gaming-2"],
    )
