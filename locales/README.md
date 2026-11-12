# Locales

Translations are Fluent (`.ftl`) files, one directory per language tag
(`en/`, `sv/`). `web/build.rs` parses them at build time (a syntax error fails
the build) and generates one `i18n::t::<name>()` function per English message.

## Add a string

1. Add it to the English file first (`locales/en/<area>.ftl`). Keys are
   kebab-case and prefixed by the file (`settings-title`).
2. Add the same key to every other language directory. A test fails if a
   language lacks a key or has one English does not.
3. Use it as `t::settings_title()` (variables become parameters, in order of
   first appearance).

## Add a language

1. Copy `locales/en/` to `locales/<tag>/`.
2. Translate every value, including `language-name` (the language's own name).
3. Rebuild. The language appears in the picker automatically.
