# Design

Scope: the **settings window** (and its first-run onboarding). The character window keeps the developer's own art and its light speech bubble.

## World: compact black-and-white console (was: darkroom contact sheet)

Black and white, compact and quiet, like a professional desktop utility. A dark ground, a slim side navigation (line icon + Lao label, the current section printed white), small 13px type, 32px controls, and the Save row pinned to the bottom of every page so it is always reachable. No colour and no decoration: rank comes from light (white → silver → graphite), weight and line. Window: 640×500 (min 560×420).

## Tokens (`src/settings/settings.css`, scoped to `html.settings-window`)

| Token | Value | Use |
|---|---|---|
| `--n-ground` | #0e0e0d | window ground |
| `--n-side` | #080808 | side navigation |
| `--n-surface` | #151514 | inputs, panels |
| `--n-raise` | #1e1e1c | hover, segmented track |
| `--n-line` | #34332f | hairlines, borders |
| `--n-line-strong` | #57554f | hovered borders |
| `--n-print` | #f2efe6 | primary text, white buttons, current nav row |
| `--n-silver` | #b3b1aa | secondary text (≥ 7:1 on ground) |
| `--n-graphite` | #8c8a84 | muted text, placeholders (≥ 5:1 on ground) |
| `--n-danger` | #f2efe6 on dashed rule | danger is shown by a dashed "cut here" rule and isolation, not by colour |

Radii: 6px. Shadows only on the floating toast.

## Type

- Noto Sans Lao (self-hosted via @fontsource): body 13px / 1.5, labels 12px 600, page title 17px 700.

## Components

- **Side nav:** 156px; rows of icon + label; hover = surface tint; current = white row with black text.
- **Save row:** sticky at the bottom of each page, hairline above it.
- **Groups (`Group`, `Row`, `More` in `src/settings/Group.tsx`, styles in `groups.css`):** every page is built from titled groups. A group = 12px 600 silver heading, optional graphite note, then a framed surface panel of rows split by hairlines. A row = label (13px print) + hint (12px graphite) on the left, control on the right (176px column, 210px `wide`, switches take their own width); `stack` puts wide controls (URL, key, model, sliders) under the label. Fields inside a panel use the ground colour so they read as wells. Rarely changed settings fold into `More` ("ຂັ້ນສູງ") at the end of a group. A note that belongs to a row (`.n-sub`: installed, download, warning) follows it with no hairline between. No boxes inside boxes.
- **Icons in buttons:** drawn line icons from `noir.tsx` (speaker, download, warn, refresh, mic), never emoji.
- **Buttons:** primary = white fill, black text; secondary = hairline outline; text buttons = silver, underlined. 32px tall.
- **Switches:** dark track with grey knob; on = white track, black knob.
- **Inputs/selects:** dark surface, hairline border, white border on focus, custom chevron.
- **Segmented tabs:** hairline frame, selected segment white.
- **Onboarding stepper:** three numbered steps; the current one has a white number disc.
- **Danger group:** dashed border (no colour).
- **Browser surfaces:** inverted selection, white caret, thin graphite scrollbars, white focus ring.
