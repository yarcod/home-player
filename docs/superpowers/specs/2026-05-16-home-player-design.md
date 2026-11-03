# Home Player — Design Spec

A Netflix/Android TV-style home media interface built on KDE Bigscreen, unifying media, games, and apps into a single couch-friendly homescreen.

## Overview

Home Player replaces KDE Bigscreen's default homescreen containment with a media-centric interface that aggregates content from Jellyfin, Sonarr, Radarr, terranse's game streaming infrastructure, Waydroid Android apps, and native desktop apps. A Python backend provides a unified data API; a pure QML containment renders it.

## Architecture

Two components, one machine:

- **`home-player-backend`** — Python FastAPI service (systemd user unit) that aggregates all data sources into a normalized row/item API.
- **`org.kde.plasma.homeplayer`** — Plasma containment package (pure QML) that replaces Bigscreen's homescreen. Talks to the backend over HTTP + WebSocket.

The rest of KDE Bigscreen stays stock and updatable: shell package, panel, settings overlay, input handler (CEC/gamepad), and KCMs all remain upstream.

```
KDE Plasma Bigscreen Shell (stock, unmodified)
  └── org.kde.plasma.homeplayer (custom containment)
        │  HTTP + WebSocket (localhost:9600)
        └── home-player-backend (systemd user unit)
              ├── Jellyfin provider  → 192.168.1.101:8096
              ├── Sonarr provider    → 192.168.1.101:8989
              ├── Radarr provider    → 192.168.1.101:7878
              ├── GameSync provider  → terranse game-sync API
              ├── Waydroid provider  → D-Bus + .desktop files
              ├── Desktop provider   → XDG .desktop file scan
              └── Favorites provider → internal (resolves from other providers)
```

## Backend

### Data Model

**Row:**

```python
{
  "id": "continue-watching",
  "title": "Continue Watching",
  "card_style": "landscape-inset",  # "landscape" | "poster" | "landscape-inset"
  "priority": 10,                    # lower = higher on screen
  "items": [...]
}
```

**Item (universal card):**

```python
{
  "id": "jellyfin:movie:abc123",
  "title": "Severance",
  "subtitle": "S2 E7 · \"Farewell\"",
  "type": "episode",                # episode | movie | game | app | upcoming
  "image_url": "/proxy/jellyfin/Items/abc123/Images/Backdrop",
  "poster_url": "/proxy/jellyfin/Items/abc123/Images/Primary",
  "logo_url": "/proxy/jellyfin/Items/abc123/Images/Logo",
  "progress": 0.45,                 # 0-1, null if not applicable
  "metadata": {
    "runtime_minutes": 52,
    "year": 2025,
    "air_date": "2025-03-15",
    "status": "downloaded"
  },
  "action": {
    "type": "url",                  # "url" | "exec" | "dbus"
    "value": "jellyfin://play/abc123"
  }
}
```

Key decisions:
- **Image proxying:** The backend proxies all image URLs so the QML only hits one host. Simplifies auth and caching.
- **Card style per row, not per item.** Each row declares its card style; all items in a row render the same way. "Recently Added" splits into two rows (movies and episodes) so each can use its own card style.
- **Action is opaque to the backend.** Each provider attaches the right launch action. The QML just executes it. Playback is pluggable.
- **Empty rows auto-hide.** If a row has no items, it doesn't render.

### Provider Plugin System

Each data source is a self-contained Python module implementing:

```python
class Provider:
    id: str

    async def setup(self, config):
        ...

    async def poll(self) -> list[Row]:
        ...

    @property
    def poll_interval(self) -> int:  # seconds
        ...
```

| Provider | Polls | Rows produced | Interval |
|---|---|---|---|
| `jellyfin` | Resume, NextUp, Latest, Items by genre | Continue Watching, Up Next, Recently Added, Genre rows | 30s resume/next, 5min library |
| `sonarr` | `/api/v3/calendar` (14 days) | Upcoming Episodes | 15min |
| `radarr` | `/api/v3/calendar` (30 days) | Upcoming Movies | 15min |
| `gamesync` | terranse game-sync API | Games | 1min |
| `waydroid` | D-Bus session + `.desktop` scan | Apps (Android) | 30s |
| `desktop` | XDG `.desktop` file scan, allowlisted entries only | Apps (PWAs) | 60s |
| `favorites` | Internal — resolves item IDs from other providers | Favorites / Pinned | on-demand |

The `waydroid` and `desktop` providers merge into a single "Apps" row, sorted by recency/frequency. `desktop` shows only the entries named in its `apps` allowlist, and is off unless configured: the row is for PWAs and Android apps, not every `.desktop` entry on the machine.

### API

- `GET /rows` — All rows with items, ordered by configured priority.
- `GET /rows/{id}` — Single row.
- `WebSocket /ws` — Pushes row updates when cache refreshes.
- `GET /proxy/{provider}/...` — Image proxy with caching.

### Configuration

