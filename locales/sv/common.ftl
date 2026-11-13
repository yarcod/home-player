language-name = Svenska
common-back = Tillbaka
common-cancel = Avbryt
common-ok = OK
common-episodes-count = { $count ->
    [one] 1 avsnitt
   *[other] { $count } avsnitt
}
common-minutes-count = { $count ->
    [one] 1 minut
   *[other] { $count } minuter
}
# Genre names the backend sends in English; the key is the lowercased name with spaces and & as hyphens.
genre-action = Action
genre-adventure = Äventyr
genre-animation = Animerat
genre-comedy = Komedi
genre-crime = Kriminal
genre-documentary = Dokumentär
genre-drama = Drama
genre-family = Familj
genre-fantasy = Fantasy
genre-history = Historia
genre-horror = Skräck
genre-music = Musik
genre-mystery = Mysterium
genre-romance = Romantik
genre-science-fiction = Sci-fi
genre-tv-movie = TV-film
genre-thriller = Thriller
genre-war = Krig
genre-western = Västern
genre-kids = Barn
genre-news = Nyheter
genre-reality = Reality
genre-soap = Såpopera
genre-talk = Pratshow
genre-politics = Politik

# Errors from the backend, by the code it sends (error-<code with _ as ->).
error-close-failed = Det gick inte att stoppa det som körs.
error-install-running = Ett spel laddas ner. Om grafikprofilen byts avbryts nedladdningen.
error-unknown-game = Spelet finns inte.
error-game-not-launchable = Spelet går inte att starta härifrån.
error-no-such-store = Spelbutiken finns inte.
error-no-launch-session = Inget håller på att startas.
error-gamesync-not-configured = Installation av spel är inte inställd.
error-not-installable = Det går inte att installera härifrån.
error-gaming-vm-off = Spel-datorn är avstängd. Starta ett spel eller öppna Steam för att väcka den och försök igen.
error-server-status = Servern svarade { $status }.

# Running times and time left, short: "52 min", "2 h", "1 h 20 min"
common-duration-minutes = { $minutes } min
common-duration-hours = { $hours } h
common-duration-hm = { $hours } h { $minutes } min
