from __future__ import annotations

import logging
import os
import re
import subprocess
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path

import yaml
from pydantic import BaseModel, Field

from home_player.cec import CecConfig
from home_player.evening_lights import EveningConfig
from home_player.home_assistant import HomeAssistantConfig
from home_player.sunshine import SunshineConfig

logger = logging.getLogger(__name__)

_OP_PATTERN = re.compile(r"\$\{(op://[^}]+)\}")

# Secrets handed in by whoever started the process. The deployed backend has
# no 1Password to ask — nobody is signed in on a TV — so the deploy puts real
# values in the service environment and the config points at those instead.
_ENV_PATTERN = re.compile(r"\$\{env:([A-Za-z_][A-Za-z0-9_]*)\}")


# `op read` blocks indefinitely when the CLI wants an interactive unlock, which
# on a headless TV means the backend never finishes starting. Bound it: a secret
# we cannot fetch is a degraded feature, never a hung boot.
#
# Generous enough that a desktop-integration approval prompt can be answered, but
# note that flow cannot work unattended — a headless deployment wants
# OP_SERVICE_ACCOUNT_TOKEN, which resolves without prompting.
_OP_TIMEOUT_SECONDS = 30

# Enough to make the timeout a property of the config rather than of each
# reference in it, without spawning an unbounded number of CLI processes.
_MAX_OP_WORKERS = 8


def _op_read(ref: str) -> str:
    result = subprocess.run(
        ["op", "read", ref, "--no-newline"],
        capture_output=True,
        text=True,
        check=True,
        timeout=_OP_TIMEOUT_SECONDS,
    )
    return result.stdout


def _resolve_env(value: str) -> str:
    """Replace ${env:NAME} references with values from the environment."""
    if "${env:" not in value:
        return value

    def _replace(match: re.Match) -> str:
        name = match.group(1)
        found = os.environ.get(name)
        if found is None:
            logger.warning(
                "Environment variable %s is not set — leaving it unresolved", name
            )
            return match.group(0)
        return found

    return _ENV_PATTERN.sub(_replace, value)


def resolve_secrets(value: str, op_values: dict[str, str] | None = None) -> str:
    """Replace ${op://...} and ${env:NAME} references with their values.

    An unresolvable reference of either kind is left verbatim so the consuming
    config simply reads as unusable, rather than taking the whole backend down
    with it.

    `op_values` supplies references already fetched in one concurrent batch;
    anything missing from it is fetched here, so a lone string still resolves
    on its own.
    """
    value = _resolve_env(value)
    if "${op://" not in value:
        return value

    def _replace(match: re.Match) -> str:
        ref = match.group(1)
        if op_values is not None and ref in op_values:
            return op_values[ref]
        try:
            return _op_read(ref)
        except subprocess.TimeoutExpired:
            logger.warning(
                "1Password ref %s timed out after %ds (is `op` waiting for an "
                "interactive unlock?) — leaving it unresolved",
                ref,
                _OP_TIMEOUT_SECONDS,
            )
            return match.group(0)
        except (FileNotFoundError, subprocess.CalledProcessError) as e:
            logger.warning("Could not resolve 1Password ref %s: %s", ref, e)
            return match.group(0)

    return _OP_PATTERN.sub(_replace, value)


def _collect_op_refs(obj, out: set[str]) -> None:
    if isinstance(obj, str):
        out.update(_OP_PATTERN.findall(obj))
    elif isinstance(obj, dict):
        for value in obj.values():
            _collect_op_refs(value, out)
    elif isinstance(obj, list):
        for value in obj:
            _collect_op_refs(value, out)


def _fetch_op_refs(refs: set[str]) -> dict[str, str]:
    """Fetch every distinct reference in one concurrent batch.

    One at a time, a vault nobody has unlocked cost the full timeout for every
    reference in the file — most of a minute before the backend would answer.
    Fetched together the whole config costs one timeout, and a secret named in
    two places costs one lookup.

    A reference that cannot be fetched maps to its own verbatim text, so the
    substitution pass leaves it alone instead of trying again and paying the
    timeout a second time.
    """
    if not refs:
        return {}

    def verbatim(ref: str) -> str:
        return "${" + ref + "}"

    resolved: dict[str, str] = {}
    with ThreadPoolExecutor(max_workers=min(len(refs), _MAX_OP_WORKERS)) as pool:
        pending = {pool.submit(_op_read, ref): ref for ref in refs}
        for future in as_completed(pending):
            ref = pending[future]
            try:
                resolved[ref] = future.result()
            except subprocess.TimeoutExpired:
                logger.warning(
                    "1Password ref %s timed out after %ds (is `op` waiting for an "
                    "interactive unlock?) — leaving it unresolved",
                    ref,
                    _OP_TIMEOUT_SECONDS,
                )
                resolved[ref] = verbatim(ref)
            except (FileNotFoundError, subprocess.CalledProcessError) as e:
                logger.warning("Could not resolve 1Password ref %s: %s", ref, e)
                resolved[ref] = verbatim(ref)
    return resolved


def _resolve_secrets_recursive(obj, op_values: dict[str, str] | None = None):
    if isinstance(obj, str):
        return resolve_secrets(obj, op_values)
    if isinstance(obj, dict):
        return {k: _resolve_secrets_recursive(v, op_values) for k, v in obj.items()}
    if isinstance(obj, list):
        return [_resolve_secrets_recursive(v, op_values) for v in obj]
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


class SystemConfig(BaseModel):
    # Written by the HTPC's nightly updater; read to tell people when it stalls.
    update_state_path: str = "/var/lib/htpc-update/state.json"


class VoiceConfig(BaseModel):
    """Voice search: record the remote's mic here, transcribe with the box's whisper.cpp.

    A config that still carries the old `gateway_url`/`language` loads; both
    are ignored.
    """

    whisper_url: str = "http://127.0.0.1:8091"
    device_name: str = "BLE Remote"
    timeout_s: float = 8
    max_s: float = 8
    silence_s: float = 1
    # Nothing said within this long ends the recording.
    no_speech_s: float = 4


class AppConfig(BaseModel):
    backend: BackendConfig = Field(default_factory=BackendConfig)
    providers: dict[str, dict] = Field(default_factory=dict)
    rows: RowsConfig = Field(default_factory=RowsConfig)
    # Optional: enables /gaming/pair. Absent means Moonlight clients must be
    # paired by hand through Sunshine's web UI.
    sunshine: SunshineConfig | None = None
    gpu_manager: GpuManagerConfig | None = None
    system: SystemConfig = Field(default_factory=SystemConfig)
    # Optional: enables /home-assistant (TV power, receiver volume, and the
    # household's tagged entities). Absent means the UI hides that section.
    home_assistant: HomeAssistantConfig | None = None
    # Optional: drives the TV's power over HDMI-CEC, ahead of Home Assistant.
    # Absent means TV power goes through Home Assistant alone.
    cec: CecConfig | None = None
    # Optional: the living room dims for films and games started after dark.
    # Absent means no evening lighting; it also needs Home Assistant.
    evening_lights: EveningConfig | None = None
    # Optional: voice search from the remote's microphone. Absent disables it.
    voice: VoiceConfig | None = None


def load_config(path: Path) -> AppConfig:
    if not path.exists():
        logger.warning("Config file %s not found, using defaults", path)
        return AppConfig()
    raw = yaml.safe_load(path.read_text()) or {}
    op_refs: set[str] = set()
    _collect_op_refs(raw, op_refs)
    resolved = _resolve_secrets_recursive(raw, _fetch_op_refs(op_refs))
    return AppConfig(**resolved)