```yaml
backend:
  host: 127.0.0.1
  port: 9600

providers:
  jellyfin:
    url: http://192.168.1.101:8096
    api_token: ${op://Serverarr/jellyfin-token}
    user_id: abc123
    genre_rows: [Action, Sci-Fi, Anime, Comedy]
  sonarr:
    url: http://192.168.1.101:8989
    api_token: ${op://Serverarr/sonarr-token}
  radarr:
    url: http://192.168.1.101:7878
    api_token: ${op://Serverarr/radarr-token}
  gamesync:
    url: http://gaming-vm:8080
  waydroid:
    enabled: true
  desktop:
    apps: []  # .desktop file names to show (PWAs, say); none by default

rows:
  order:
    - favorites
    - continue-watching
    - up-next
    - recently-added
    - games
    - upcoming-episodes
    - upcoming-movies
    - apps
    - genre:*
```

Secrets via `${op://...}` references resolved at startup via 1Password CLI, consistent with terranse's existing pattern. Plain text also supported.

## QML Containment

### Package Structure

```
org.kde.plasma.homeplayer/
├── metadata.json
├── contents/
│   ├── ui/
│   │   ├── main.qml                  # Entry point
│   │   ├── HomeScreen.qml            # Vertical ListView of rows + hero
│   │   ├── HeroBanner.qml            # Full-width cinematic banner
│   │   ├── ContentRow.qml            # Horizontal ListView of cards
│   │   ├── cards/
│   │   │   ├── LandscapeCard.qml
│   │   │   ├── LandscapeInsetCard.qml
│   │   │   └── PosterCard.qml
│   │   ├── FocusOverlay.qml          # Frosted glass detail panel
│   │   └── SearchOverlay.qml         # KRunner search (v2)
│   ├── components/
│   │   ├── ProgressBar.qml
│   │   ├── MediaLogo.qml
│   │   └── FocusGlow.qml
│   └── config/
│       └── main.xml                  # KDE config schema
```

### Navigation Model

- **Vertical:** Up/Down moves between rows. Hero banner is the first focus target.
- **Horizontal:** Left/Right scrolls within a row.
- **Enter:** Executes the item's action.
- **Long-press / Info button:** Opens FocusOverlay with full metadata and secondary actions.
- **Back:** Closes overlay. On homescreen, no-op.
- **Gamepad bumpers (L1/R1):** Jump between rows.
- **Gamepad Triangle/Y:** On a game card, opens GPU profile override picker.

### Focus System

- Active card scales to ~1.1x with spring animation, gains accent-colored glow, reveals subtitle/metadata.
- Adjacent cards dim slightly.
- Row title highlights when its row is active.

### Data Flow

1. `main.qml` connects to backend on startup.
2. Fetches `GET /rows`, populates ListModels.
3. Subscribes to WebSocket for live updates.
4. Images loaded via Qt's `Image { source }` from backend proxy URLs — async loading and caching handled natively.

## Visual Language

