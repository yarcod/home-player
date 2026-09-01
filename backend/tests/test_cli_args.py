from pathlib import Path
from unittest.mock import patch

from home_player.main import DEFAULT_CONFIG_PATH, cli, parse_args


class TestParseArgs:
    def test_config_defaults_to_default_path(self):
        assert parse_args([]).config == DEFAULT_CONFIG_PATH

    def test_config_accepts_explicit_path(self):
        args = parse_args(["--config", "/etc/home-player/config.yaml"])
        assert args.config == Path("/etc/home-player/config.yaml")


class TestCli:
    def test_cli_passes_explicit_config_to_build_app(self):
        with patch("home_player.main.build_app") as build_app, patch("uvicorn.run"):
            cli(["--config", "/etc/home-player/config.yaml"])
        build_app.assert_called_once_with(Path("/etc/home-player/config.yaml"))

    def test_cli_without_args_uses_default_path(self):
        """The packaged entry point takes no arguments today; that must keep working."""
        with patch("home_player.main.build_app") as build_app, patch("uvicorn.run"):
            cli([])
        build_app.assert_called_once_with(DEFAULT_CONFIG_PATH)
