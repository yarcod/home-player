# Jellyseerr Requests in the Upcoming Rows — Design

**Status:** approved design, not yet planned
**Date:** 2026-08-18

Show what the household has requested alongside what is already on its way,
and make the Upcoming rows mean something again.

## 1. The problem

"Upcoming Movies" currently means "in Radarr's 30-day calendar window", not
"not here yet". A film already downloaded and watched still sits in the row —
`The Sheep Detectives` does exactly this today:

```
The Sheep Detectives  | 2026-06-24 | status: downloaded   ← already in the library
Minions & Monsters    | 2026-08-11 | status: pending      ← genuinely upcoming
```

Both providers already compute that `status` from `hasFile` and then render
the item regardless. Meanwhile Jellyseerr knows about a whole class of things
the UI never mentions: titles someone asked for that have not been approved,
grabbed, or downloaded yet.

## 2. Goals

- Requests appear in the Upcoming rows, badged by state.
- A title that has arrived is highlighted until watched, then disappears.
- Nothing appears twice, however many sources describe it.
- Rows refresh when you come back to the device, not only every 15 minutes.

## 3. Non-goals

- **The hero slideshow.** Rotating new releases through the hero is a good
  idea and a separate spec: `select_hero` picks exactly one item through a
  tier ladder, and rotation touches hero focus, the Left/Right button
  navigation added on 2026-08-18, and timing. Folding it in here would delay
  the row fix.
- Requesting *from* the TV. This is a read-only view of Jellyseerr.
- Approving or declining requests from the TV.
- 4K variants (`movie4kEnabled`/`series4kEnabled` are both false upstream).

## 4. Verified current state

Established against the live estate on 2026-08-18:

- **Jellyseerr is already running** at `192.168.1.122:5055`, version 3.4.1,
  `applicationTitle: "Seerr"`, `mediaServerLogin: true`, `hideAvailable:
  false`. Nothing needs deploying.
- **Its request API needs its own API key.** `/api/v1/status` is open;
  `/api/v1/request`, `/api/v1/request/count` and `/api/v1/media` return `401
  cookie 'connect.sid' required` unauthenticated. Seerr shares Jellyfin's
  *login* for its web UI, but not its token: presenting the working Jellyfin
  API token as `X-Api-Key` returns **403** where the same token returns 200
  against Jellyfin. That the error moves from 401 to 403 confirms `X-Api-Key`
  is the right header and only the value differs — so a separate key from
  Seerr's Settings → General is required (see §11).
- **Both Radarr and Sonarr are already integrated.** Radarr emits
  `upcoming-movies` over a 30-day calendar window; Sonarr emits
  `upcoming-episodes` over 14 days. The episodes row is absent right now
  only because that calendar is empty — the provider returns `[]` rather
  than an empty row.
- `RowCache.get_all` merges same-id rows by **concatenating** their items,
  with no notion of identity. That is what will duplicate a title the moment
  a second source describes it.

## 5. Identity

Every part of this rests on one question: is this the same thing?

| Source | Identifier |
|---|---|
| Radarr calendar | `tmdbId` |
| Sonarr calendar | series `tvdbId` (and `tmdbId`) |
| Jellyseerr request | `media.tmdbId` / `media.tvdbId` |
| Jellyfin library | `ProviderIds.Tmdb` / `ProviderIds.Tvdb` |

**Movies join on TMDB id; series join on TVDB id, falling back to TMDB.**
Every provider gains `metadata["tmdb_id"]` / `metadata["tvdb_id"]`.

Title matching is explicitly rejected: "Minions & Monsters" versus "Minions
and Monsters" defeats it, and same-title-different-year collisions are real.
An item with no usable id is never merged — it is shown as itself, because
silently collapsing two unrelated films is worse than showing one twice.

## 6. Row semantics and badges

An Upcoming row means **coming, or just arrived and unwatched**.

| State | Badge | Determined by |
|---|---|---|
| Requested, awaiting approval | `Requested` | Jellyseerr request status `PENDING` |
| Approved, not yet grabbed | `Approved` | request `APPROVED`, media not available |
| Downloading | `Downloading` | media status `PROCESSING` |
| Not requested, just due | release date | Radarr/Sonarr calendar, no file |
| Available and **unwatched** | `Now available` | has file **and** not played |
| Available and **watched** | *(dropped)* | |

The last two lines are the sheep detective: a file exists and it has been
seen, so it leaves. That rule is what makes `Now available` mean something
rather than becoming permanent furniture.

Exposed as `metadata["request_state"]` ∈
`requested | approved | downloading | available`, so the web renders a badge
without re-deriving the rule.

### 6.1 Ordering

Left to right, soonest-to-hand first:

1. **Available and unwatched** — it is here now; nothing is sooner.
2. **Dated and not yet available** — ascending by expected date.
3. **Approved with no date** — known to be coming, timing unknown.

Requested-but-unapproved titles are not in this ordering because they are not
in the row (§6.2). They keep their `Requested` badge inside the overflow view.

### 6.2 The requests overflow

Requested-but-unapproved titles are the least actionable thing in the row and
can be numerous, so they do not occupy it. The row ends with a single
trailing card — `Requests (N)` — that opens an overflow view listing them.

