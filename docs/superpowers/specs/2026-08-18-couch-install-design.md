# Couch Install — Design

**Status:** approved design, not yet planned
**Date:** 2026-08-18

Browse the games you own from the TV and install them without leaving the
couch. Today home-player can only show games that are already installed, and
even that is broken in practice — see *Verified current state*.

## 1. Goals

- Browse the owned Steam/Epic catalogue on the TV, with the gaming VM asleep.
- Install a game from the couch, with visible progress, without waking the
  gaming VM and without touching the A5000.
- Surface the Steam games that are *already installed* but invisible today.

## 2. Non-goals

- Uninstall. Useful (the pool is finite) but nothing depends on it.
- Free-text search. The A–Z rail covers a few hundred titles; a search field
  needs an on-screen keyboard, which is its own feature.
- Battle.net / EA App / Ubisoft Connect installs. Those have no library API
  and only GUI installers; they stay desk-only.
- GOG. The design accommodates a `gogdl` scanner but v1 ships Steam + Epic.
- Anything requiring gpu-manager. Deliberate: gpu-manager is undeployed, and
  decoupling from it is the reason this feature comes first.

## 3. Verified current state

Established by direct inspection on 2026-08-17/18, not from prior notes.

- **VM 111 `gaming` boots fine with no vGPU.** Verified by deleting
  `hostpci0`, starting, confirming game-sync answered `HTTP 200`, shutting
  down, and restoring a byte-identical config. `ai-vm` was untouched.
- **game-sync is deployed and healthy** on VM 111, returning
  `{"vm_hostname":"gaming","games":[]}`. Its config is correct;
  `retroarch_enabled = true`; IGDB/SteamGridDB keys are blank.
- **Lutris has never run.** `find /home -name pga.db` returns nothing. The
  ansible role's `lutris --sync` carries `failed_when: false`, so it has
  failed silently on every run. This — not "no games installed" — is why the
  Games row is empty.
- **12 Steam games are installed** at `/nvmepool/gaming/pc-games/steamapps`
  (Portal, Portal 2, It Takes Two, Unravel, Jedi Fallen Order, …). The
  library is readable from the Proxmox host with the VM powered off.
- **No pool on `workstation` is redundant.** `nvmepool` is a bare two-device
  stripe; `rpool` and `store` are single devices. `store` was a mirror — its
  other member (`sda1`, Intenso 894 G) is detached but intact and carries a
  matching `pool_guid`. The Intenso will **not** be reattached: its
  performance is unacceptable. The mirror is to be rebuilt from the
  **Kingston pair** (`sdb` + `sdc`) instead.
- **`sdc`, the second Kingston, holds the bare-metal Windows dual-boot
  install** (EFI `SYSTEM`, Microsoft reserved, NTFS `Windows`, NTFS
  recovery). It is free to take: the install is reproducible, and VM
  `112 win-lan-prep` — which passed the disk through as `sata0` — was
  destroyed on 2026-08-18 once it had served its purpose. It was never in
  terranse (hand-created; no `#Managed by Terraform.` header), so there was
  nothing to remove from IaC. The disk itself is untouched and still carries
  its NTFS partitions; wiping it is the mirror rebuild's job.
- Four of five pools on the Proxmox node are DEGRADED. Unrelated to this
  work, tracked separately.

`service_games` — the Lutris table holding the owned-but-not-installed
catalogue — **remains an unverified hypothesis**, confirmed only from Lutris
upstream's `database/schema.py`. There is no local database to inspect, and
there will not be until Lutris runs successfully at least once.

## 4. Architecture

```
                    always on
   ┌──────────────────────────────────────────┐
   │  install-worker LXC (workstation)        │
   │    game-sync                             │
   │      scanners: .acf, Steam Web API,      │
   │                legendary, pga.db         │
   │      installs: steamcmd, legendary       │
   │      writes:   apps.json → config ds     │
   └──────┬─────────────────────┬─────────────┘
          │ bind mount          │ bind mount
   ┌──────▼───────┐      ┌──────▼──────────┐
   │ pc-games     │      │ gaming/config   │
   │ (nvmepool,   │      │ (store; mirror  │
   │  RAID0)      │      │  pending)       │
   │              │      │  xattr=sa       │
   └──────┬───────┘      └──────┬──────────┘
          │ virtiofs            │ virtiofs
   ┌──────▼─────────────────────▼─────────────┐
   │  VM 111 gaming — Sunshine, Steam, Lutris │
   │  woken only to PLAY                      │
   └──────────────────────────────────────────┘

   home-player backend ──HTTP──> game-sync (worker)
```

