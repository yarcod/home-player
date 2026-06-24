from home_player.capabilities import parse_client_capabilities
from home_player.models import Capability


class TestParseClientCapabilities:
    def test_missing_header_is_full_legacy_set(self):
        assert parse_client_capabilities(None) == Capability.all()

    def test_empty_header_is_full_legacy_set(self):
        assert parse_client_capabilities("") == Capability.all()
        assert parse_client_capabilities("   ") == Capability.all()

    def test_single_capability_always_includes_details(self):
        assert parse_client_capabilities("play_video") == {"play_video", "details"}

    def test_comma_separated_with_whitespace(self):
        assert parse_client_capabilities("play_video, exec ,dbus") == {
            "play_video", "exec", "dbus", "details"
        }

    def test_case_insensitive(self):
        assert parse_client_capabilities("PLAY_VIDEO,Exec") == {
            "play_video", "exec", "details"
        }

    def test_unknown_tokens_ignored(self):
        assert parse_client_capabilities("play_video,teleport,exec") == {
            "play_video", "exec", "details"
        }

    def test_only_unknown_tokens_still_has_details(self):
        assert parse_client_capabilities("teleport,blink") == {"details"}

    def test_details_always_injected_even_if_not_announced(self):
        # A client that announces only play_video still gets details.
        assert "details" in parse_client_capabilities("play_video")
