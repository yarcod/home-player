# Games that just work: spike results

Measured on the gaming VM, 2026-11-02, Sunshine 2026.914.233613, Moonlight 6.2.0.
Each result decides part of the build. Plan: "Gaming support that just works".

| # | Result | Decision |
|---|--------|----------|
| S1 | A new `apps.json` entry does not reach a client until Sunshine restarts. | Keep restart-when-idle. |
| S7 | UDP 47998-48000 are bound exactly while a client streams, close on disconnect even with the app still running, and TCP shows nothing. | "Stream live" means those ports are bound. |
| S2 | Native (Portal) and Proton (FlatOut 2) games both launched and exited through a blocking `cmd` with `auto-detach: false`. Stream ended 3s after exit, Moonlight exited 0, hooks fired, session stayed healthy. The July exit freeze did not reproduce. | Blocking supervisor. |
| S2 | Under Proton, a short-lived `AppId=` helper appears ~35s before the game, so a reaper match misreads the launch. Signalling the reaper does not stop a Proton game. Every game process carries `SteamAppId=<id>` in its environment; SIGTERM to the game's `.exe` unwinds Proton in 1s. | Started: Steam `content_log.txt` state gains `App Running`. Running: any process with that env. Stop: SIGTERM the `.exe`, or the native game process. |
| S4 | `steam://install/<id>` opens a confirmation dialog, and a blind key press is unsafe if the dialog is late. A manifest with `StateFlags 1026` is ignored by a running Steam but taken at startup with no dialog: `systemctl --user restart gamescope-session` started the download in 19s, with Sunshine and sway untouched. First installs show `StateFlags 2`, and progress is in the manifest. | Steam driver: manifest + session restart, only while nobody streams or plays. No steamcmd or Guard token. |
| S6 | Moonlight 6.2.0 hangs silently when asked to stream a different app while one runs; a clean end exits 0. `GET :47989/serverinfo` needs no pairing and reports `currentgame` and `SUNSHINE_SERVER_BUSY`. The `moonlight` binary is absent where only the Flatpak exists. | Check `serverinfo` before starting Moonlight; shell must resolve the Flatpak. |

Also learned:
- After a session ends, gpu-manager stops the VM after 300s and starts `ai-vm`. A cold wake to Sunshine took 87s, and Steam's UI needs roughly 40s more, so launches right after a wake must wait for Steam.
- Reading `steam.pipe` blocks and can consume Steam's commands. Never read it.
- Pending: S3 (Epic under gamescope) and S5 (Heroic) need `legendary auth`.

## S3: an Epic game inside gamescope

Decision: legendary + umu + GE-Proton works, with the launcher handling focus. Tested with Cat Quest.

- In its Steam mode gamescope shows only windows with a `STEAM_GAME` id, and Proton sets none outside Steam, so the game ran unseen behind Big Picture. The launcher tags the window and puts a stable id first in `GAMESCOPECTRL_BASELAYER_APPID`. A later Steam game rewrites the list and takes focus normally.
- Prefixes stay on the VM's disk because of the virtiofs lock hang. Saves go through Epic's cloud: download before launch, upload after exit. 111 of 219 owned games support it; the rest have no copy elsewhere.
- Don't use a legendary `<app>.env` section for the prefix: it overrides the launch environment. Use `[<app>] wine_prefix`.
- `-y sync-saves` skips a game with no confirmed save path unless given `--accept-path`.

## S5: Heroic sharing legendary's library

Decision: link `config/heroic/legendaryConfig/legendary` to legendary's config, and copy `userInfo` (name and account id only) into Heroic's `store/config.json`. Heroic then shows the library and installed state. It renders in gamescope and a game started from it gets focus.

Heroic and Home Player launches share one prefix and one Proton per game, set in `GamesConfig/<app>.json` for every owned game. Heroic's install dialog rewrites that file with the first Proton in `tools/proton` and holds it in memory until restart, so correcting the file mid-session has no effect: game-sync links our Proton into that folder, and links any other prefix path it finds to the shared prefix, leaving folders with files in them alone. Opening Heroic downloads saves for all installed games, and closing it uploads them.

Not solved: Heroic's analytics prompt shows at first run despite the setting being off, until answered once.
