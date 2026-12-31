# Translations

The labels are not in the code: they are in the `i18n` folder, one file per language, in the [Fluent](https://projectfluent.org) format. English (`en.ftl`) is the base; Italian (`it.ftl`) is the first translation.

The program follows the language of the system and falls back to English.

## Adding a language

1. Copy `i18n/en.ftl` to `i18n/<code>.ftl`, for example `fr.ftl`.
2. Translate what follows each `=`. Leave the keys and the values in braces, such as `{ $message }`, as they are. In menus, `_` precedes the letter that selects the entry from the keyboard.
3. Add the language to `LANGUAGES` in `src/bin/scrptor/i18n.rs`.
4. Run `cargo test`: it checks that no label is missing.

The templates are apart, in `templates/<code>`: `src/templates.rs` says which languages have them, and the others get the English ones.

To try a language: `LANGUAGE=it target/release/scrptor`. It needs a system locale other than `C`.

## Adding a label

Add it to every file in `i18n` and use it with `tr("key")`. The tests report missing and unused labels.
