language-name = English
common-back = Back
common-cancel = Cancel
common-ok = OK
common-episodes-count = { $count ->
    [one] 1 episode
   *[other] { $count } episodes
}
common-minutes-count = { $count ->
    [one] 1 minute
   *[other] { $count } minutes
}
# Test fixture: exists only in English, to prove the fallback chain.
test-only-english = English only
# Genre names the backend sends in English; the key is the lowercased name with spaces and & as hyphens.
genre-action = Action
genre-adventure = Adventure
genre-animation = Animation
genre-comedy = Comedy
genre-crime = Crime
genre-documentary = Documentary
genre-drama = Drama
genre-family = Family
genre-fantasy = Fantasy
genre-history = History
genre-horror = Horror
genre-music = Music
genre-mystery = Mystery
genre-romance = Romance
genre-science-fiction = Science Fiction
genre-tv-movie = TV Movie
genre-thriller = Thriller
genre-war = War
genre-western = Western
genre-kids = Kids
genre-news = News
genre-reality = Reality
genre-soap = Soap
genre-talk = Talk
genre-politics = Politics

# Errors from the backend, by the code it sends (error-<code with _ as ->).
error-close-failed = Couldn't stop what's running.
error-install-running = A game is downloading. Changing the GPU profile would stop it.
error-unknown-game = That game isn't available.
error-game-not-launchable = That game can't be started from here.
error-no-such-store = That game store isn't available.
error-no-launch-session = Nothing is starting right now.
error-gamesync-not-configured = Game installs aren't set up.
error-not-installable = That can't be installed from here.
error-gaming-vm-off = The gaming PC is off. Start a game or open Steam to wake it, then try again.
error-server-status = The server answered { $status }.

# Running times and time left, short: "52 min", "2 h", "1 h 20 min"
common-duration-minutes = { $minutes } min
common-duration-hours = { $hours } h
common-duration-hm = { $hours } h { $minutes } min
