# Website translations

The [GitHub Pages site](../index.html) ships as a static page. It uses the inline `translations` object for English (`en`) and Simplified Chinese (`zh`). The JSON template is a contributor reference. The site does not fetch it.

## Edit an existing translation

1. Change matching keys in both languages. Keep the initial English HTML and [English template](language-pack.template.json) in sync with the English strings.
2. Use `data-i18n` on text elements and `data-label` for accessible names. Keep the parent Wiki page slug in `data-wiki` so language changes link to the matching chapter.
3. Open `index.html?lang=en` and `index.html?lang=zh-CN`. The URL takes priority over the saved language and browser locale. Check both themes and a narrow viewport.

Release badges share the tag from the latest published GitHub release. Translate the surrounding label only. Do not put a version number, package URL or Homebrew version in the translations.

## Add a language

Copy the template for translation, add the translated strings under a new language key, then extend language selection, document metadata and Wiki routing in `index.html`. Keep the demo text consistent when changing languages. Confirm that the corresponding Wiki pages exist before linking them.