### Base Theme
- OLED dark: true black (#000000) background.
- Content artwork is the primary light source.
- Minimal UI chrome.

### Hero Banner
- Full width, ~40% screen height.
- Backdrop art fills entire banner.
- Left side: **gradient fade from semi-opaque to transparent** — art bleeds through, no hard dark panel.
- Over gradient: media logo (text fallback), subtitle, progress bar, action buttons (Play/Resume + Details).
- Right side: pure unobstructed backdrop art.

**Hero content selection (binge-velocity scoring):**

| Priority | Condition | Shows |
|---|---|---|
| 1st | Active binge: 2+ episodes of same series in last 7 days, next episode available | Next episode of that series |
| 2nd | In-progress item (partially watched) | Resume that item |
| 3rd | NextUp exists, no recent velocity | Most recent series' next episode |
| 4th | Nothing to resume | Random from Recently Added |
| 5th | Empty library | Pinned Favorite |

Binge-velocity is derived from Jellyfin's API (`/Users/{id}/Items?SortBy=DatePlayed` + `/Shows/NextUp`), not local state. Syncs across all Jellyfin frontends.

**Idle behavior (nice-to-have):** After 30s no input, hero crossfades through items with Ken Burns pan on backdrop.

### Card Styles

Context-driven — each row declares its card style:

| Row | Card style | Rationale |
|---|---|---|
| Continue Watching | `landscape-inset` | Progress bar is key info, backdrop sets mood |
| Up Next | `landscape-inset` | Action-oriented |
| Recently Added (Movies) | `poster` | Poster is denser for browsing movies |
| Recently Added (Episodes) | `landscape` | Backdrop art suits episodes better |
| Upcoming Episodes | `landscape` | Info-heavy: air date, download status |
| Upcoming Movies | `poster` | Poster art is what you recognize |
| Games | `landscape-inset` | Matches Android TV style, shows metadata |
| Apps | `poster` | App icons are naturally portrait/square |
| Favorites | `landscape-inset` | Quick-access, action-oriented |
| Genre Rows | `poster` | Maximize items visible per row |

### Detail Overlays
- Frosted glass (backdrop-filter blur) with translucent panels.
- Triggered on long-press or info button.
- Shows full metadata, backdrop art, secondary actions.

### Animations
- Spring physics on focus transitions.
- Crossfade on hero banner changes.
- Smooth scroll with momentum on row navigation.

### Accent Color
- Single configurable accent color for progress bars, focus glow, category labels, badges.
- Defaults to KDE system color scheme.

## Game Streaming Integration

Games are first-class content. The full game library (installed and uninstalled) is browsable.

### Card States

| State | Visual | Enter action |
|---|---|---|
| Installed + VM ready | Full brightness, "Ready" badge | Launch via Moonlight |
| Installed + VM suspended | Full brightness, "Suspended" badge | Wake VM → Launch |
| Not installed | Dimmed, "Install" badge | FocusOverlay with install prompt |
| Installing | Progress bar overlay | Shows download progress |

### Installation Flow

1. Select uninstalled game → FocusOverlay shows details + "Install" action + estimated disk size + available space on gaming VM.
2. User confirms → backend calls game-sync install API (delegates to Lutris/Steam/Epic/GOG on gaming VM).
3. Progress polled and shown on card until complete.

### GPU Profile Override

- Default: automatic profile based on game metadata from game-sync.
- Override: gamepad Triangle/Y opens a quick picker popup with available profiles (Q-8C / Q-12C / Q-24C), recommended one highlighted.
- Override persists per-game in backend config.
- If selected profile unavailable (GPU in use), UI shows conflict and offers to preempt or queue.

### Launching

Action chain: Enter → Moonlight launch with Sunshine app ID → terranse GPU manager handles VM wake, vGPU allocation, Sunshine stream start. User experience: press Enter, wait a few seconds, game appears fullscreen.

## Waydroid Transparent Integration

Android apps appear in the Apps row, alongside any allowlisted PWAs. No Android homescreen ever.

### Requirements
- Waydroid with multi-window mode (`persist.waydroid.multi_windows true`).
- Waydroid session auto-started at login.
- `show-full-ui` never called.

### How It Works

1. **Discovery:** Provider scans `.desktop` files with `X-WayDroid-App` category.
2. **Launching:** `exec: waydroid app launch <package_name>`. Multi-window mode opens it as a normal Wayland window.
3. **Session lifecycle:** Backend monitors Waydroid session via D-Bus. If session isn't running, Android apps appear dimmed; selecting one auto-starts the session first.
4. **Unified presentation:** Android apps and allowlisted PWAs merge in one "Apps" row, sorted by frequency. The QML has no idea which is which.

### Not in v1
- No Android app internal state integration (e.g., Netflix "continue watching" via accessibility APIs) — future aspiration.
- No app store (Aurora Store etc.) — future aspiration.
- App installation via CLI/ADB only.

## Project Structure

```
home-player/
├── backend/
│   ├── home_player/
│   │   ├── __init__.py
│   │   ├── main.py
│   │   ├── models.py
│   │   ├── config.py
│   │   ├── cache.py
│   │   └── providers/
│   │       ├── __init__.py
│   │       ├── jellyfin.py
│   │       ├── sonarr.py
│   │       ├── radarr.py
│   │       ├── gamesync.py
│   │       ├── waydroid.py
│   │       ├── desktop.py
│   │       └── favorites.py
│   ├── pyproject.toml
│   └── tests/
├── containment/
│   └── org.kde.plasma.homeplayer/
│       ├── metadata.json
│       └── contents/
├── ansible/
│   └── roles/home-player/
├── docs/
│   └── superpowers/specs/
└── README.md
```

## Deployment

### Backend
- Python package installed via pip/pipx.
- Runs as `systemctl --user enable --now home-player-backend`.
- Config at `~/.config/home-player/config.yaml`.
- On first run with no config: generates template and exits with instructions.

### Containment
- Installed to `~/.local/share/plasma/plasmoids/org.kde.plasma.homeplayer/`.
- Depends on `plasma-bigscreen` being installed.
- Backend URL and accent color configurable via Bigscreen's settings overlay.

### Terranse Integration (optional)
- Ansible role (`home-player`) that installs backend + containment, templates config with correct URLs and 1Password refs, configures Waydroid multi-window, and sets Bigscreen to use our containment.

### Development Workflow
- Backend: `uvicorn home_player.main:app --reload`.
- Containment: `plasmashell --replace` or `plasmoidviewer` for isolated testing.
- Backend and containment can be developed independently — backend testable via curl, QML testable against mock JSON.

## Future Aspirations (Out of Scope for v1)

- Playback integration (pluggable player backends — Jellyfin web, JMP, mpv).
- Android app accessibility API integration (pull "continue watching" from Netflix etc.).
- Android app store (Aurora Store or similar).
- Music/audiobook providers.
- Home automation dashboard widgets (kiosk-style cards).
- Search overlay (KRunner-based).
- Multi-user support (Jellyfin user switching).
- Mobile companion app (the backend API could serve a web or mobile frontend too).