The decisive property: **the install target is the ZFS dataset, not the VM.**
`steamcmd` writing to `pc-games/steamapps` produces identical bytes and
identical `.acf` files regardless of which machine runs it. So installing
never needs the gaming VM, and browsing never needs it either.

### 4.1 Why game-sync moves to the worker

Its four responsibilities split by what they actually require:

| Responsibility | Needs |
|---|---|
| scan `.acf` | the pool — available on the worker |
| Steam Web API | network |
| run installs | the pool |
| regenerate `apps.json` | a path Sunshine reads on the VM |

Only the last is VM-bound, and it is solved by putting `apps.json` on the
shared config dataset. The sidecar-ownership logic that preserves
hand-edited and Sunshine-native entries is unchanged — same file, reached
from the other side.

The rejected alternative is splitting into two services and merging in
home-player. Dedup across scanners belongs where the scanners are; pushing
store-specific knowledge into the backend puts it in the wrong layer.

## 5. Catalogue sources and merge

Four scanners feeding `Library.scan()`:

| Scanner | Reads | Provides | VM up? |
|---|---|---|---|
| `lutris.py` *(extend)* | `games` **+ `service_games`** | Lutris-native; store catalogue if it ever syncs | yes |
| `steam_local.py` *(new)* | `steamapps/*.acf` | installed Steam — ground truth | no |
| `steam_owned.py` *(new)* | Steam Web API `GetOwnedGames` | owned Steam catalogue | no |
| `legendary.py` *(new)* | `legendary list --json` | Epic owned + installed | no |

**Dedup is structural.** Identity is `{source}-{store_id}` — `steam-400`,
`epic-<catalogitem>`. `lutris.py:53` already builds exactly that key from
`service` + `service_id`, so a Lutris row and a direct-scanner row for the
same game collide on the same ID with no title matching. Only Lutris-native
entries (`lutris-<slug>`) cannot be matched, and those are not store games.

**Precedence.** Install state comes from the filesystem scanner — an `.acf`
on disk beats anything Lutris believes. Other fields merge field-wise,
first non-empty wins, in a fixed scanner order so results are deterministic.

**State becomes three-valued:** `installed` (playable, gets a Sunshine app),
`available` (owned, not installed, gets Install), `installing` (job in
flight, carries progress). This is an additive wire-contract change; the
existing thin fixture must remain valid as the degraded case.

New config: Steam Web API key and SteamID, resolved from 1Password following
the existing IGDB/SteamGridDB pattern. Absent keys disable that scanner
rather than failing the scan.

## 6. Install execution

New `install.py` in game-sync. **Serialized: one install at a time.**
Downloads saturate the link and all drivers write the same pool, so
parallelism buys nothing and makes progress ambiguous.

Job state machine, persisted in the existing SQLite store:

```
queued → downloading → verifying → done
                    ↘ failed | cancelled
```

On startup any job still `downloading` becomes `interrupted` — its child
process died with the service, and pretending otherwise strands the UI on a
progress bar that never moves.

### 6.1 Endpoints

- `POST /install/{game_id}` → `202 {"job_id": …}`; `404` unknown game;
  `409` already installed or already queued
- `GET /installs` → all jobs; `GET /install/{job_id}` → one
- `DELETE /install/{job_id}` → cancel; kills the child, leaves partial data
  so a later retry resumes

### 6.2 Drivers

Each is a subprocess plus a progress regex normalizing to
`{phase, percent, bytes_done, bytes_total, eta}`.

- **Steam** — `steamcmd +@sSteamCmdForcePlatformType windows +login <user>
  +app_update <appid> +quit`. Progress from
  `Update state (0x61) downloading, progress: 42.15 (5368709120 / 12884901888)`.
- **Epic** — `legendary install <app> -y`. Progress from
  `= Progress: 42.10% (1234/2930) … ETA: 00:02:00`.

The `+@sSteamCmdForcePlatformType windows` prefix is **required**, not
optional: most of the library is Windows-under-Proton with no Linux depot,
and without it installs fetch the wrong depot or fail.

### 6.3 Steam Guard

Non-interactive `+login` works only once a refresh token is cached in
`steamcmd/config.vdf`. That token must be seeded by hand once, on the
worker, entering a Guard code — and it expires on the order of months.

There is no automation that avoids this without storing a password and still
failing on Guard. So: seed manually, and have the driver **detect the
auth-failure exit and surface `Steam login expired — reseed on the worker`
as the job's failure reason**, rather than a generic error. A named failure
state is the deliverable here; silent auth failure is the thing to prevent.

