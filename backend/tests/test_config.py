import textwrap
from pathlib import Path
from unittest.mock import patch

from home_player.config import load_config, resolve_secrets


class TestResolveSecrets:
    def test_plain_string_unchanged(self):
        assert resolve_secrets("hello") == "hello"

    def test_op_reference_resolved(self):
        with patch("home_player.config._op_read", return_value="secret123"):
            result = resolve_secrets("${op://Vault/Item/field}")
            assert result == "secret123"

    def test_no_op_cli_returns_placeholder(self):
        with patch("home_player.config._op_read", side_effect=FileNotFoundError):
            result = resolve_secrets("${op://Vault/Item/field}")
            assert result == "${op://Vault/Item/field}"

    def test_embedded_op_reference_resolved(self):
        """C1 fix: embedded ${op://...} within a string should be resolved."""
        with patch("home_player.config._op_read", return_value="my-token"):
            result = resolve_secrets("Bearer ${op://Vault/token/value}")
            assert result == "Bearer my-token"

    def test_multiple_op_references_resolved(self):
        with patch("home_player.config._op_read", side_effect=["user", "pass"]):
            result = resolve_secrets("${op://V/user/f}:${op://V/pass/f}")
            assert result == "user:pass"

    def test_string_without_op_prefix_fast_path(self):
        assert resolve_secrets("no-secrets-here") == "no-secrets-here"


class TestLoadConfig:
    def test_load_minimal_config(self, tmp_path: Path):
        config_file = tmp_path / "config.yaml"
        config_file.write_text(textwrap.dedent("""\
            backend:
              host: 127.0.0.1
              port: 9600
            providers:
              jellyfin:
                url: http://192.168.1.101:8096
                api_token: test-token
                user_id: abc123
            rows:
              order:
                - continue-watching
        """))
        cfg = load_config(config_file)
        assert cfg.backend.port == 9600
        assert cfg.providers["jellyfin"]["url"] == "http://192.168.1.101:8096"
        assert cfg.rows.order == ["continue-watching"]

    def test_config_with_wish_notify_still_loads(self, tmp_path: Path):
        p = tmp_path / "config.yaml"
        p.write_text(textwrap.dedent("""\
            home_assistant:
              url: http://ha.local:8123
              token: t
              wish_notify:
                - notify.mobile_app_pixel_8
        """))
        cfg = load_config(p)
        assert cfg.home_assistant.url == "http://ha.local:8123"
        assert not hasattr(cfg.home_assistant, "wish_notify")

    def test_missing_file_returns_default(self, tmp_path: Path):
        cfg = load_config(tmp_path / "nonexistent.yaml")
        assert cfg.backend.port == 9600
        assert cfg.providers == {}

    def test_gpu_manager_config_parses(self, tmp_path: Path):
        p = tmp_path / "config.yaml"
        p.write_text(
            """
backend: {port: 9600}
gpu_manager:
  url: http://proxmox:8080
  vm_map: {gaming: gaming-1}
"""
        )
        cfg = load_config(p)
        assert cfg.gpu_manager is not None
        assert cfg.gpu_manager.url == "http://proxmox:8080"
        assert cfg.gpu_manager.vm_map == {"gaming": "gaming-1"}
        assert cfg.gpu_manager.default_profile == "Q-8C"

    def test_gpu_manager_config_absent_is_none(self, tmp_path: Path):
        p = tmp_path / "config.yaml"
        p.write_text("backend: {port: 9600}\n")
        assert load_config(p).gpu_manager is None


class TestOnePasswordResilience:
    def test_op_timeout_leaves_ref_unresolved_instead_of_hanging(self, monkeypatch):
        import subprocess

        from home_player.config import resolve_secrets

        def fake_run(*args, **kwargs):
            # `op` waiting on an interactive unlock: it would block forever.
            assert kwargs.get("timeout"), "op read must be bounded by a timeout"
            raise subprocess.TimeoutExpired(cmd="op", timeout=kwargs["timeout"])

        monkeypatch.setattr("home_player.config.subprocess.run", fake_run)

        ref = "${op://Infrastructure/Sunshine/password}"
        assert resolve_secrets(ref) == ref

    def test_unresolved_sunshine_password_makes_pairing_unusable_not_fatal(self, monkeypatch):
        import subprocess

        from home_player.config import resolve_secrets
        from home_player.sunshine import SunshineConfig

        monkeypatch.setattr(
            "home_player.config.subprocess.run",
            lambda *a, **k: (_ for _ in ()).throw(subprocess.TimeoutExpired("op", 10)),
        )
        pw = resolve_secrets("${op://Infrastructure/Sunshine/password}")
        cfg = SunshineConfig(host="192.168.1.172", username="admin", password=pw)
        # It is "set" but obviously not a real secret; the endpoint will 401 and
        # report PinRejected rather than the backend refusing to start.
        assert cfg.host == "192.168.1.172"


