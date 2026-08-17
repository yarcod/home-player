from pathlib import Path

from httpx import ASGITransport, AsyncClient

from home_player.icons import find_icon
from home_player.main import create_app


def _touch(base: Path, rel: str) -> Path:
    p = base / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_bytes(b"fake")
    return p


class TestFindIcon:
    def test_finds_png_by_name(self, tmp_path):
        expected = _touch(tmp_path, "hicolor/48x48/apps/firefox.png")
        assert find_icon("firefox", [tmp_path]) == expected

    def test_prefers_svg_over_png(self, tmp_path):
        _touch(tmp_path, "hicolor/256x256/apps/btop.png")
        svg = _touch(tmp_path, "breeze/apps/48/btop.svg")
        assert find_icon("btop", [tmp_path]) == svg

    def test_prefers_larger_png(self, tmp_path):
        _touch(tmp_path, "hicolor/48x48/apps/htop.png")
        big = _touch(tmp_path, "hicolor/256x256/apps/htop.png")
        assert find_icon("htop", [tmp_path]) == big

    def test_missing_returns_none(self, tmp_path):
        assert find_icon("nope", [tmp_path]) is None


class TestIconEndpoint:
    async def _client(self, tmp_path):
        app = create_app(icon_dirs=[tmp_path])
        transport = ASGITransport(app=app)
        return AsyncClient(transport=transport, base_url="http://test")

    async def test_serves_png(self, tmp_path):
        _touch(tmp_path, "hicolor/48x48/apps/firefox.png")
        async with await self._client(tmp_path) as c:
            resp = await c.get("/icon/firefox")
        assert resp.status_code == 200
        assert resp.headers["content-type"] == "image/png"
        assert resp.content == b"fake"

    async def test_serves_svg_media_type(self, tmp_path):
        _touch(tmp_path, "breeze/apps/48/btop.svg")
        async with await self._client(tmp_path) as c:
            resp = await c.get("/icon/btop")
        assert resp.status_code == 200
        assert resp.headers["content-type"] == "image/svg+xml"

    async def test_unknown_icon_404(self, tmp_path):
        async with await self._client(tmp_path) as c:
            resp = await c.get("/icon/does-not-exist")
        assert resp.status_code == 404

    async def test_path_traversal_rejected(self, tmp_path):
        async with await self._client(tmp_path) as c:
            resp = await c.get("/icon/..%2F..%2Fetc%2Fpasswd")
        assert resp.status_code in (400, 404)


class TestDefaultIconDirs:
    def test_derives_from_xdg_data_dirs(self, monkeypatch):
        from home_player.icons import default_icon_dirs
        monkeypatch.setenv("XDG_DATA_DIRS", "/opt/foo/share:/usr/share")
        dirs = default_icon_dirs()
        assert Path("/opt/foo/share/icons") in dirs
        assert Path("/usr/share/icons") in dirs
        # user + pixmaps fallbacks always present
        assert Path.home() / ".local/share/icons" in dirs
        assert Path("/usr/share/pixmaps") in dirs

    def test_nix_profile_included(self, monkeypatch):
        from home_player.icons import default_icon_dirs
        monkeypatch.delenv("XDG_DATA_DIRS", raising=False)
        assert Path.home() / ".nix-profile/share/icons" in default_icon_dirs()


def test_find_icon_follows_directory_symlinks(tmp_path):
    # nix-profile style: the theme dir is a symlink into a store path
    store = tmp_path / "store" / "hicolor" / "128x128" / "apps"
    store.mkdir(parents=True)
    (store / "nvim.png").write_bytes(b"fake")
    base = tmp_path / "icons"
    base.mkdir()
    (base / "hicolor").symlink_to(tmp_path / "store" / "hicolor")
    assert find_icon("nvim", [base]) is not None