### 6.4 Completion

The job triggers `Library.scan()` directly rather than waiting for the file
watcher: the game flips to `installed`, `apps.json` regenerates, and it
becomes launchable in the same pass.

## 7. Deployment: the install worker

An LXC on `workstation` that bind-mounts the game pool and the config
dataset directly — no virtiofs, so the POSIX-lock gap that deadlocks running
games never enters this path.

Chosen over waking VM 111 GPU-less, which was verified to work but would
mean a service repeatedly mutating a `#Managed by Terraform.` config. Its
failure mode is bad: crash between `-delete hostpci0` and the restore, and
VM 111 permanently loses its GPU mapping, so the *next gaming session*
silently comes up without a card. Mitigable, but that is real machinery
guarding a self-inflicted risk — and it boots 32 GB of VM to run a download.

When gpu-manager eventually deploys it can absorb worker wake-up as a claim
with no GPU slice. That is a later refinement, explicitly **not** a v1
dependency.

## 8. Shared config dataset

`gaming/config` on the `store` pool, `xattr=sa`, bind-mounted into the worker
and exposed to VM 111 as a fourth virtiofs mount. `store` is intended to be a
Kingston mirror; it is single-disk today (see *Prerequisite* below).

| Path | Written by | Read by | Why shared |
|---|---|---|---|
| `steamcmd/config.vdf` | worker | worker | Guard refresh token; survives LXC rebuild |
| `legendary/` | worker | worker | Epic auth + installed manifest |
| `lutris/pga.db` | VM (Lutris) | worker | the scanner runs on the worker |
| `sunshine/apps.json` | worker | VM (Sunshine) | Sunshine reads it on next start |

This follows the house pattern — `gaming-storage` already defines
`sunshine-credentials` and `session-state` datasets for exactly this kind of
cross-machine state.

**Permissions matter here.** `steamcmd/config.vdf` is a live Steam session
token and `legendary/` holds Epic auth. The role's existing `0777` on
`cloud-saves` is right for saves and wrong for these: `0700`, owned by the
worker's service user, with the VM given no access — it never reads them.

**Prerequisite:** `store` mirrored from the **Kingston pair** — the Intenso
is rejected on performance and should be pulled entirely rather than left as
a detached-but-labelled member, so nobody reattaches the slow disk later. The
pool is essentially empty, so the resilver is trivial. Note the vdev's asize
is fixed at 888 G by the original Intenso member; reclaiming the extra ~66 G
needs `autoexpand=on` plus `zpool online -e` once both members are the larger
disk. Sequenced in a separate spec (§13); `sdc` is already free of any VM
referencing it.

This does not gate the feature. If config lands before the mirror does, the
risk is knowingly accepted rather than an oversight: the payload is small and
almost entirely recreatable — the token gets reseeded, legendary
re-authenticates, `pga.db` regenerates, `apps.json` is derived output. Losing
it costs an evening, not data.

Snapshots are worth having regardless; cross-node replication is
optional rather than the mechanism.

## 9. home-player backend

`gamesync.url` points at the worker instead of `gaming.edholm.cc:9766`. One
upstream, as today. The backend never talks to Proxmox and holds no
hypervisor credentials.

- `GET /catalogue?source=&q=&limit=&offset=` — paginated, served from the
  provider's poll cache so a brief game-sync outage does not blank the
  screen. Hundreds of items never touch `GET /rows`.
- **The Games row stays installed-only.** The homescreen keeps its fast path.
- `POST /games/{id}/install` → `202`; `DELETE /games/{id}/install` → cancel;
  `GET /games/{id}/install` → job state.

**No new `ActionType`.** Install is not a launch verb: it has a lifecycle
rather than an outcome, and the client does not execute it — the backend
does, so it works in a plain browser with no capability. The UI renders
Install off `metadata.state == "available"`, the same way it already renders
progress bars off `progress`. Adding `ActionType::Install` would mean
inventing a capability every client trivially supports, which is noise in a
vocabulary that exists to describe *client* abilities.

Progress reaches the UI over the existing WebSocket as `install_job`
messages — deliberately the same shape family as `launch_session`, so the
web client keeps one message-handling pattern. The backend polls game-sync
while any job is active and pushes deltas; game-sync stays HTTP-only.

## 10. Web UI

**Entry point:** a trailing "Browse library" card at the end of the Games
row. No new navigation chrome, reachable by holding right past the installed
games, and it degrades correctly — with nothing installed the row is just
that card, which is a reasonable empty state.

