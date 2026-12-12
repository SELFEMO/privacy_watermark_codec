# Documentation translations

The GitHub Pages site keeps English and Simplified Chinese strings in the `translations` object near the bottom of `docs/index.html`.

To add a language:

1. Copy `language-pack.template.json` and rename it with a BCP 47 language tag.
2. Translate every value while keeping all keys unchanged.
3. Add the language object to `translations` in `docs/index.html`.
4. Extend `normalizeLanguage` and the language-switch control.
5. Open `docs/index.html?lang=<tag>` and verify desktop and mobile layouts.

The template is a contributor aid. The current page remains dependency-free so it can be served directly from a repository `docs/` directory.
