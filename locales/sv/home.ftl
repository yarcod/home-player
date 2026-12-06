row-continue-watching = Fortsätt titta
row-up-next = Nästa avsnitt
row-recently-added-movies = Nyligen tillagda filmer
row-recently-added-episodes = Nyligen tillagda avsnitt
row-games = Spel
row-apps = Appar
row-favorites = Favoriter
row-upcoming-movies = Kommande filmer
row-upcoming-episodes = Kommande avsnitt

# The side rail
home-rail-label = Meny
home-section-home = Hem
home-section-movies = Filmer
home-section-tv = TV
home-section-games = Spel
home-section-apps = Appar
home-section-home-assistant = Home Assistant
home-section-settings = Inställningar
home-section-desktop = Skrivbord
home-desktop-unavailable = Skrivbord (endast TV-boxen)
home-empty-apps = Inga appar ännu. Lägg till de du vill ha under apps i konfigurationen.
home-empty-default = Inget att visa ännu. Kontrollera att Jellyfin går att nå.

# The app's own states
home-loading = Laddar…
home-boot-error-title = Backend svarar inte
home-boot-hint = Starta den med { $command }, så återhämtar sig sidan av sig själv.

# The hero
home-play = Spela upp
home-play-game = Spela
home-resume = Fortsätt
home-more-info = Mer info
home-slide-of = Bild { $number } av { $count }
home-time-left = { $time } kvar

# Cards
home-requests = Förfrågningar
home-requests-waiting = { $count } väntar på godkännande
home-season-episodes = Säsong { $season }, { $episodes ->
    [one] 1 avsnitt
   *[other] { $episodes } avsnitt
}
home-seasons-episodes = { $seasons ->
    [one] 1 säsong
   *[other] { $seasons } säsonger
}, { $episodes ->
    [one] 1 avsnitt
   *[other] { $episodes } avsnitt
}
home-install-queued = I kö
home-install-installing = Installerar
home-install-installing-pct = Installerar { $percent }
home-install-verifying = Verifierar
home-install-verifying-pct = Verifierar { $percent }
home-install-failed = Installationen misslyckades
home-install-cancelled = Installationen avbröts
home-install-interrupted = Installationen avbröts oväntat
home-badge-available = Nu tillgänglig
home-badge-downloading = Laddar ner
home-badge-downloading-percent = Laddar ner { $percent }
home-badge-queued = I kö
home-badge-stalled = Står still
home-badge-importing = Importerar…
home-badge-blocked = Behöver åtgärd
home-badge-searching = Söker…
home-badge-approved = Godkänd
home-badge-requested = Begärd

# The volume bar
home-muted = Ljud av

# Home Assistant
home-ha-title = Home Assistant
home-ha-loading = Frågar Home Assistant…
home-ha-failed = Home Assistant går inte att nå just nu.
home-ha-unconfigured = Home Assistant är inte kopplat ännu. Lägg till { $key } i backendens konfiguration, som docs/tv-box-power.md beskriver.
home-ha-empty = Inget att visa. Ange våningen med { $key } i backendens konfiguration.
home-ha-on = På
home-ha-on-brightness = På · { $percent }
home-ha-off = Av
home-ha-unlocked = Upplåst
home-ha-locked = Låst
home-ha-moods = Stämning
home-ha-house = Huset
home-ha-all-lights = Alla lampor
home-ha-unreachable = Ej nåbar
home-ha-done = Klart
home-ha-unlock-ask = Lås upp ytterdörren?
home-ha-following-on = Följer filmen efter { $hour } · På
home-ha-following-off = Följer filmen efter { $hour } · Av
home-ha-yes = Ja
home-ha-no = Nej
home-ha-brightness = Ljusstyrka
home-ha-goodnight-ask = Godnatt?
home-ha-goodnight-and-sleep = Godnatt och sov
home-ha-just-sleep = Bara sov
home-ha-goodnight-failed = Kunde inte nå Home Assistant