class TestEnvReferences:
    """Secrets from the environment, for deployments with no 1Password.

    The HTPC has nobody signed in, so every `op://` reference there costs a
    timeout and resolves to nothing. The deploy puts real values in the
    service environment instead, and the config points at those.
    """

    def test_env_reference_resolved(self, monkeypatch):
        monkeypatch.setenv("SEERR_API_TOKEN", "abc123")
        assert resolve_secrets("${env:SEERR_API_TOKEN}") == "abc123"

    def test_embedded_env_reference_resolved(self, monkeypatch):
        monkeypatch.setenv("TOKEN", "xyz")
        assert resolve_secrets("Bearer ${env:TOKEN}") == "Bearer xyz"

    def test_unset_variable_is_left_verbatim(self, monkeypatch):
        # Same contract as an unresolvable 1Password ref: the feature reads as
        # unconfigured rather than taking the backend down.
        monkeypatch.delenv("NOPE", raising=False)
        assert resolve_secrets("${env:NOPE}") == "${env:NOPE}"

    def test_env_and_op_resolve_in_one_string(self, monkeypatch):
        monkeypatch.setenv("USERNAME_VAR", "daniele")
        with patch("home_player.config._op_read", return_value="hunter2"):
            result = resolve_secrets("${env:USERNAME_VAR}:${op://V/pass/f}")
            assert result == "daniele:hunter2"

    def test_env_reference_needs_no_op_binary(self, monkeypatch):
        # The whole point: no subprocess, so nothing to time out.
        monkeypatch.setenv("TOKEN", "v")
        with patch("home_player.config._op_read", side_effect=AssertionError("op called")):
            assert resolve_secrets("${env:TOKEN}") == "v"


class TestConcurrentOpResolution:
    """One timeout for the whole config, not one per reference.

    Resolving sequentially made a locked vault cost 30s per reference, which
    was most of a minute before the backend would answer at all.
    """

    def _config(self, tmp_path: Path, refs: list[str]) -> Path:
        lines = "\n".join(
            f"  p{n}:\n    url: http://h\n    api_token: ${{{ref}}}"
            for n, ref in enumerate(refs)
        )
        f = tmp_path / "config.yaml"
        f.write_text("backend: {port: 9600}\nproviders:\n" + lines + "\n")
        return f

    def test_each_distinct_reference_is_fetched_once(self, tmp_path: Path):
        # The same secret named twice is one lookup, not two.
        cfg = self._config(tmp_path, ["op://V/a/f", "op://V/a/f", "op://V/b/f"])
        with patch("home_player.config._op_read", return_value="x") as read:
            load_config(cfg)
        assert sorted(c.args[0] for c in read.call_args_list) == ["op://V/a/f", "op://V/b/f"]

    def test_one_slow_reference_does_not_delay_the_others(self, tmp_path: Path):
        import time

        cfg = self._config(tmp_path, [f"op://V/i{n}/f" for n in range(4)])

        def slow(ref: str) -> str:
            time.sleep(0.4)
            return "v"

        with patch("home_player.config._op_read", side_effect=slow):
            started = time.monotonic()
            load_config(cfg)
            elapsed = time.monotonic() - started
        # Serial would be ~1.6s; concurrent is ~0.4s. Generous margin.
        assert elapsed < 1.0, f"took {elapsed:.2f}s — resolved sequentially?"

    def test_a_failing_reference_does_not_stop_the_rest(self, tmp_path: Path):
        cfg = self._config(tmp_path, ["op://V/bad/f", "op://V/good/f"])

        def selective(ref: str) -> str:
            if "bad" in ref:
                raise FileNotFoundError
            return "resolved"

        with patch("home_player.config._op_read", side_effect=selective):
            config = load_config(cfg)
        tokens = [p["api_token"] for p in config.providers.values()]
        # The good one resolved; the bad one reads as unconfigured.
        assert "resolved" in tokens
        assert "${op://V/bad/f}" in tokens
