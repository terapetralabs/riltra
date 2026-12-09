# Brand guidelines

These guidelines describe how the Riltra name, logo and colors are used. They are a **candidate** until the maintainers accept them, and some parts are explicitly interim (see [Status and open items](#status-and-open-items)).

## Identity

- Name: **riltra** in the wordmark and in commands (`riltra`); **Riltra** in running text.
- Descriptor: **Code Intelligence & Knowledge**
- Tagline: *Trace the flow. Understand the code.*

Use the descriptor and tagline exactly as written. They name a category and an invitation. They do not claim complete analysis of any code base, and product claims stay in the [README](../README.md) and the [capabilities guide](guide/capabilities.md).

**Idea: Rill + Tributary.** Small streams (a rill) join a larger one (a tributary meeting a river). In Riltra's identity the streams stand for scattered pieces of a repository (definitions, relationships, notes) and their confluence stands for a context you can trace. Design principle: convergence with traceability. The mark must not hide uncertainty: where the product reports unknown or partial evidence, the brand does not imply otherwise.

## Logo

The mark shows four streams, entering from the left at different points, joining at staggered positions and leaving as one flat-ended trunk. The streams stay separate by thin gaps inside the trunk, so each can still be followed. The asymmetry is part of the mark. Flat color only: no gradient, glow, shadow or texture.

Files are in [`assets/branding/`](../assets/branding/):

| File | Use |
|---|---|
| `logo-on-light.svg` | Horizontal logo on white or light backgrounds |
| `logo-on-dark.svg` | Horizontal logo on Deep Navy, Near Black or dark backgrounds |
| `logo-mono-black.svg` | One-color logo, Near Black, on white or light gray |
| `logo-mono-white.svg` | One-color logo, White, on Near Black or Deep Navy |
| `symbol-on-light.svg`, `symbol-on-dark.svg` | The mark without the wordmark |
| `social-preview.png` | Social preview image candidate, 1280 x 640 |
| `OFL-Inter.txt` | License text of the typeface the wordmark outlines come from |

The SVG files are self-contained: the wordmark is converted to outlines, and the files contain no scripts, embedded images, external references or font dependencies.

In a README or other Markdown, pick the file by color scheme and give it alt text (the paths below are for a README at the repository root; GitHub documents the `picture` element and relative image paths for this):

```html
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/branding/logo-on-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="assets/branding/logo-on-light.svg">
  <img alt="riltra logo" src="assets/branding/logo-on-light.svg" width="280">
</picture>
```

Never use one file for both schemes: the light logo has a Deep Navy wordmark and disappears on a dark page, and the dark logo has a White wordmark and disappears on a white page.

## Using the logo

- **Clear space:** keep at least a quarter of the symbol's height free on all sides, measured from the outermost ink of the logo (not from the edge of the SVG file).
- **Minimum size (interim, digital):** 32 px file height for the symbol and for the horizontal logo. Smaller sizes are not yet approved; see the small-size variant below.
- **Proportions:** do not rebuild the lockup. Use the supplied files, which fix the symbol size, the wordmark and the space between them.
- **Recognition without color:** the mark must be recognizable by shape alone. It has been checked in black, white, grayscale and simulated color-vision-deficiency views.
- **Do not** stretch, squeeze, rotate or mirror the logo; reorder or merge the streams; add shadow, glow or gradient; recolor outside the palette; retype the wordmark in another font; place it on a background where it loses contrast; or use the symbol below the minimum size.

## Colors

| Name | Hex | Use |
|---|---|---|
| Deep Navy | `#0B1F3B` | Dark surface; dark text and wordmark on white |
| Teal | `#14B8A6` | Accent on dark backgrounds only |
| River Blue | `#3B82F6` | Accent; not for normal-size text |
| Silver Gray | `#CBD5E1` | Secondary text on dark; neutral detail |
| Near Black | `#0A0F14` | Dark surface; high-contrast text on white; one-color logo |
| White | `#FFFFFF` | Light surface; text on dark |

Teal on white has a contrast ratio of only about 2.5:1, so Teal is used on dark backgrounds. Colors never carry meaning alone. Product status colors (warnings, evidence labels) are governed by the product, not by this page.

## Typography

The wordmark is set in **Inter SemiBold** (version 4.001, SIL Open Font License 1.1) and supplied only as vector outlines; no font file is part of the repository. Documentation inherits the typography of the platform that displays it. Inter and a system monospace font are the suggested choices for any future designed material.

## Social preview

`assets/branding/social-preview.png` (Deep Navy background, the logo, the descriptor and the tagline) is a candidate for the repository's social preview. GitHub accepts PNG, JPG or GIF under 1 MB, at least 640 x 320 px, and recommends 1280 x 640 px. It has not been uploaded, and the repository settings have not been changed.

## Status and open items

- **Small-size variant (interim candidate, not in the repository):** a three-stream form for 16 to 31 px is being evaluated. The final decision has not been taken, so it is not published here and must not be used as a favicon or application icon until the contexts of use are defined and it is accepted.
- **Real-context tests:** favicon, application icon, print, Safari and high-density screens have not been tested.
- **Asset license and trademark:** the repository code is Apache-2.0. The terms for the logo and name (license, trademark-use rules) have not been decided, and no trademark clearance or registration is claimed. Until this is decided, treat the files in `assets/branding/` as candidate brand assets and do not assume they may be reused as a logo for other projects.
- **Source files:** the editable build sources for the logo are kept outside this repository for now.
- **Changes:** changes to these guidelines are made through review, with the date and reason recorded in the commit message.
