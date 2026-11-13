row-continue-watching = Continue Watching
row-up-next = Up Next
row-recently-added-movies = Recently Added Movies
row-recently-added-episodes = Recently Added Episodes
row-games = Games
row-apps = Apps
row-favorites = Favorites
row-upcoming-movies = Upcoming Movies
row-upcoming-episodes = Upcoming Episodes

# The side rail
home-rail-label = Sections
home-section-home = Home
home-section-movies = Movies
home-section-tv = TV
home-section-games = Games
home-section-apps = Apps
home-section-home-assistant = Home Assistant
home-section-settings = Settings
home-section-desktop = Desktop
home-desktop-unavailable = Desktop (TV box only)
home-empty-apps = No apps yet. Add the ones you want under apps in the config.
home-empty-default = Nothing to show yet. Check that Jellyfin is reachable.

# The app's own states
home-loading = Loading…
home-boot-error-title = Can’t reach the backend
home-boot-hint = Start it with { $command }, then this page recovers on its own.

# The hero
home-play = Play
home-play-game = Play
home-resume = Resume
home-more-info = More info
home-slide-of = Slide { $number } of { $count }
home-time-left = { $time } left

# Cards
home-requests = Requests
home-requests-waiting = { $count } waiting for approval
home-season-episodes = Season { $season }, { $episodes ->
    [one] 1 episode
   *[other] { $episodes } episodes
}
home-seasons-episodes = { $seasons ->
    [one] 1 season
   *[other] { $seasons } seasons
}, { $episodes ->
    [one] 1 episode
   *[other] { $episodes } episodes
}
home-install-queued = Queued
home-install-installing = Installing
home-install-installing-pct = Installing { $percent }
home-install-verifying = Verifying
home-install-verifying-pct = Verifying { $percent }
home-install-failed = Install failed
home-install-cancelled = Install cancelled
home-install-interrupted = Install interrupted
home-badge-available = Now available
home-badge-downloading = Downloading
home-badge-searching = Searching…
home-badge-approved = Approved
home-badge-requested = Requested

# The volume bar
home-muted = Muted

# Home Assistant
home-ha-title = Home Assistant
home-ha-loading = Asking Home Assistant…
home-ha-failed = Can't reach Home Assistant right now.
home-ha-unconfigured = Home Assistant isn't connected yet. Add { $key } to the backend's config, as docs/tv-box-power.md describes.
home-ha-empty = Nothing to show. Give the entities you want here the { $label } label in Home Assistant.
home-ha-run = Run
home-ha-on = On
home-ha-on-brightness = On · { $percent }
home-ha-off = Off
home-ha-unlocked = Unlocked
home-ha-locked = Locked
home-ha-open = Open
home-ha-closed = Closed
