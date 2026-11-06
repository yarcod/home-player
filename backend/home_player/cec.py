"""The TV's power over HDMI-CEC, through the kernel's CEC adapter and cec-ctl.

Some outputs carry CEC even where HDMI ports do not: Intel's DisplayPort
output tunnels it, and the kernel offers it as /dev/cecN. The adapter has to
claim a logical address before it can send anything, and that claim does not
survive a reboot, so each request makes sure of it first.
"""

from __future__ import annotations

import asyncio
import logging
import re
from collections.abc import Awaitable, Callable
from typing import Literal

from pydantic import BaseModel

logger = logging.getLogger(__name__)

# What a cec-ctl call may take. Sending one message to the TV takes ~120 ms;
# a claim polls the bus for a free address and takes longer.
_TIMEOUT_SECONDS = 5.0

# Asking the TV whether it is on answers a key press, which must not wait on a
# TV that does not answer. Read at call time, so tests can shorten it.
_STATE_TIMEOUT_SECONDS = 2.0

# Over DisplayPort the adapter can hold no address until the link is back,
# which comes a second or two after the box wakes; the key that woke it asks
# for the TV before that. Keep claiming for this long, this often.
_LINK_WAIT_SECONDS = 10.0
_RETRY_EVERY_SECONDS = 0.5

# Transmit results cec-ctl prints for a message nobody took.
_FAILED = ("Not Acknowledged", "Arbitration Lost", "Low Drive", "Timeout", "Aborted")


class CecConfig(BaseModel):
    device: str  # e.g. /dev/cec0
    # What the TV lists this box as among its sources.
    osd_name: str = "HomePlayer"
    command: str = "cec-ctl"


class CecError(Exception):
    """The TV could not be reached over CEC."""


Runner = Callable[[list[str]], Awaitable[tuple[int, str]]]
PowerState = Literal["on", "standby", "unknown"]

# The TV's Report Power Status, as cec-ctl names it. A TV on its way to a
# state counts as being there.
_POWER = {"on": "on", "to-on": "on", "standby": "standby", "to-standby": "standby"}


def parse_power(output: str) -> PowerState:
    """The power state in the TV's answer; unknown when there was none."""
    found = re.search(r"pwr-state:\s*([a-z-]+)", output)
    return _POWER.get(found.group(1), "unknown") if found else "unknown"


def parse_status(output: str) -> tuple[bool, str | None]:
    """Whether the adapter has a logical address, and its physical address
    (None while the TV is unplugged or the output is unreadable)."""
    mask = re.search(r"Logical Address Mask\s*:\s*0x([0-9a-fA-F]+)", output)
    claimed = mask is not None and int(mask.group(1), 16) != 0
    phys = re.search(r"Physical Address\s*:\s*([0-9a-f]\.[0-9a-f]\.[0-9a-f]\.[0-9a-f])", output)
    address = phys.group(1) if phys and phys.group(1) != "f.f.f.f" else None
    return claimed, address


async def _run(command: str, args: list[str]) -> tuple[int, str]:
    try:
        proc = await asyncio.create_subprocess_exec(
            command,
            *args,
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.STDOUT,
        )
    except OSError as exc:
        raise CecError(f"cannot run {command}: {exc}") from exc
    try:
        out, _ = await asyncio.wait_for(proc.communicate(), _TIMEOUT_SECONDS)
    except TimeoutError as exc:
        proc.kill()
        await proc.wait()
        raise CecError(f"{command} did not finish") from exc
    except asyncio.CancelledError:
        # Given up on from outside (a state query out of time): no stray cec-ctl.
        proc.kill()
        raise
    return proc.returncode or 0, out.decode(errors="replace")


class CecTv:
    def __init__(self, config: CecConfig, run: Runner | None = None):
        self._config = config
        self._run = run or (lambda args: _run(config.command, args))
        # One conversation with the adapter at a time: a claim racing a send
        # would have the send go out with no address.
        self._lock = asyncio.Lock()

    @property
    def config(self) -> CecConfig:
        return self._config

    def _args(self, *rest: str) -> list[str]:
        return ["-d", self._config.device, *rest]

    async def _ready(self) -> str | None:
        """Claim a logical address if there is none, waiting for a link that is
        still coming back; the physical address."""
        _, out = await self._run(self._args())
        claimed, phys = parse_status(out)
        loop = asyncio.get_running_loop()
        deadline = loop.time() + _LINK_WAIT_SECONDS
        while not claimed:
            code, out = await self._run(self._args("--playback", "--osd-name", self._config.osd_name))
            _, status = await self._run(self._args())
            claimed, phys = parse_status(status)
            if claimed or loop.time() >= deadline:
                break
            await asyncio.sleep(_RETRY_EVERY_SECONDS)
        if not claimed:
            # No address while the TV holds no physical address, as some do in
            # standby. Still try: whether the message goes out is the test.
            logger.warning("CEC: the adapter has no address after claiming one: %s", out.strip())
        return phys

    async def _send(self, *message: str) -> None:
        code, out = await self._run(self._args("--to", "0", *message))
        if code != 0 or any(f in out for f in _FAILED):
            raise CecError(f"the TV did not take {message[0]}: {out.strip()}")

    async def power(self, action: Literal["on", "off"]) -> None:
        async with self._lock:
            phys = await self._ready()
            if action == "off":
                await self._send("--standby")
                return
            await self._send("--image-view-on")
            # Image View On wakes the TV; Active Source makes it show this box
            # rather than whatever input it was last on.
            # The TV is on by now, so a TV that ignores this is no failure.
            if phys is not None:
                try:
                    await self._send("--active-source", f"phys-addr={phys}")
                except CecError as exc:
                    logger.warning("CEC: %s", exc)

    async def power_state(self) -> PowerState:
        """Whether the TV is on; unknown when it does not say in time."""
        try:
            return await asyncio.wait_for(self._power_state(), _STATE_TIMEOUT_SECONDS)
        except (CecError, TimeoutError) as exc:
            logger.info("CEC: no power state from the TV: %s", exc or "timed out")
            return "unknown"

    async def _power_state(self) -> PowerState:
        async with self._lock:
            await self._ready()
            code, out = await self._run(self._args("--to", "0", "--give-device-power-status"))
        if code != 0:
            raise CecError(out.strip())
        return parse_power(out)
