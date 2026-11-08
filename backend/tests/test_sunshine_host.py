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


CLIENTS = '{"named_certs":[{"name":"android-tv","uuid":"a"},{"name":"home-player-htpc","uuid":"b"}],"status":true}'
_CREDS = SunshineConfig(host="gaming", password="pw")


async def test_paired_finds_this_device_among_sunshines_clients():
    host = _host(lambda r: httpx.Response(200, text=CLIENTS), _CREDS)
    assert await host.paired("home-player-htpc") is True
    assert await host.paired("living-room") is False


async def test_paired_asks_the_clients_list_with_credentials():
    seen = {}

    def handler(request):
        seen["path"] = request.url.path
        seen["auth"] = request.headers.get("authorization", "")
        return httpx.Response(200, text=CLIENTS)

    await _host(handler, _CREDS).paired("home-player-htpc")
    assert seen["path"] == "/api/clients/list"
    assert seen["auth"].startswith("Basic ")


async def test_paired_is_unknown_when_sunshine_cannot_be_asked():
    def off(request):
        raise httpx.ConnectError("off")

    assert await _host(off, _CREDS).paired("home-player-htpc") is None
    assert await _host(lambda r: httpx.Response(401), _CREDS).paired("x") is None
    assert await _host(lambda r: httpx.Response(200, text=CLIENTS), None).paired("x") is None


async def test_needs_pairing_waits_for_a_sunshine_still_starting():
    from home_player.sunshine import needs_pairing

    replies = iter([None, None, False])

    class Host:
        async def paired(self, name):
            return next(replies)

    assert await needs_pairing(Host(), "home-player-htpc", wait=1.0, poll=0.01) is True


async def test_needs_pairing_is_false_once_paired_and_true_when_never_known():
    from home_player.sunshine import needs_pairing

    class Paired:
        async def paired(self, name):
            return True

    class Silent:
        async def paired(self, name):
            return None

    assert await needs_pairing(Paired(), "x", wait=0.05, poll=0.01) is False
    # Pairing an already paired box costs nothing; failing to stream does.
    assert await needs_pairing(Silent(), "x", wait=0.05, poll=0.01) is True
