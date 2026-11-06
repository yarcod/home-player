import httpx

from home_player.sunshine import SunshineConfig, SunshineHost

BUSY = "<root><state>SUNSHINE_SERVER_BUSY</state></root>"
FREE = "<root><state>SUNSHINE_SERVER_FREE</state></root>"


def _host(handler, config=None):
    return SunshineHost(config, client=httpx.AsyncClient(transport=httpx.MockTransport(handler)))


async def test_busy_reads_serverinfo():
    assert await _host(lambda r: httpx.Response(200, text=BUSY)).busy("gaming") is True
    assert await _host(lambda r: httpx.Response(200, text=FREE)).busy("gaming") is False


async def test_a_vm_that_is_off_is_not_busy():
    def off(request):
        raise httpx.ConnectError("off")

    assert await _host(off).busy("gaming") is False


async def test_configured_host_is_used_over_the_vm_name():
    seen = {}

    def handler(request):
        seen["host"] = request.url.host
        return httpx.Response(200, text=FREE)

    await _host(handler, SunshineConfig(host="gaming.edholm.cc")).busy("gaming")
    assert seen["host"] == "gaming.edholm.cc"


async def test_close_waits_until_sunshine_is_free():
    answers = iter([BUSY, FREE])
    posts = []

    def handler(request):
        if request.method == "POST":
            posts.append(str(request.url))
            return httpx.Response(200, json={"status": True})
        return httpx.Response(200, text=next(answers))

    host = _host(handler, SunshineConfig(host="h", password="p"))
    assert await host.close_app("gaming", poll=0.001) is True
    assert posts[0].endswith("/api/apps/close")


async def test_close_without_credentials_says_so():
    assert await _host(lambda r: httpx.Response(200)).close_app("gaming") is False


async def test_answer_tells_no_reply_apart_from_free():
    def off(request):
        raise httpx.ConnectError("off")

    assert await _host(off).answer("gaming") is None
    assert await _host(lambda r: httpx.Response(200, text=FREE)).answer("gaming") is False
    assert await _host(lambda r: httpx.Response(200, text=BUSY)).answer("gaming") is True
