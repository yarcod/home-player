"""The record of which arrivals have already had their send-off.

Small and persistent: without it the celebration replays on every reload,
because the backend has no other way to know the row already said goodbye.
"""
from pathlib import Path

import pytest

from home_player import arrivals as arrivals_module
from home_player.arrivals import ArrivalStore


def test_marked_arrival_is_remembered(tmp_path: Path):
    store = ArrivalStore(tmp_path / "arrivals.json")
    assert store.celebrated() == set()
    store.mark("tmdb:1315772")
    assert store.celebrated() == {"tmdb:1315772"}


def test_survives_a_restart(tmp_path: Path):
    path = tmp_path / "arrivals.json"
    ArrivalStore(path).mark("tmdb:7")
    assert ArrivalStore(path).celebrated() == {"tmdb:7"}


def test_marking_twice_is_harmless(tmp_path: Path):
    store = ArrivalStore(tmp_path / "arrivals.json")
    store.mark("tmdb:7")
    store.mark("tmdb:7")
    assert store.celebrated() == {"tmdb:7"}


def test_unreadable_store_reads_as_empty(tmp_path: Path):
    # A corrupt file must not take the rows down with it; the worst case is
    # one replayed celebration.
    path = tmp_path / "arrivals.json"
    path.write_text("{not json")
    assert ArrivalStore(path).celebrated() == set()


def test_mark_cleans_up_temp_file_on_write_failure(tmp_path: Path, monkeypatch):
    store = ArrivalStore(tmp_path / "arrivals.json")

    def boom(*args, **kwargs):
        raise RuntimeError("disk full")

    monkeypatch.setattr(arrivals_module.json, "dump", boom)
    with pytest.raises(RuntimeError, match="disk full"):
        store.mark("tmdb:7")
    assert list(tmp_path.iterdir()) == []