**Layout:** a uniform grid of poster cards. `nav.rs`'s `Grid` is already a
list of row lengths, so a grid of *N* per row drops into `move_focus` with no
new navigation code, wrap rules included.

**Filtering:** source chips (All / Steam / Epic) plus alphabetical ordering
with an A–Z jump rail. No free-text search (§2).

**Paging:** the grid fetches the next page when focus enters the last two
rows. Infinite scroll without scroll-position bookkeeping.

**Installing is deliberate.** Select on a catalogue item opens the existing
`DetailOverlay` — which already hides Play for unplayable items — and the
overlay carries Install. Select should never immediately commit tens of
gigabytes; one confirmation step is the right friction, and it reuses a
component rather than inventing a second detail surface.

**Progress appears in two places:** on the browse grid as a badge plus a
progress bar reusing the existing `.progress` / `.progress-fill` styles, and
on the **homescreen**, where an installing game shows in the Games row with
that same bar. The second matters — kick off an install, back out, and still
see it working. It is nearly free because `Item.progress` already renders
that way. Queued cards show queue position, since installs are serialized and
a queued game otherwise looks broken.

## 11. Testing

Risk concentrates in game-sync, and all of it is testable without hardware.

- **Scanners** against fixture `.acf` files and a recorded Steam Web API
  response.
- **Merge/dedup** as a table test: one game seen by two scanners collapses to
  one record, filesystem state wins, field precedence is deterministic.
- **Progress parsing** as a pure-function table test per CLI, with real
  `steamcmd` / `legendary` output lines. This is where format drift will bite
  and where a test is cheapest.
- **Job state machine** against a fake subprocess: cancellation, failure, and
  the restart-marks-`interrupted` path.
- **Backend**: provider tests against fixture `/games` payloads including
  `available`, keeping the current thin fixture as the degraded case;
  catalogue pagination; install endpoints against a fake game-sync including
  the worker-unreachable path.
- **Web**: wasm tests for grid navigation, source filtering, the letter rail,
  Install rendering off item state, and `install_job` handling — including a
  message for a game not on screen, which is a bug the launch flow already
  had to fix once.

**Unverifiable until the worker exists**, stated plainly: that `steamcmd`
non-interactive login survives on this account; that a real install writes an
`.acf` the scanner then reads correctly; the LXC bind-mount permissions.

## 12. Prerequisites and risks

| Item | Status |
|---|---|
| `store` re-mirrored from the Kingston pair | separate spec; unblocked (the Windows install on `sdc` is expendable). Does **not** gate §8 — config may land on a single-disk `store` first, knowingly |
| install-worker LXC provisioned (terranse role) | blocks everything |
| Steam Web API key + SteamID in 1Password | blocks §5 catalogue |
| `steamcmd` Guard token seeded by hand | blocks §6 Steam installs |
| Lutris data dir relocated to the config dataset | blocks the `pga.db` scanner only |

**Risks.**

- `service_games` shape is unverified (§3). If it differs, the Lutris
  catalogue scanner needs rework — but Steam and Epic catalogues do not
  depend on it, so this cannot block the feature.
- `steamcmd` and `legendary` output formats are unversioned; progress parsing
  will drift. Mitigated by table tests and by treating unparseable progress
  as "running, percentage unknown" rather than a failure.
- `store` has only **47.9 G available** — `store/data` is an 800 G zvol
  holding a refreservation. Config is tiny, so this does not block §8, but it
  constrains what else moves there. Worth finding out whether that zvol is
  stale.

## 13. Follow-ups, deliberately out of scope

- **Mirror rebuild + prefix/save migration** — own spec. Wipe `sdc` (already
  free — VM 112 destroyed 2026-08-18), rebuild `store` as a Kingston mirror,
  drop the Intenso, then move Wine prefixes and emulation saves onto it.
  Prefixes and non-Steam-Cloud saves currently live on the RAID0
  stripe; `steam.yaml` documents that they are there to outlive a VM rebuild,
  and they will, but they will not outlive one NVMe failure. Relocating
  prefixes means symlinking `steamapps/compatdata` onto the mirrored dataset,
  which **must** be `xattr=sa` with `expose-xattr=1` on the carrying mount —
  without extended attributes the EA App installer dies at 99 % with
  `INST-14-1603`, as `steam.yaml` already records.
- **Four DEGRADED pools on the Proxmox node** — `Tank2` and `tank` are
  mirrors down to a single disk.
- **Uninstall from the couch.**
- **GOG via `gogdl`.**
- **gpu-manager deployment**, which would let worker wake-up become a claim.
