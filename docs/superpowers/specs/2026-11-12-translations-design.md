# Translations: Home Player in Swedish, and any language after it

## Why

Home Player's own words (menus, buttons, row titles, launch screens, errors)
are English only. The household speaks Swedish, so Home Player should speak
Swedish by default. Daniele also wants the work done so that adding a third
language later is a matter of writing one set of files, not touching code.

Daniele's words on the design: every string becomes a clear named variable
that any language can fill in; translations live in one easily found place,
laid out the way such projects usually are.

## Scope

In: every piece of text Home Player itself puts on screen.

- The web UI (`web/src`, about 150–250 strings across ~50 files): home screen,
  browse and details pages, player controls, launch and quit screens, the
  in-game menu, settings, dialogs, errors, and screen reader labels.
- Row titles the backend makes up: Continue Watching, Up Next, Recently Added
  Movies, Recently Added Episodes (`providers/jellyfin.py`), Games
  (`providers/gamesync.py`), Apps (`providers/desktop.py`, `waydroid.py`).
- Messages the backend sends that the UI shows as they are (for example
  "Couldn't stop what's running." in `main.py`).
- Genre names. Home Player already merges Jellyfin's mixed-language genres into
  one English name each (`genres.py`), so the names shown are Home Player's
  own list and get translated like any other text. (My call; the settings
  page already promises "Genres use this language too".)
- Dates and numbers Home Player formats itself (`components/cards.rs` builds
  dates by hand today).

Out, for now (Daniele: "start with home-player text, then we change the other
parts"):

- Titles, descriptions and other metadata from Jellyfin, game-sync, IGDB or
  Steam.
- Library names and anything else a person typed into another system.
- The shell's window title and log lines.
- Sorting and the A–Z index (see "Open question").

## Goals

1. Swedish is the default language on a fresh install.
2. Settings has a Language choice listing every language Home Player has, each
   named in itself ("Svenska", "English"). Choosing one changes the UI at once,
   without a restart.
3. Every string in code is a named key, never literal text. A misspelt or
   missing key fails the build, not the TV.
4. A key missing from one language's files falls back to English on screen,
   and a test lists every such gap so none ships unnoticed.
5. Adding a language means adding a folder of files. Nothing in Rust or Python
   changes.

## Non-goals

- Right-to-left layouts.
- Translating anything outside Home Player's own text (see Scope).
- A translation service or editor UI; the files are edited by hand.

## Anti-goals

- Text that reads like a machine translation. Swedish on the TV should sound
  like Swedish TV menus ("Fortsätt titta", not "Fortsätt att titta på").
- English sentences built from fragments ("Recently " + "Added" + " Movies"),
  which no other language can follow. Each language gets whole sentences.
- A wrong key showing up on the TV as `row-continue-watching`.

## Design

### Format: Project Fluent

Translations use Mozilla's Fluent (`.ftl` files), the format Firefox and many
Rust projects use. It handles plurals ("1 avsnitt" / "3 avsnitt"), grammatical
variants and placeholders inside the translation itself, so code passes values
and each language decides the sentence around them.

### Where the files live

```
locales/
  en/            English: the source language and the fallback
    home.ftl
    browse.ftl
    details.ftl
    player.ftl
    games.ftl
    settings.ftl
    common.ftl   buttons, errors, genres, things used everywhere
  sv/
    (the same files)
  README.md      how to add a language or a string
```

At the repository root, so they are found without knowing which part of the
code uses them. One file per area of the UI keeps each file short enough to
translate in one sitting. (The split itself is left to the builder; the rule is
"one file per screen area, same names in every language".)

English is the source: new strings are written in English first, with a
comment saying where they appear when that isn't obvious from the key.

### Keys

Keys name what the text is for, grouped by area: `home-row-continue-watching`,
`player-subtitles-off`, `game-quit-to-library`. They are stable: changing the
English wording does not change the key.

### In the web UI

- The `.ftl` files are compiled into the web app, so there is nothing to fetch
  and nothing to go missing at runtime.
- Code reaches text through generated Rust names, one per key, with its
  placeholders as typed arguments, so `t::home_row_continue_watching()` or
  `t::episodes_count(n)`. A typo is a compile error; a forgotten argument is a
  compile error. The names are generated from the English files at build time.
- The current language is a reactive value at the top of the app; every text
  follows it, which is what makes switching instant.
- Dates and numbers go through the browser's `Intl` formatters with the current
  language, replacing the hand-built date in `cards.rs`.
- `<html lang>` follows the current language, so screen readers and
  hyphenation behave.

### Backend

- Rows Home Player makes up carry a `title_key` (`home-row-continue-watching`)
  next to `title`. The UI shows the key's translation when there is one, else
  `title` as it is. Rows named after something in another system (a Jellyfin
  library) keep only `title`.
- Errors the UI shows carry a `code` (several already do, like
  `close_failed`); the UI shows the code's translation and falls back to the
  English `message`.
- Genres go out under their English name, as now, and the UI translates them
  through keys (`genre-animation`). An unknown genre is shown as it came.
- The backend itself stays free of translations: it never needs to know the
  language.

### The language setting

- Stored by the backend as a household setting (`GET`/`PUT /api/settings`,
  `language: "sv"`), persisted next to its config, so the TV and an Android
  phone show the same language and it survives a reinstall of the TV.
  Default `sv` when nothing is stored. (My call; see "Open question".)
- The UI reads it on start, and the backend's live channel tells every client
  when it changes.
- The Settings page replaces today's "English — Swedish is coming" line with a
  Language row that opens a list of the available languages, built from the
  `locales/` folders at build time.

### Tests

- A test fails if any language has a key English lacks (a stale key) or any
  `.ftl` file fails to parse.
- A test prints every key a language is missing, and fails for Swedish, so
  Swedish is always complete; a future language can ship partly done.
- Existing UI tests that look for English text keep working by running in
  English, or switch to looking for the key's translation.

## Order of work (suggested)

1. The machinery, English only, with a few strings moved, to prove the build
   checks and the instant switch.
2. Move every web string to keys, area by area.
3. Backend `title_key`, error codes, genres.
4. The setting and the Language list.
5. Swedish translations, read through on the TV by Daniele before Swedish
   becomes the default.

## Left to the builder

- The Fluent crate and how the Rust names are generated (a `build.rs` over
  `locales/en/*.ftl` with `fluent-bundle`, or `leptos-fluent` if it gives the
  same compile-time checks under Leptos 0.6).
- The exact file split and key names.
- How the live channel announces the change.
- Where the backend stores the setting.

## Open question

- Should the A–Z index and alphabetical lists follow Swedish when Swedish is
  chosen? Today `letters.py` folds Å, Ä and Ö into A and O; in Swedish they are
  their own letters after Z. This belongs with the letter-jump and alpha-index
  work, and is noted here because the language setting would drive it.
