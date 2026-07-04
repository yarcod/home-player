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
