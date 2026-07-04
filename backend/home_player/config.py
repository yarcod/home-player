from __future__ import annotations

import logging
import re
import subprocess
from pathlib import Path

import yaml
from pydantic import BaseModel, Field

logger = logging.getLogger(__name__)

_OP_PATTERN = re.compile(r"\$\{(op://[^}]+)\}")


def _op_read(ref: str) -> str:
    result = subprocess.run(
        ["op", "read", ref, "--no-newline"],
        capture_output=True,
        text=True,
        check=True,
    )
    return result.stdout


def resolve_secrets(value: str) -> str:
    """Replace ${op://...} references with 1Password CLI values."""
    if "${op://" not in value:
        return value

    def _replace(match: re.Match) -> str:
        ref = match.group(1)
        try:
            return _op_read(ref)
        except (FileNotFoundError, subprocess.CalledProcessError) as e:
            logger.warning("Could not resolve 1Password ref %s: %s", ref, e)
            return match.group(0)

    return _OP_PATTERN.sub(_replace, value)


def _resolve_secrets_recursive(obj):
    if isinstance(obj, str):
        return resolve_secrets(obj)
    if isinstance(obj, dict):
        return {k: _resolve_secrets_recursive(v) for k, v in obj.items()}
    if isinstance(obj, list):
        return [_resolve_secrets_recursive(v) for v in obj]
    return obj


class BackendConfig(BaseModel):
    # Bind to loopback by default. For remote/IPID reach, set host to the
    # IPID-provided interface address (never 0.0.0.0 by default; the operator
    # or IPID chooses the interface explicitly). See backend/docs/bind-interface.md.
    host: str = "127.0.0.1"
    port: int = 9600

    def bind_summary(self) -> str:
        return f"{self.host}:{self.port}"


class RowsConfig(BaseModel):
    order: list[str] = Field(default_factory=lambda: [
        "favorites",
        "continue-watching",
        "up-next",
        "recently-added-movies",
        "recently-added-episodes",
        "games",
        "upcoming-episodes",
        "upcoming-movies",
        "apps",
        "genre:*",
    ])


class GpuManagerConfig(BaseModel):
    """Connection to the gpu-manager daemon on the Proxmox host."""

    url: str
    vm_map: dict[str, str] = {}
    default_profile: str = "Q-8C"


class AppConfig(BaseModel):
    backend: BackendConfig = Field(default_factory=BackendConfig)
    providers: dict[str, dict] = Field(default_factory=dict)
    rows: RowsConfig = Field(default_factory=RowsConfig)
    gpu_manager: GpuManagerConfig | None = None


def load_config(path: Path) -> AppConfig:
    if not path.exists():
        logger.warning("Config file %s not found, using defaults", path)
        return AppConfig()
    raw = yaml.safe_load(path.read_text()) or {}
    resolved = _resolve_secrets_recursive(raw)
    return AppConfig(**resolved)
