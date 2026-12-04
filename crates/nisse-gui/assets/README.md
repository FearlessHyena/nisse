# Pictures and fonts

Nisse has two picture styles, chosen in Settings > Picture style (`Theme.art-style`); `ui/components/nisse_theme.slint`
(the `Art` global) picks each screen's picture from one of these folders.

| Folder | What | From |
|---|---|---|
| `art/classic/` | The original drawings, shown as "Lagom" in Settings: banners 900x210 (SVG), `sprites/` the goat ride and the lantern | The approved design ("Nisse UI Mockups v2"); the banners were `ui/images/banners/` before. Renamed: `safety-copies` → `safety`, `restore-done` → `restore-result`, `moveprogress` → `migrate-progress` |
| `art/storybook/` | Painted banners, shown as "Hygge" in Settings: 2400x480 (JPEG), `sprites/` PNGs at twice their size on screen | The design handoff of 4 Dec 2026 (made with Gemini). Restore's result screen reuses `restore.jpg`. `migrate.jpg` and `migrate-progress.jpg` are swapped from the handoff: the Nisse comes closer to the house while games are copied |
| `fonts/` | Fraunces 72pt Bold and SemiBold, for the banner titles | [undercasetype/Fraunces](https://github.com/undercasetype/Fraunces) `fonts/ttf/`, under the SIL Open Font License 1.1 (`fonts/OFL.txt`, from Google Fonts' copy). The static fonts, because Slint shows a variable font only at its default weight (Black) |

Slint stores them in the program as they are (`EmbedFiles` in `build.rs`) and decodes each when it is first shown.
