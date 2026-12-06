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
home-badge-downloading-percent = Downloading { $percent }
home-badge-queued = Queued
home-badge-stalled = Stalled
home-badge-importing = Importing…
home-badge-blocked = Needs attention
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
home-ha-empty = Nothing to show. Set the floor with { $key } in the backend's config.
home-ha-on = On
home-ha-on-brightness = On · { $percent }
home-ha-off = Off
home-ha-unlocked = Unlocked
home-ha-locked = Locked
home-ha-moods = Moods
home-ha-house = House
home-ha-all-lights = All lights
home-ha-unreachable = Unreachable
home-ha-done = Done
home-ha-unlock-ask = Unlock the front door?
home-ha-following-on = Follows the film after { $hour } · On
home-ha-following-off = Follows the film after { $hour } · Off
home-ha-yes = Yes
home-ha-no = No
home-ha-brightness = Brightness
home-ha-goodnight-ask = Goodnight?
home-ha-goodnight-and-sleep = Goodnight and sleep
home-ha-just-sleep = Just sleep
home-ha-goodnight-failed = Couldn't reach Home Assistant
