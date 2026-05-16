from __future__ import annotations

import abc
import logging
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from home_player.models import Row

logger = logging.getLogger(__name__)

__all__ = ["Provider", "ProviderRegistry"]


class Provider(abc.ABC):
    id: str
    poll_interval: int  # seconds

    @abc.abstractmethod
    async def setup(self, config: dict) -> None: ...

    @abc.abstractmethod
    async def poll(self) -> list[Row]: ...

    async def teardown(self) -> None:
        """Clean up resources (e.g. close HTTP clients). Override in subclasses."""


class ProviderRegistry:
    def __init__(self):
        self._providers: dict[str, Provider] = {}

    def register(self, provider: Provider) -> None:
        self._providers[provider.id] = provider

    def get(self, provider_id: str) -> Provider | None:
        return self._providers.get(provider_id)

    def all(self) -> list[Provider]:
        return list(self._providers.values())

    async def setup_all(self, configs: dict[str, dict]) -> None:
        failed: list[str] = []
        for provider in self._providers.values():
            config = configs.get(provider.id, {})
            try:
                await provider.setup(config)
                logger.info("Provider %s initialized", provider.id)
            except Exception:
                logger.exception("Failed to initialize provider %s", provider.id)
                failed.append(provider.id)
        for pid in failed:
            self._providers.pop(pid, None)
            logger.warning("Provider %s removed from registry after setup failure", pid)

    async def teardown_all(self) -> None:
        for provider in self._providers.values():
            try:
                await provider.teardown()
            except Exception:
                logger.exception("Failed to teardown provider %s", provider.id)

    async def poll_all(self) -> list[Row]:
        rows: list[Row] = []
        for provider in self._providers.values():
            try:
                rows.extend(await provider.poll())
            except Exception:
                logger.exception("Provider %s poll failed", provider.id)
        return rows