This deliberately reuses the `Browse library` pattern added on 2026-08-18: a
**sentinel `Item`** appended to the row, not extra markup, so focus, arrow
navigation, hover, click and Select all treat it like any other card. The
overflow view reuses `BrowseScreen`'s grid, chips and A–Z rail rather than
introducing a second screen with its own navigation.

### 6.3 The unwatched cap

"Stays until watched" is unbounded: request twenty films, watch none, and the
row is twenty long. The **available-and-unwatched segment is capped at 10**
(confirmed 2026-08-18),
oldest arrival first, and the row logs when it truncates. A silently trimmed
row reads as "that is everything" when it is not.

## 7. Series are requested as series

A requested series that is not yet available appears as **one card for the
series**, never as its individual episodes: nobody requests episode 4, and a
not-yet-downloaded season would otherwise flood the row.

Once a series becomes available, its request card disappears and the existing
Sonarr calendar path takes over with per-episode cards. The two never overlap,
because the request card exists only while the series is unavailable.

Both rows are hidden when empty, which is already how `hide_empty` behaves.

## 8. Where the logic lives

Deduping needs facts from four providers at once, so it cannot live in any one
of them, and `RowCache` has no business knowing about TMDB ids.

A **composer pass** runs in the `/rows` handler, between `_cache.get_all()`
and `resolve_rows`:

```
providers → RowCache (merge by row id) → compose_upcoming() → resolve_rows() → client
                                          ▲
                                          └── watched ids from Jellyfin
```

`compose_upcoming(rows, watched) -> rows` joins the two upcoming rows on the
identity key, picks the richest badge per title, drops watched-and-available
items, sorts per §6.1, caps per §6.3, and appends the overflow sentinel.

This mirrors the split that worked for game-sync: store-specific knowledge
stays in providers, cross-source reasoning sits in one auditable place. It is
a pure function of (rows, watched ids), so it is table-testable without a
network.

## 9. Watched state

Only Jellyfin knows whether you watched something — Radarr and Jellyseerr both
know a file exists, neither knows more.

`JellyfinProvider` gains `watched_ids() -> set[str]`, backed by one extra call
per poll for played movies and series with their `ProviderIds`. It is a
lookup, not a row, so it does not go through the cache. When Jellyfin is
unreachable the set is empty, which degrades to showing an available title one
poll longer — never to hiding something.

## 10. Freshness

A 15-minute backend poll is the wrong granularity for "I just woke the TV".
Two mechanisms, one server-side and one client-side:

**`POST /refresh`** re-polls providers immediately and broadcasts the existing
`rows_updated` signal. It is **debounced with a 30-second floor**: a device
waking must not become a way to hammer Jellyseerr, Radarr and Sonarr. Within
the floor it returns `202` having done nothing, so the caller cannot tell the
difference and does not retry.

**The client calls it when attention returns:**

- `visibilitychange` → visible (the TV shell foregrounding, a tab switch)
- `window.focus`
- the first input after **10 minutes idle**

The idle timer resets on any dispatched input, so an active session never
refreshes on interaction — only a session that has been sitting still does.

## 11. New provider

`JellyseerrProvider` (`backend/home_player/providers/jellyseerr.py`), matching
the existing provider shape:

```yaml
providers:
  jellyseerr:
    url: http://192.168.1.122:5055
    api_token: ${op://Infrastructure/Jellyseerr/api_key}
```

It reads `/api/v1/request?take=100&filter=all` with `X-Api-Key`, and maps each
request to an `Item` carrying `tmdb_id`/`tvdb_id`, `request_state`, the
requesting user, and poster art proxied through `/proxy/jellyseerr/...` — the
existing image proxy already forwards to any provider with a `url`.

It emits into `upcoming-movies` and `upcoming-episodes`, letting the composer
resolve overlaps rather than inventing its own row.

Requests are shown for **everyone**, with the requesting user on the card: on
a shared TV that is what people mean, and it explains why something
unfamiliar is arriving.

**Enum values must be confirmed against the live instance before coding.**
Jellyseerr's `request.status` and `media.status` integers are taken from
upstream docs here, not observed — the API needs a key we do not yet have.
Treat an unrecognized value as `requested` rather than crashing the poll.

## 12. Testing

- **Composer** is where the risk concentrates and needs no network: dedup
  across four sources on one id, badge precedence, watched-and-available
  dropped, watched-and-unavailable kept, ordering per §6.1, the cap and its
  log line, an item with no id never merged, series request suppressing
  episode cards.
- **Providers**: Jellyseerr mapping from a recorded payload including an
  unknown status integer; Radarr/Sonarr emitting identity fields with their
  existing thin fixtures still valid.
- **Freshness**: the 30-second debounce returns 202 without re-polling; a
  refresh broadcasts `rows_updated`.
- **Web**: badge per state, the overflow sentinel is reachable by arrow key
  (the bug that made `Browse library` unreachable), idle timer resets on
  input.

Unverifiable until an API key exists: the real shape of a Jellyseerr request
payload, and the status integers.

## 13. Risks

- **Status enums unconfirmed** (§11). Mitigated by treating unknown as
  `requested`.
- **Watched lookup cost.** One extra Jellyfin call per poll; if the library
  makes it slow, narrow it to played-since-last-poll.
- **Cap hides requests** (§6.3). Mitigated by logging truncation and by
  requested-only items living in the overflow view rather than the row.
