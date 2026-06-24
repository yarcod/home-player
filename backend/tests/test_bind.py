from home_player.config import BackendConfig


class TestBackendBind:
    def test_default_is_loopback_not_wildcard(self):
        cfg = BackendConfig()
        assert cfg.host == "127.0.0.1"
        assert cfg.host != "0.0.0.0"

    def test_accepts_non_loopback_interface(self):
        cfg = BackendConfig(host="10.42.0.1", port=9600)
        assert cfg.host == "10.42.0.1"

    def test_bind_summary_mentions_host_and_port(self):
        cfg = BackendConfig(host="10.42.0.1", port=9600)
        s = cfg.bind_summary()
        assert "10.42.0.1" in s
        assert "9600" in s
