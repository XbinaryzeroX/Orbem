# Orbem logo: Gem

**Idea:** the `</>` of code rebuilt as one bold shape: a rounded diamond split by a 75° slash into a `<` and a `>`.
Designed 2026-12-09 with the logo-design skill (github.com/kaankiziltug/logo-design-skill): concepts in greyscale
first, then colour, a constructed wordmark, the skill's SVG audit (100/100 on every master) and its test sheet
(16–256 px, one colour, reversed, squint, mirror/rotate, app-grid and favicon contexts).

## Files (`final/`)

| File | Use |
|---|---|
| `orbem-symbol.svg` | The mark in Orbem Violet. Default. |
| `orbem-symbol-black.svg` / `-white.svg` | One-colour versions (print, dark backgrounds) |
| `orbem-symbol-small.svg` | Small-size cut (wider slash): use at 32 px and below |
| `orbem-horizontal.svg` (+ `-reversed`, `-black`) | Mark + wordmark side by side |
| `orbem-stacked.svg` | Mark above the wordmark |
| `orbem-wordmark.svg` | "orbem" alone |
| `orbem-app-icon.svg` / `-small.svg` | White mark on a violet tile |
| `orbem.ico` | Windows app icon, 16–256 px (small cut at 16–32), used by the app (`src-tauri/icons/icon.ico`) |
| `png/` | App-icon PNGs, 16–512 px |
| `web/` | favicon.ico, favicon.svg, web manifest and `<head>` snippet |

Rebuild everything with `python -I build_final.py` then `python -I make_ico.py final/orbem.ico` (run in this folder).

## Colours

| Name | HEX | RGB | Use |
|---|---|---|---|
| Orbem Violet | `#5B4DFF` | 91 77 255 | The mark, the app-icon tile |
| Ink | `#14121F` | 20 18 31 | Wordmark and text |
| White | `#FFFFFF` | 255 255 255 | Mark on violet or dark backgrounds |

Violet keeps the colour of the old purple icon and stays clear of the big AI brands (terracotta, black/teal,
blue gradients). White on Violet has a contrast ratio of 5.3:1 (passes WCAG AA for text); Ink on white is 18.5:1.

## Rules

- **Clear space:** keep at least ¼ of the mark's height
  free of other elements on every side.
- **Minimum size:** mark 16 px (use the small cut up to 32 px); horizontal lockup 96 px wide.
- **Backgrounds:** Violet mark on white or light grey; white mark on Violet, black or photos dark enough to keep it
  readable. On a busy photo use the white mark on a Violet tile.
- **Don't:** rotate, re-colour the halves differently, add gradients, shadows or outlines, close or widen the
  slash, stretch it, put the old `</>` text next to it, or retype the wordmark in a font (it's drawn by hand).

## Wordmark

"orbem" in custom geometric lowercase drawn as outlines (rings and bars, one stroke weight). No font file or licence
is needed. The app was renamed from aicoder to Orbem on 2026-12-09; the mark stayed the same.

## Before public use

A logo can't be guaranteed free of conflicts. Before using Orbem publicly or commercially, run a trademark search
for the name and a reverse image search for the mark.
