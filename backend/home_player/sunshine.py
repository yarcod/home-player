from __future__ import annotations

import asyncio
import logging
import secrets

import httpx
from pydantic import BaseModel

logger = logging.getLogger(__name__)


class SunshineConfig(BaseModel):
    """Connection details for the Sunshine host we pair Moonlight clients against."""

    host: str
    port: int = 47990
    username: str = "admin"
    password: str = ""
    # Sunshine serves its API under a self-signed cert it generates on first run.
    # There is no CA to trust, so verification is off by default; the API is
    # LAN-only and the same trust posture as the rest of the gaming stack.
    verify_tls: bool = False

    @property
    def base_url(self) -> str:
        return f"https://{self.host}:{self.port}"

    def is_usable(self) -> bool:
        return bool(self.host and self.username and self.password)


class SunshineHost:
    """What Sunshine is doing, for launches to check before starting Moonlight.

    Moonlight hangs silently if asked to stream one app while another runs, which
    would read as a frozen loading screen, so this has to be known up front.
    """

    def __init__(self, config: SunshineConfig | None, client: httpx.AsyncClient | None = None):
        self._config = config
        self._client = client or httpx.AsyncClient(
            verify=bool(config and config.verify_tls), timeout=5
        )

    async def busy(self, vm_host: str) -> bool:
        """Whether an app is running. A VM that is off isn't running anything."""
        return await self.answer(vm_host) is True

    async def answer(self, vm_host: str) -> bool | None:
        """Whether an app is running, or None when Sunshine could not be asked.

        Only a reply is an answer: a timeout or a VM still booting says nothing
        about whether a game is running, so callers that must not mistake a
        network blip for "free" can tell the two apart.
        """
        host = self._config.host if self._config else vm_host
        try:
            # Plain HTTP and needs no pairing, unlike the rest of the protocol.
            resp = await self._client.get(f"http://{host}:47989/serverinfo")
        except httpx.HTTPError:
            return None
        return "SUNSHINE_SERVER_BUSY" in resp.text

    async def paired(self, device_name: str) -> bool | None:
        """Whether Sunshine lists `device_name` among its paired clients, or
        None when it could not be asked (no credentials, PC asleep, refused)."""
        if not (self._config and self._config.is_usable()):
            return None
        try:
            resp = await self._client.get(
                f"{self._config.base_url}/api/clients/list",
                auth=(self._config.username, self._config.password),
            )
            resp.raise_for_status()
            certs = resp.json().get("named_certs") or []
        except (httpx.HTTPError, ValueError):
            return None
        return any(c.get("name") == device_name for c in certs)

    async def close_app(self, vm_host: str, wait_seconds: float = 30.0, poll: float = 1.0) -> bool:
        """End the running app, and wait until Sunshine is free for the next."""
        if not (self._config and self._config.is_usable()):
            return False
        try:
            resp = await self._client.post(
                f"{self._config.base_url}/api/apps/close",
                auth=(self._config.username, self._config.password),
            )
            resp.raise_for_status()
        except httpx.HTTPError as exc:
            logger.warning("could not close the running app: %s", exc)
            return False
        deadline = asyncio.get_running_loop().time() + wait_seconds
        while await self.busy(vm_host):
            if asyncio.get_running_loop().time() > deadline:
                return False
            await asyncio.sleep(poll)
        return True


async def needs_pairing(host, device_name: str, wait: float = 30.0, poll: float = 2.0) -> bool:
    """Whether this box must pair before it streams. A PC that has just woken
    may not have Sunshine up yet, so an unanswered question is asked again for
    `wait` seconds; still unknown then, pair anyway: it's harmless when already
    paired, while streaming unpaired just fails."""
    loop = asyncio.get_running_loop()
    deadline = loop.time() + wait
    while True:
        answer = await host.paired(device_name)
        if answer is not None:
            return not answer
        if loop.time() >= deadline:
            return True
        await asyncio.sleep(poll)


def generate_pin() -> str:
    """A 4-digit PIN, the only format Moonlight accepts."""
    return f"{secrets.randbelow(10_000):04d}"


class PinRejected(Exception):
    """Sunshine accepted the request but refused the PIN."""


class SunshinePairer:
    """Submits pairing PINs to Sunshine's web API.

    Pairing is a two-sided handshake: Moonlight opens a pair request and holds it
    open, and the PIN must then be handed to Sunshine out of band. Normally a human
    types it into Sunshine's web UI. Here the backend posts it instead, which is
    what lets the whole thing happen without the user seeing a PIN at all.

    Sunshine only accepts a PIN while a pair request is actually pending, and we
    cannot control whether the client or this call gets there first, so submission
    retries until the client shows up.
    """

    def __init__(self, config: SunshineConfig, client: httpx.AsyncClient | None = None) -> None:
        self._config = config
        self._client = client

    async def _post_pin(self, pin: str, device_name: str) -> bool:
        client = self._client or httpx.AsyncClient(
            verify=self._config.verify_tls,
            timeout=10,
        )
        try:
            resp = await client.post(
                f"{self._config.base_url}/api/pin",
                json={"pin": pin, "name": device_name},
                auth=(self._config.username, self._config.password),
            )
            if resp.status_code == 401:
                raise PinRejected("Sunshine rejected the web credentials (check the 1Password item)")
            resp.raise_for_status()
            body = resp.json()
            # Sunshine answers {"status": "true"} — a JSON *string*, not a bool.
            status = body.get("status")
            return str(status).lower() == "true"
        finally:
            if self._client is None:
                await client.aclose()

    async def submit_pin(
        self,
        pin: str,
        device_name: str,
        timeout: float = 60.0,
        interval: float = 1.0,
    ) -> bool:
        """Post the PIN until a pair request is pending, or give up.

        Returns True once Sunshine confirms the pairing.
        """
        loop = asyncio.get_running_loop()
        deadline = loop.time() + timeout
        attempts = 0

        while loop.time() < deadline:
            attempts += 1
            try:
                if await self._post_pin(pin, device_name):
                    logger.info("Sunshine paired %r after %d attempt(s)", device_name, attempts)
                    return True
            except PinRejected:
                raise
            except httpx.HTTPError as exc:
                # Sunshine may still be starting, or the VM may be mid-boot.
                logger.debug("Sunshine pin submission failed (attempt %d): %s", attempts, exc)
            await asyncio.sleep(interval)

        logger.warning(
            "Sunshine never accepted a pairing PIN for %r within %.0fs — "
            "the client probably never opened a pair request",
            device_name,
            timeout,
        )
        return False
