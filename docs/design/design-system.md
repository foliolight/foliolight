# Foliolight Design System

Status: v1.0. Source of truth for UI tokens (`app/ui/src/styles/tokens.css`), contrast verification (`tools/check-contrast.py`), and screen implementation.

## 1. Principles

1. **Quiet document reader.** The package content is the main event. Use warm-neutral greys, hairline 1px borders, almost no elevation shadow, and restrained motion so long review sessions stay calm.
2. **One amber accent, strictly scoped.** Amber appears only on buttons (solid for the primary one, a light tint for the others), current selection, keyboard focus, and active tab. Never use it for decorative flourishes, chart ramps, or warnings.
3. **Never color alone.** Every status, chart series, and state pairs color with an icon shape or fill pattern and plain words.
4. **Honest structure, plain language.** State what is in the file without inventing judgements. Every empty, loading, error, and read-only state explains what happened and offers one clear next step.
5. **Keyboard, screen reader, and zoom first.** Every control works by keyboard, announces state cleanly, honors Windows High Contrast (`forced-colors`), supports 90% to 160% in-app text scaling through one token, and reflows cleanly up to 400% browser zoom with no sideways page scroll.
6. **Offline and CSP-safe.** System fonts only, bundled MIT icons, static CSS custom properties with `data-theme` and `data-text-scale` attributes, zero remote assets, and zero runtime inline styles (`style-src 'self'`).

---

## 2. Color System

All tokens are declared in `app/ui/src/styles/tokens.css` for light mode (`:root`, `:root[data-theme="light"]`), dark mode (`:root[data-theme="dark"]` and `@media (prefers-color-scheme: dark)`), and Windows High Contrast (`@media (forced-colors: active)`). Every foreground/background pair is checked automatically by `tools/check-contrast.py` (4.5:1 minimum for text; 3.0:1 minimum for controls, focus rings, meaningful borders, status icons, and chart series).

### 2.1 Surfaces, Text, and Borders (Warm-Neutral Greys)

| Token | Light | Dark | Role |
| --- | --- | --- | --- |
| `--bg-canvas` | `#F5F3EF` | `#161412` | App chrome: toolbar, library panel, side panel, status bar |
| `--bg-surface` | `#FFFFFF` | `#1E1B18` | Main viewer, cards, table rows, popovers, dialogs |
| `--bg-surface-subtle` | `#FAF8F5` | `#26221E` | Table headers, secondary panels, input fills, recessed headers |
| `--bg-surface-hover` | `#EFECE6` | `#302B26` | Hover state for rows, tree items, and ghost buttons |
| `--bg-surface-active` | `#E5E0D8` | `#3B352F` | Pressed state for subtle controls and rows |
| `--bg-scrim` | `#1C1917` | `#0C0A09` | Modal dialog backdrop (opacity `--scrim-opacity`: `0.45` light / `0.6` dark) |
| `--text-primary` | `#1C1917` | `#F5F2ED` | Primary body copy, headings, cell values, labels |
| `--text-secondary` | `#57534E` | `#C9C3BA` | Field labels, breadcrumbs, supporting descriptions |
| `--text-muted` | `#5F5953` | `#A8A29B` | Captions, metadata, placeholders, empty-cell markers |
| `--text-disabled` | `#76706A` | `#857E77` | Disabled control labels (always paired with `disabled` semantics) |
| `--text-inverse` | `#FAF8F5` | `#1C1917` | Text on dark/inverse fills |
| `--border-subtle` | `#E5E0D8` | `#332E29` | Hairline decorative dividers between panes and table rows |
| `--border-default` | `#D6D0C6` | `#47403A` | Card frames, tab strip rules, popover outlines |
| `--border-strong` | `#78716C` | `#968E86` | Meaningful control boundaries: inputs, checkboxes, secondary buttons, splitters (>= 3:1) |

### 2.2 Accent (Amber — Scoped Strictly)

Amber is permitted ONLY on: (1) buttons, solid for the primary one and a light tint (`--action-*`) for the others, (2) selected row/item, (3) keyboard focus indicator, and (4) active tab indicator/links. Light mode never places `#F59E0B` as text on white or as an unbordered light-surface stroke; it pairs dark ink `#1C1917` on `#F59E0B`, adds a `#B45309` boundary around primary buttons, and uses deep burnt orange `#9A3412` for links and focus rings.

| Token | Light | Dark | Role |
| --- | --- | --- | --- |
| `--accent-fill` | `#F59E0B` | `#F59E0B` | Primary button fill |
| `--accent-fill-hover` | `#E08B00` | `#FBBF24` | Primary button hover fill |
| `--accent-fill-active` | `#CA7B00` | `#D97706` | Primary button pressed fill |
| `--accent-on-fill` | `#1C1917` | `#161412` | Dark text and icon on all amber fills (>= 5.28:1 light, >= 5.77:1 dark) |
| `--accent-text` | `#9A3412` | `#FBBF24` | Links, active tab label emphasis, jump-to links |
| `--accent-text-hover` | `#7C2D12` | `#FDE68A` | Hovered link text |
| `--accent-border` | `#B45309` | `#F59E0B` | Primary button 1px edge, active tab 2px underline, selected row 3px left bar |
| `--accent-selection-bg` | `#FEF3D9` | `#3A2B14` | Selected tree node, table row, or chip active surface |
| `--focus-ring` | `#9A3412` | `#FBBF24` | Keyboard `:focus-visible` 2px outline |

### 2.3 Source View Syntax Highlighting

All syntax tokens meet >= 4.5:1 against `--bg-surface`.

| Token | Light | Dark | Role |
| --- | --- | --- | --- |
| `--syntax-key` | `#1E40AF` | `#93C5FD` | Object keys, XML element names |
| `--syntax-string` | `#065F46` | `#6EE7B7` | String values |
| `--syntax-number` | `#9A3412` | `#FBBF24` | Numeric literals |
| `--syntax-boolean` | `#6D28D9` | `#C4B5FD` | Boolean literals |
| `--syntax-null` | `#5F5953` | `#A8A29B` | Null literals, comments |
| `--syntax-punctuation` | `#57534E` | `#C9C3BA` | Braces, brackets, colons, tags |

---

## 3. Status Treatments

Every status always renders **icon + word + distinct visual container**. None can be confused with the amber accent:

- The amber accent uses saturated orange-amber (`#F59E0B` solid fill or `#9A3412` text/ring) with **no status icon**.
- **Looks like** uses a pale lemon-ochre tint, a **1.5px dashed border**, and a half-filled circle (`CircleHalf`) with the word "Looks like".
- **Warning** uses a muted olive-brass tint, a **3px solid left bar** (or solid olive-brass pill border), and a triangle (`Warning`) with an explicit word ("Warning", "Partial", "Changed", "Differences").

| Status | Phosphor Icon (`fill` in badges) | Required Word(s) | Border / Shape Treatment | Light (`bg` / `text` / `border` / `icon`) | Dark (`bg` / `text` / `border` / `icon`) |
| --- | --- | --- | --- | --- | --- |
| **Matches** (and `success`) | `CheckCircle` | "Matches", "Match", "Implemented", "Up to date" | 1px solid border; 3px solid left bar on notices | `#ECFDF5` / `#065F46` / `#047857` / `#047857` | `#102A1F` / `#6EE7B7` / `#34D399` / `#34D399` |
| **Looks like** | `CircleHalf` | "Looks like" | **1.5px dashed** border; lists exact differences beside or below | `#FEF9C3` / `#6B4408` / `#8F6008` / `#855606` | `#2A2410` / `#FEF08A` / `#EAB308` / `#FDE047` |
| **Not recognized** | `Question` | "Not recognized" | **1.5px dashed** cool-stone border | `#F2EFEA` / `#44403C` / `#756E68` / `#57534E` | `#272320` / `#DDD8D2` / `#9E968E` / `#C4BDB5` |
| **Warning** | `Warning` | "Warning", "Changed", "Partial", "Estimated" | 1px solid border + **3px solid left bar** on notices; olive-brass hue distinct from amber | `#F6F3DB` / `#574D05` / `#7A6C08` / `#6E6107` | `#262512` / `#EAE070` / `#C9BC3B` / `#E0D352` |
| **Danger** | `XCircle` | "Overdue", "Does not match", "Error", "Blocked", "Failed" | 1px solid border + **3px solid left bar** on notices | `#FEF2F2` / `#991B1B` / `#B91C1C` / `#B91C1C` | `#331616` / `#FCA5A5` / `#F87171` / `#F87171` |
| **Info** | `Info` | "Info", "Informational", "Planned", "New system" | 1px solid border + **3px solid left bar** on notices | `#EFF6FF` / `#1E40AF` / `#1D4ED8` / `#1D4ED8` | `#14243B` / `#93C5FD` / `#60A5FA` / `#60A5FA` |
| **Neutral** | `MinusCircle` | "Not stated", "Not applicable", "Unclassified", "Neutral" | 1px solid warm-stone border | `#F5F3EF` / `#44403C` / `#78716C` / `#57534E` | `#292521` / `#D6D1CA` / `#968E86` / `#B8B1A9` |

---

## 4. Chart Palette and Data Visualization

### 4.1 8-Color Qualitative Palette (Color-Blind-Safe, Not Accent Shades)

Series slots 1 through 8 keep the same hue identity across light and dark themes and avoid the amber accent family completely. Every color meets >= 3.0:1 against both `--bg-surface` and `--bg-surface-subtle`. Adjacent slots (including wrap-around `8 -> 1`) alternate luminance and orthogonal chromatic axes so they remain clearly distinguishable under normal vision, deuteranopia, protanopia, and tritanopia.

| Slot | Token | Hue Name | Light | Dark | SVG Pattern Pairing (for stacked bars, donuts, and high contrast) |
| --- | --- | --- | --- | --- | --- |
| 1 | `--chart-1` | Cobalt blue | `#1E40AF` | `#5B9BF8` | Solid fill |
| 2 | `--chart-2` | Teal | `#0D9488` | `#5EEAD4` | Diagonal hatch (45 deg, 2px stroke, 6px pitch) |
| 3 | `--chart-3` | Berry crimson | `#9F1239` | `#F43F5E` | Dotted grid (1.5px radius, 6px pitch) |
| 4 | `--chart-4` | Cerulean sky | `#0284C7` | `#7DD3FC` | Reverse diagonal hatch (-45 deg, 2px stroke, 6px pitch) |
| 5 | `--chart-5` | Deep violet | `#6D28D9` | `#A78BFA` | Vertical stripes (2px stroke, 6px pitch) |
| 6 | `--chart-6` | Emerald green | `#15803D` | `#4ADE80` | Horizontal stripes (2px stroke, 6px pitch) |
| 7 | `--chart-7` | Cool slate | `#475569` | `#7E8EA3` | Cross-hatch (45/-45 deg, 1.5px stroke, 7px pitch) |
| 8 | `--chart-8` | Moss olive | `#4D7C0F` | `#BEF264` | Open rings / sparse diamonds (2px stroke, 8px pitch) |

Supporting chart tokens:
- `--chart-gridline`: `#E5E0D8` (light) / `#332E29` (dark)
- `--chart-axis`: `#78716C` (light) / `#968E86` (dark) (>= 3:1 against `--bg-surface`)

### 4.2 Matrix Heatmap Sequential Scale

Cross-tab matrices use a 5-step cool slate-blue scale (never amber) with printed tabular counts in every cell. Each cell pairs its background with a contrast-checked foreground (>= 4.5:1):

| Level | Token | Light Fill | Light Text Token | Dark Fill | Dark Text Token |
| --- | --- | --- | --- | --- | --- |
| 0 (empty / zero) | `--chart-matrix-0` | `#FAF8F5` | `--text-muted` (`#5F5953`) | `#26221E` | `--text-muted` (`#A8A29B`) |
| 1 (low) | `--chart-matrix-1` | `#E0ECF8` | `--text-primary` (`#1C1917`) | `#1D2C3F` | `--text-primary` (`#F5F2ED`) |
| 2 (medium) | `--chart-matrix-2` | `#B8D4F0` | `--text-primary` (`#1C1917`) | `#254368` | `--text-primary` (`#F5F2ED`) |
| 3 (high) | `--chart-matrix-3` | `#3B6EA5` | `--chart-matrix-on-strong` (`#FFFFFF`) | `#5B9BF8` | `--chart-matrix-on-strong` (`#161412`) |
| 4 (highest) | `--chart-matrix-4` | `#1E40AF` | `--chart-matrix-on-strong` (`#FFFFFF`) | `#93C5FD` | `--chart-matrix-on-strong` (`#161412`) |

### 4.3 Color-Vision-Deficiency Verification Method

`tools/check-contrast.py` simulates severe (severity = 1.0) **deuteranopia**, **protanopia**, and **tritanopia** using the Machado, Oliveira, and Fernandes (2009) transformation matrices in linear sRGB, converts the simulated colors to CIELAB (D65), and computes **CIEDE2000 (Delta E 00)** for every adjacent pair `(--chart-1/--chart-2, ..., --chart-8/--chart-1)`.

- **Pass threshold:** `Delta E 00 >= 10.0` for all adjacent pairs under normal vision and all three dichromacies in both light and dark themes.
- **Measured minimums:**
  - Light: normal `32.13`, deuteranopia `11.47`, protanopia `15.53`, tritanopia `12.80`.
  - Dark: normal `26.77`, deuteranopia `12.82`, protanopia `16.66`, tritanopia `17.16`.
- **Mandatory non-color channels:** All charts still include direct data labels, SVG patterns on multi-series charts (stacked bar and donut), and a persistent **Show as table** toggle.

---

## 5. Typography and Tabular Numbers

### 5.1 System Font Stacks

No downloadable web fonts. Zero network font requests.

- **Sans (`--font-sans`):** `"Segoe UI Variable", "Segoe UI", -apple-system, BlinkMacSystemFont, "Helvetica Neue", Arial, sans-serif`
- **Monospace (`--font-mono`):** `"Cascadia Mono", "Consolas", ui-monospace, "SFMono-Regular", Menlo, Monaco, monospace`

### 5.2 Type Scale (Derived from `--text-scale`)

Base `1rem` follows the operating system and WebView root font size (16px at 100%). Every size multiplies by `var(--text-scale)`.

| Token | Formula | Size at 100% | Size at 90% | Size at 160% | Line Height | Weight | Usage |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `--font-size-xs` | `calc(0.75rem * var(--text-scale))` | 12px | 10.8px | 19.2px | `1.35` | 400 / 500 | Status bar items, badge text, chart tick labels, metadata |
| `--font-size-sm` | `calc(0.8125rem * var(--text-scale))` | 13px | 11.7px | 20.8px | `1.45` | 400 / 500 | Table headers, tree secondary text, chips, helper text |
| `--font-size-base` | `calc(0.875rem * var(--text-scale))` | 14px | 12.6px | 22.4px | `1.45` | 400 / 500 | Body text, table cells, tree labels, buttons, form controls |
| `--font-size-md` | `calc(1rem * var(--text-scale))` | 16px | 14.4px | 25.6px | `1.35` | 600 | Section headings (`h2`), panel titles, dialog titles |
| `--font-size-lg` | `calc(1.125rem * var(--text-scale))` | 18px | 16.2px | 28.8px | `1.25` | 600 | Document title (`h1`), review screen heading |
| `--font-size-xl` | `calc(1.375rem * var(--text-scale))` | 22px | 19.8px | 35.2px | `1.25` | 600 | First-run welcome heading |
| `--font-size-2xl` | `calc(1.75rem * var(--text-scale))` | 28px | 25.2px | 44.8px | `1.2` | 600 | Dashboard tile primary metric |
| `--font-size-mono` | `calc(0.8125rem * var(--text-scale))` | 13px | 11.7px | 20.8px | `1.5` | 400 | Source view, SHA-256 hashes, FPaths, UUIDs, YAML preview |

Long-form prose descriptions in document fields and detail panes cap line length at `--measure-prose: 68ch`.

### 5.3 Tabular Numbers

Apply `font-variant-numeric: tabular-nums;` wherever numbers are compared, scanned vertically, or updated live:

- All numeric data table columns (counts, ratings, percentages, file sizes, ISO dates)
- Dashboard tiles and chart value labels
- Library tree file counts, sizes, and dates
- Outline array counts and indices (`[0]`, `[1]`, ...)
- Source view line numbers
- Hash badge suffix, indexing progress percentage, and pagination counts ("Rows 1 to 50 of 325")

---

## 6. Spacing, Density, and the 90–160% Text-Size Setting

### 6.1 Spacing Scale

4px base grid at 100%, scaled proportionally by `--text-scale`:

| Token | Formula | At 100% | Usage |
| --- | --- | --- | --- |
| `--space-1` | `calc(0.25rem * var(--text-scale))` | 4px | Tight inline icon-to-label gap, badge internal padding |
| `--space-2` | `calc(0.5rem * var(--text-scale))` | 8px | Control padding, chip gap, compact element separation |
| `--space-3` | `calc(0.75rem * var(--text-scale))` | 12px | Card internal padding (compact), form field gap, table cell X padding |
| `--space-4` | `calc(1rem * var(--text-scale))` | 16px | Standard panel padding, dashboard grid gap, notice padding |
| `--space-5` | `calc(1.25rem * var(--text-scale))` | 20px | Dialog body padding, section header top offset |
| `--space-6` | `calc(1.5rem * var(--text-scale))` | 24px | Major section vertical separation |
| `--space-8` | `calc(2rem * var(--text-scale))` | 32px | Empty state and first-run vertical breathing room |

### 6.2 Medium-Density Row and Control Heights

Medium density keeps scanning fast without crowding pointer or keyboard targets. Every interactive target stays at or above `--target-min: 24px` even at 90% text size.

| Token | Formula | At 90% | At 100% | At 130% | At 160% | Usage |
| --- | --- | --- | --- | --- | --- | --- |
| `--row-height-tree` | `calc(2rem * var(--text-scale))` | 28.8px | 32px | 41.6px | 51.2px | Library tree and Outline tree rows |
| `--row-height-table` | `calc(2.25rem * var(--text-scale))` | 32.4px | 36px | 46.8px | 57.6px | Data table body rows (min-height; wraps if needed) |
| `--row-height-table-header` | `calc(2.25rem * var(--text-scale))` | 32.4px | 36px | 46.8px | 57.6px | Data table sticky header row |
| `--row-height-review` | `calc(2.5rem * var(--text-scale))` | 36.0px | 40px | 52.0px | 64.0px | Review files confirmation screen rows |
| `--control-height` | `calc(2rem * var(--text-scale))` | 28.8px | 32px | 41.6px | 51.2px | Standard buttons, text inputs, selects, view tabs |
| `--control-height-sm` | `calc(1.75rem * var(--text-scale))` | 25.2px | 28px | 36.4px | 44.8px | Inline chips, compact toolbar controls, load-more links |
| `--toolbar-height` | `calc(2.75rem * var(--text-scale))` | 39.6px | 44px | 57.2px | 70.4px | Main application toolbar (min-height; wraps in stacked mode) |
| `--statusbar-height` | `calc(1.75rem * var(--text-scale))` | 25.2px | 28px | 36.4px | 44.8px | Bottom status bar |

### 6.3 Single-Token Text-Size Scaling (`--text-scale`)

- **Range:** 90% to 160% in steps of 10% (`90`, `100`, `110`, `120`, `130`, `140`, `150`, `160`), default `100`.
- **Mechanism (CSP-safe, no inline styles):** Setting `document.documentElement.dataset.textScale = "130"` matches `:root[data-text-scale="130"] { --text-scale: 1.3; }` in `tokens.css`. Because every font size, row height, control height, icon size, spacing token, and layout breakpoint is computed with `calc(... * var(--text-scale))`, changing one attribute rescales the entire UI coherently.
- **Settings UX:** Controlled in Settings with step buttons (`-` / `+`), a discrete slider or segmented selector, a **live preview** showing a real sample row, badge, and metric, and a **Reset to 100%** button. Saved in app config.
- **Independence from browser zoom:** `Ctrl+Plus` / `Ctrl+Minus` / `Ctrl+0` zoom CSS pixels up to 200% and reflow at 400% independently of `--text-scale`. Both multiply cleanly with OS font scaling via `rem`.

---

## 7. Layout, Collapse Order, and Text-Size-Derived Breakpoints

- **Minimum window size:** `960 x 640`.
- **No sideways page scroll:** The outer application shell sets `overflow-x: clip; max-width: 100vw;`. Only wide data tables or long code lines in Source view scroll horizontally inside their own bounded scroll container.
- **Fixed collapse order:** As available width shrinks (or `--text-scale` / browser zoom grows), regions collapse in this exact order:
  1. **Side panel** (Details / Comments) collapses first into a toggleable right drawer (opened from the viewer header or `F6` / toolbar toggle).
  2. **Library panel** collapses second into a toggleable left drawer (opened from the toolbar `[=]` button).
  3. **Stack** mode activates third: dashboard grids become 1 column, master/detail tables stack the detail pane below the selected row, toolbar wraps cleanly into two rows, and multi-column forms become single-column.

### 7.1 Breakpoints Derived from `--text-scale`

Minimum comfortable pane widths scale with text size:
- Library panel: `--pane-library-min: calc(15rem * var(--text-scale))` (240px at 100%)
- Main viewer: `--pane-viewer-min: calc(32rem * var(--text-scale))` (512px at 100%)
- Side panel: `--pane-side-min: calc(17.5rem * var(--text-scale))` (280px at 100%)

Shell layout thresholds (evaluated by a `ResizeObserver` comparing shell width to computed token values, setting `data-layout="three-pane" | "two-pane" | "one-pane" | "stacked"` on the shell root):

| Threshold Token | Formula | At 90% | At 100% | At 130% | At 160% | Mode When Viewport Is Below Threshold |
| --- | --- | --- | --- | --- | --- | --- |
| `--bp-collapse-side` | `calc(64.5rem * var(--text-scale))` | 929px | 1032px | 1342px | 1651px | `two-pane`: Side panel collapses to drawer |
| `--bp-collapse-library` | `calc(47rem * var(--text-scale))` | 677px | 752px | 978px | 1203px | `one-pane`: Library also collapses to drawer |
| `--bp-stack` | `calc(38rem * var(--text-scale))` | 547px | 608px | 790px | 973px | `stacked`: Single-column flow, 1-col dashboard, stacked detail |

### 7.2 Resulting Layout Matrix

| Window Size | Text Scale | Active `data-layout` | Open Panes by Default |
| --- | --- | --- | --- |
| `1440 x 900` | 100% | `three-pane` | Library + Viewer + Side panel |
| `1440 x 900` | 130% | `three-pane` | Library + Viewer + Side panel |
| `1440 x 900` | 160% | `two-pane` | Library + Viewer (Side panel in drawer) |
| `960 x 640` | 100% | `two-pane` | Library + Viewer (Side panel in drawer) |
| `960 x 640` | 130% | `one-pane` | Viewer only (Library + Side panel in drawers) |
| `960 x 640` | 160% | `stacked` | Viewer stacked single-column (Library + Side panel in drawers) |
| `1440 x 900` at 400% zoom (`360px` CSS) | 100% | `stacked` | Single-column reflow, zero horizontal page overflow |

Dashboard grids also reflow automatically in pure CSS via `grid-template-columns: repeat(auto-fit, minmax(min(100%, var(--dashboard-card-min)), 1fr))` (and `--tile-min` for metric tiles).

---

## 8. Focus Ring, Motion, and Forced Colors

### 8.1 Focus Ring

- Visible on every interactive control via `:focus-visible`:
  - `outline: var(--focus-width) solid var(--focus-ring);` (`2px` solid `#9A3412` light / `#FBBF24` dark; contrast >= 6.20:1 light, >= 9.65:1 dark)
  - `outline-offset: var(--focus-offset);` (`2px`)
- Inside overflow-clipped scroll containers (tree rows, table cells, tabs), use `outline-offset: -2px;` so the ring is never cut off.
- Scrollable viewer regions set `scroll-padding-top: calc(var(--toolbar-height) + var(--space-4));` and `scroll-padding-bottom: calc(var(--statusbar-height) + var(--space-4));` so sticky headers and bars never obscure keyboard focus (WCAG 2.2 Focus Not Obscured).

### 8.2 Motion and Reduced Motion

- Motion is subtle and brief: `--duration-fast: 100ms` (hover, focus, chip dismiss), `--duration-normal: 150ms` (drawer open/close, popover appear, progress bar update), `--ease-standard: cubic-bezier(0.2, 0, 0, 1)`.
- Never use bounce, spring overshoot, page-load stagger, or layout-shifting press transforms.
- Under `@media (prefers-reduced-motion: reduce)`, `--duration-fast` and `--duration-normal` drop to `0ms`. Spinning indicators (update check, indexing spinner) freeze to a static icon and rely on polite `aria-live` status text.

### 8.3 Forced Colors (Windows High Contrast)

Under `@media (forced-colors: active)`:
- Surfaces map to `Canvas`, text to `CanvasText`, disabled text to `GrayText`, links to `LinkText`, primary/selected states and focus rings to `Highlight` / `HighlightText`, and button fills to `ButtonFace` / `ButtonText`.
- Cards, notices, badges, tiles, popovers, dialogs, and buttons retain explicit `1px solid` borders so regions never dissolve when background tints collapse to `Canvas`.
- Status badges retain their border style (solid vs dashed) and Phosphor icon shape.
- Chart SVGs preserve `<pattern>` fills and apply `1.5px` strokes in `CanvasText` / `Highlight` so bars, stacked segments, and donut slices remain distinguishable in monochrome high contrast.

---

## 9. Icon Set (Phosphor Icons)

- **Package:** `@phosphor-icons/react` (MIT license), bundled locally into the app; zero network fetches.
- **No emoji** anywhere in UI chrome, badges, trees, or notices.
- **Weight discipline:** `weight="regular"` (1.5px stroke) across toolbar, navigation, buttons, tree, and empty states. `weight="fill"` for small status glyphs (`--icon-xs` / `--icon-sm`) inside badges and notices so silhouettes stay unmistakable.
- **Sizes:** `--icon-xs` (14px at 100%), `--icon-sm` (16px), `--icon-md` (18px), `--icon-lg` (24px), all scaled by `--text-scale`.
- **Accessibility:** Icons next to visible text set `aria-hidden="true"`. Standalone icon buttons carry an explicit `aria-label` (matching their tooltip) and expose `aria-expanded` or `aria-pressed` when stateful.

### 9.1 Icon-to-Meaning Table

| Meaning | Phosphor Icon | Weight | Context |
| --- | --- | --- | --- |
| Status: Matches / Match / Success | `CheckCircle` | `fill` | Review screen, hash match, badges |
| Status: Looks like (differences / tie) | `CircleHalf` | `fill` | Review screen, fit differences |
| Status: Not recognized | `Question` | `fill` | Review screen, unrecognized file |
| Status: Warning / Changed / Partial | `Warning` | `fill` | Notices, changed comments, estimated order |
| Status: Danger / Error / Overdue / Blocked | `XCircle` | `fill` | Overdue tile, hash mismatch, cannot-read panel |
| Status: Info / Informational / Planned | `Info` | `fill` | Info notices, structure check info |
| Status: Neutral / Not stated / N/A | `MinusCircle` | `fill` | Neutral badges, unstated values |
| Toggle library panel | `SidebarSimple` | `regular` | Toolbar |
| Toggle side panel | `Sidebar` | `regular` | Toolbar / viewer header |
| Choose library / open folder | `FolderOpen` | `regular` | First run, toolbar switcher |
| Refresh library | `ArrowsClockwise` | `regular` | Library header, checking updates |
| Find / Filter | `MagnifyingGlass` | `regular` | Toolbar find, library filter |
| Settings | `Gear` | `regular` | Toolbar |
| Help / keyboard shortcuts | `BookOpen` | `regular` | Toolbar (avoids reusing `Question`) |
| System / CSP folder | `Buildings` | `regular` | Library tree level 1 |
| Document-type folder | `Folder` | `regular` | Library tree level 2 |
| Document file | `FileText` | `regular` | Library tree level 3 |
| Structured source file | `FileCode` | `regular` | Source/raw files |
| CSV file | `FileCsv` | `regular` | CSV files |
| Archive (`.zip`) | `FileArchive` | `regular` | An archive, which opens like a folder |
| Image attachment | `Image` | `regular` | Back-matter / library images |
| Current / pinned version | `PushPin` | `fill` | Library current file marker (with text "Current") |
| Skipped link / outside library | `LinkBreak` | `regular` | Library skipped symlink row |
| Cloud-only file | `Cloud` | `regular` | Library cloud-only row |
| Over size limit / blocked | `Prohibit` | `regular` | Library oversized row, updates disabled |
| Document view tab | `Article` | `regular` | Viewer tabs |
| Outline view tab | `TreeStructure` | `regular` | Viewer tabs |
| Source view tab | `Code` | `regular` | Viewer tabs |
| File identity / SHA-256 badge | `Hash` | `regular` | Viewer header badge (never a shield/seal) |
| Copy link / path / hash | `Copy` | `regular` | Copy buttons |
| Open in default app / Explorer | `ArrowSquareOut` | `regular` | Safe external launch |
| Export CSV / Excel | `DownloadSimple` | `regular` | Table / chart export |
| Filter menu | `Funnel` | `regular` | Table / dashboard filters |
| Sort ascending / descending | `SortAscending` / `SortDescending` | `regular` | Table column headers |
| Show as table | `Table` | `regular` | Chart toolbar toggle |
| Show as chart / Chart this column | `ChartBar` | `regular` | Table toolbar, chart toggle |
| Edit charts / View builder | `SlidersHorizontal` | `regular` | Dashboard and view builder actions |
| Comments | `ChatText` | `regular` | Side panel tab, comment indicator |
| Add item / comment | `Plus` | `regular` | Add comment, add widget |
| Edit | `PencilSimple` | `regular` | Edit comment |
| Delete | `Trash` | `regular` | Delete comment |
| Reset | `ArrowCounterClockwise` | `regular` | Reset text size, reset filters |
| Expand / collapse caret | `CaretRight` / `CaretDown` | `regular` | Tree nodes, collapsible sections |
| Close / dismiss | `X` | `regular` | Popovers, dialogs, chips, notices |
| More / context menu | `DotsThree` | `regular` | Row and chart overflow menus |
| Update: Not yet checked | `Circle` | `regular` | Toolbar update indicator |
| Update: Up to date | `CheckCircle` | `regular` | Toolbar update indicator |
| Update: Available | `ArrowCircleUp` | `fill` | Toolbar update indicator |
| Update: Could not check | `CloudWarning` | `regular` | Toolbar update indicator |
| Update: Downloading | `ArrowCircleDown` | `regular` | Toolbar update indicator |
| Update: Signature verified | `ShieldCheck` | `fill` | Update download only (cryptographic minisign) |
| Update: Signature failed | `ShieldWarning` | `fill` | Update download failed verification |

---

## 10. Component Specifications

Every component derives its dimensions from `--text-scale`, uses semantic color tokens only, and exposes explicit keyboard and ARIA semantics.

### 10.1 Toolbar (`role="banner"`)
- **Structure:** Left: library toggle (`[=]`), plain-text `Foliolight` wordmark with simple neutral mark, Library switcher select. Then add a library, Back and Forward. Right: update status button, Help (`BookOpen`), Settings (`Gear`).
- **Height:** `min-height: var(--toolbar-height)`, background `--bg-canvas`, bottom border `1px solid var(--border-subtle)`.
- **States:** Default; Compact (`one-pane` hides non-essential text labels, keeps tooltips/accessible names); Stacked (hides the wordmark, never overflows sideways). Find and the side-panel toggle sit in the viewer header, next to what they act on.

### 10.2 Library Tree (`role="navigation"`, `aria-label="Library"`, `role="tree"`)
- **Structure:** Header (`LIBRARY` + Refresh button), filter input (`Ctrl+Shift+F`), sort and show toggles, virtualized ARIA treeview (`aria-level`, `aria-setsize`, `aria-posinset`, `aria-expanded`, roving `tabindex`).
- **Row height:** `--row-height-tree`. Indentation: `--space-3` per level, so deep names keep their width.
- **Markers:** Every marker pairs icon + visible text badge/label (`Current`, `Attachment`, `Over size limit`, `Skipped: points outside library`, `Cloud-only`, `Estimated order`).
- **States:** Default, Hover (`--bg-surface-hover`), Keyboard focused (`inset` focus ring), Selected (`--accent-selection-bg` + 3px left `--accent-border`), Expanded/Collapsed, Disabled/Skipped (muted text + explicit reason), Empty library, Refreshing (polite live region).

### 10.3 Tabs (`role="tablist"`)
Three tab surfaces share one pattern: View tabs (`Document`, `Outline`, `Source`), Document Page tabs (`Overview`, `Open records`, ...), and Side panel tabs (`Details`, `Comments (N)`).
- **Keyboard:** Left/Right arrows move focus (roving `tabindex`), Home/End jump to ends, `Alt+1/2/3` switches main viewer tabs.
- **States:** Inactive (`--text-secondary`, transparent bottom bar), Hover (`--bg-surface-hover`, `--text-primary`), Active (`--text-primary` or `--accent-text`, `font-weight: 600`, `2px solid var(--accent-border)` bottom bar), Focus-visible (`outline-offset: -2px`), Disabled (`--text-disabled`).
- **Overflow:** When page tabs exceed width at 160% text size, wrap cleanly onto a second line instead of clipping or scrolling sideways.

### 10.4 Notice (`role="region"` with heading)
Non-blocking inline banner between view tabs and viewer content (or at top of library for "New system found"). Never steals focus. Announces once via polite `aria-live` when newly inserted.
- **Variants:** `info` (suggested view, new system found, informational structure check), `lookslike` (fits with differences — dashed ochre border + `CircleHalf`), `warning` (does not fit, file changed on disk, read-only comments — 3px olive-brass left bar + `Warning`), `danger` (cannot read — 3px red left bar + `XCircle`), `matches` (all confirmed).
- **Structure:** Icon + bold heading + plain-language explanation + action button row (primary or secondary buttons) + optional dismiss (`X`).
- **States:** Expanded, Dismissed (never shown again if user chose "Don't show this again for these fields"), Stacked (action buttons wrap cleanly).

### 10.5 Data Table (`role="grid"` or native `<table>` for static small tables)
- **Structure:** Optional filter/group toolbar, horizontal scroll container (`overflow-x: auto` inside the viewer, never the page), sticky header (`--bg-surface-subtle`, `--row-height-table-header`, sortable headers with `aria-sort`), rows (`--row-height-table`, `1px solid var(--border-subtle)`), footer (`Rows 1 to 50 of 325`, `Accessible full list` toggle for `< 5,000` rows, `Export...`, `Load more`).
- **Numbers:** All numeric, date, and ID columns use `tabular-nums`. Missing values display `Not stated` in `--text-muted` (never blank zero or invented value).
- **States:** Default, Hover (`--bg-surface-hover`), Selected row (`--accent-selection-bg` + 3px left `--accent-border`), Focused cell (inset 2px `--focus-ring`), Sorted (`SortAscending` / `SortDescending`), Filtered (active filter chips above table), Empty filter result (plain message + `Reset filters`), Loading page.

### 10.6 Detail Pane
Shows full record fields (e.g., requirement implementation/validation/assessment text, `supplementaryRiskInformation` as verbatim text, copyable URLs) when a table row is selected.
- **Placement:** Side-by-side split in `three-pane` / wide `two-pane`, or stacked cleanly below the table in `one-pane` / `stacked` mode. Resizable via keyboard-accessible splitter (`role="separator"`, arrow keys adjust width).
- **States:** Empty ("Select a row to see its details"), Populated (label/value grid, prose capped at `68ch`, array fields rendered as clean lists, empty arrays shown as `Not stated`), Long text collapsible with `Show more`.

### 10.7 Tile (Dashboard KPI Widget)
- **Structure:** Card (`--bg-surface`, `1px solid var(--border-default)`, `--radius-md`, `--space-4` padding). Top: concise label (e.g., `Total records`, `Open records`, `Overdue`). Body: `--font-size-2xl` tabular number + optional share (`32% of total`). Optional tone (`danger` for Overdue adds `XCircle` + `3px` left `--status-danger-border`, never color alone).
- **Interaction:** Whole tile is a `<button>` that drills down to the filtered table of the exact records counted.
- **States:** Default, Hover (`--bg-surface-hover`, border `--border-strong`), Active/Pressed, Focus-visible, Zero count (`0`, still clickable or clearly stated), Missing field ("No data for this tile in this file").

### 10.8 Bar Chart (Horizontal and Vertical)
- **Structure:** Card with title, optional subtitle (e.g., report period), toolbar (`Show as table`, `Export chart data`), SVG (`role="img"`, accessible name + summary) followed by focusable list of bars (`<button>` per bar announcing label, count, and share).
- **Visuals:** Direct category label and tabular count at the end of every bar. Single-series bars use `--chart-1`; categorical bars cycle `--chart-1` through `--chart-8`. Horizontal bars preferred for long category labels or > 6 categories.
- **States:** Default, Bar hover/focus (2px `--focus-ring` around bar + subtle row tint), Active filter highlight, Table view (`Show as table`), Empty/missing field ("No data for this chart in this file").

### 10.9 Stacked Bar Chart
- **Structure:** Same card chrome as Bar Chart, plus inline legend showing color swatch + **SVG fill pattern** + category label. Each segment carries its slot's color and pattern (`--chart-1`..`--chart-8`) separated by a `1px` `--bg-surface` gap, plus direct total at the end of the bar.
- **Interaction:** Keyboard focus steps through bar groups or individual segments; Enter drills down filtered by both group and stack category.
- **States:** Default, Segment hover/focus (inline readout, never hover-only), Table view (cross-tab of group by stack), Missing field.

### 10.10 Donut Chart
- **Structure:** Same card chrome. Hard limit of **6 slices**; remaining categories roll into `Other` (slot 7 `--chart-7`). Largest slice starts at 12 o'clock. Every slice pairs `--chart-1`..`--chart-7` with its SVG pattern and a `1.5px` `--bg-surface` separator. Center shows total count (`tabular-nums`). Direct legend beside/below lists category, count, and percentage.
- **Interaction:** Selecting any slice or legend item drills down to the filtered table.
- **States:** Default, Slice hover/focus, Table view, Empty/missing field.

### 10.11 Matrix (Cross-Tab Heatmap)
- **Structure:** Native semantic `<table>` inside a chart card with `Export chart data`. Row headers and column headers name the two categories; each cell shows the exact tabular count on `--chart-matrix-0`..`--chart-matrix-4` with contrast-checked text and a subtle intensity bar or aria-label (`"Internet reachable: Yes, Likely exploitable: Yes, 58 records"`).
- **Interaction:** Cells with count > 0 are `<button>` controls that drill down to the matching records.
- **States:** Default, Cell hover/focus, Zero cell (`0` on `--chart-matrix-0`), Missing field.

### 10.12 Timeline
- **Structure:** Card with title, bucket indicator (`By month`, `By week`, etc.), `Show as table`, and `Export chart data`. Renders discrete time buckets as vertical columns (or line + point markers with distinct stroke dash when comparing multiple series) using `--chart-1`, direct peak/value labels, and tabular date ticks on `--chart-axis`.
- **Interaction:** Selecting a time bucket drills down to records in that period.
- **States:** Default, Bucket hover/focus, Single-bucket / < 4 points (renders clean column bars rather than a flat line), Table view, Missing date field.

### 10.13 Popover (Non-Blocking)
Used for the **File identity and hash check** badge (`Ctrl+Shift+H`) and the **Update status** toolbar icon.
- **Structure:** Anchored to trigger button, `--bg-surface`, `1px solid var(--border-default)`, `--shadow-popover`, `--radius-md`, max-width `min(calc(26rem * var(--text-scale)), calc(100vw - 2rem))`. Close button (`X`) in top right; `Esc` closes and returns focus to trigger.
- **Hash check specifics:** Shows file name, path breadcrumb, size, modified date, full SHA-256 with `Copy full hash`, paste input that compares immediately on paste (no submit button needed), status result (icon + word: Match, Does not match, SHA-384/512 on request, MD5/SHA-1 refused, Not a hash), and local hash-list note explaining that a same-folder list proves only that bytes are unchanged since the list was made, never who made it.
- **States:** Open, Comparing, Result states (matches / danger / info / warning), Dismissed.

### 10.14 Dialog (`role="dialog"`, `aria-modal="true"`)
Used sparingly (only for confirmation of external file launch, destructive comment delete, export-inside-library warning, and Settings).
- **Structure:** Scrim (`--bg-scrim` at `--scrim-opacity`), centered panel (`--bg-surface`, `1px solid var(--border-default)`, `--shadow-dialog`, `--radius-lg`, max-width `min(calc(34rem * var(--text-scale)), calc(100vw - 2rem))`, max-height `calc(100vh - 2rem)` with internal scroll body).
- **Focus:** Focus moves into dialog heading or first safe control on open, traps Tab inside dialog, closes on `Esc`, and restores focus to trigger on close. Destructive actions never receive initial focus.

### 10.15 Form Fields
Text inputs, selects, checkboxes, radios, and segmented controls.
- **Geometry:** Height `--control-height` (inputs/selects), `--bg-surface-subtle` or `--bg-surface` fill, `1px solid var(--border-strong)` border, `--radius-sm`. Every control has a visible `<label>` (never placeholder-only).
- **Validation:** Inline error below the field (`XCircle` icon + `--status-danger-text` + plain fix suggestion, linked via `aria-describedby` and `aria-invalid="true"`). Multi-field form submission failures also render a **focusable error summary** (`role="alert"`, `tabindex="-1"`) at the top of the form linking each error to its field.
- **States:** Default, Hover, Focus-visible (`2px` `--focus-ring`), Invalid (`--status-danger-border` + icon + text), Disabled (`--text-disabled`, `disabled`), Policy-locked (read-only lock icon + "Managed by your organization").

### 10.16 Buttons
- **Primary (`confirm`, main CTA):** `--accent-fill` (`#F59E0B`), dark text `--accent-on-fill` (`#1C1917` light / `#161412` dark), `1px solid var(--accent-border)` (guarantees >= 3:1 edge contrast in light mode). Maximum ONE primary button per screen or dialog.
- **Secondary:** `--action-bg`, `--action-text`, `1px solid var(--action-border)`: a light tint with text in the color of links. White boxes with a grey edge are only for fields and lists to choose from, so a button never looks like one.
- **Ghost:** Transparent fill, `--text-primary`, hover `--bg-surface-hover`.
- **Danger:** `--status-danger-bg`, `--status-danger-text`, `1px solid var(--status-danger-border)` (plus icon on destructive confirm).
- **Icon-only:** Square `min-width: var(--control-height); min-height: var(--control-height);`, mandatory `aria-label` and matching tooltip.
- **States:** Default, Hover, Active/Pressed (color change only, zero layout shift), Focus-visible, Disabled (`opacity` never drops text below legible disabled state; `disabled` attribute set, non-interactive), Busy/Loading (retains button width, static icon under reduced motion).

### 10.17 Chips (Active Filters)
- **Structure:** Compact pill (`height: var(--control-height-sm)`, `--radius-pill`, `--accent-selection-bg` with `1px solid var(--accent-border)` for active filter chips, or `--bg-surface-subtle` with `1px solid var(--border-strong)` for static tags). Single line (`white-space: nowrap`) with flexible label truncation (`min-width: 0; overflow: hidden; text-overflow: ellipsis`) and a focusable disclosure/tooltip for long values, plus an `X` remove button (`aria-label="Remove filter Exposure class: IRV+LEV"`).
- **States:** Default, Hover, Focus-visible, Removing (focus moves cleanly to next chip or `Reset filters` button).

### 10.18 "Review Files" Confirm Screen (BUILD.md Section 4)
Shown automatically when a new system folder (or first library) is added, or when the user opens the quiet "New system found. Review its files" notice on refresh. Never blocks reading any file.
- **Header:** `h1` "Review files for [System name]" (or "Review files in new library"), concise summary counts with status badges (`4 Matches`, `2 Looks like`, `1 Not recognized`, `1 Skipped (cloud-only)`), and one primary **Confirm all matches (4)** button (`--accent-fill`, dark text) that accepts all green **Matches** rows in one click and saves folder view choices to app config (never writing into the library).
- **Background progress state:** Determinate progress bar (`aria-valuenow`, polite live announcements at 25% steps), current file count, and a secondary **Cancel** button. Completed rows appear as they finish; cloud-only files are skipped without triggering downloads and listed with `Cloud` icon + "Cloud-only (skipped)".
- **Row layout (`min-height: var(--row-height-review)`):**
  - **Green (`Matches`):** `CheckCircle` + "Matches" badge, folder/file group name, matched view name (e.g., "Vulnerability Detail Report"), subtle "Included in Confirm" note (user can still override via `Change view...`).
  - **Ochre dashed (`Looks like`):** `CircleHalf` + "Looks like" badge, folder/file group, candidate view name(s), expandable or inline **list of exact differences** (e.g., missing field, wrong type, or tie between two views), and explicit per-row controls: `[Use this view]` (or radio choice for a tie), `[Build a view]`, `[Skip]`. Never auto-accepted by the Confirm button.
  - **Grey dashed (`Not recognized`):** `Question` + "Not recognized" badge, folder/file group, and per-row controls: `[Open in Outline]`, `[Build a view]`, `[Skip]`.
- **Footer:** Note "Choices are saved in Foliolight settings. Nothing is written to your library folders." plus `[Open library now]` secondary link so the reviewer can read files immediately at any time.

### 10.19 Empty, Loading, Error, and Read-Only States
Every state uses plain language, a calm `regular` Phosphor icon (`--icon-lg`), a short explanation, and **one clear next step**:

- **Empty (no library yet):** First-run card with `FolderOpen`, "Choose a folder of security packages to start reading.", and primary `[Choose library folder...]`.
- **Empty (no file selected / empty folder / no filter results):** Centered within the region, explains why nothing is shown, and offers one action (`Open the newest file`, `Refresh library`, or `Reset filters`).
- **Loading (large file indexing / scanning new system):** Determinate progress bar (`role="progressbar"`), percentage in `tabular-nums`, polite live region at 25% steps, `[Cancel]` button, and honest status ("You can browse top-level sections while indexing continues.").
- **Error (cannot read file):** Non-modal `danger` region with `XCircle`, plain-language reason (e.g., damaged JSON at ~92%, exceeds 512 MB limit, blocked XML DTD, cloud download failed), `[Show readable text]` or `[Copy technical details]`, and expandable technical line/column detail. Outline/Source remain reachable whenever readable bytes exist.
- **Read-only (comments unavailable / `.json.gz`):** `info` or `warning` notice explaining why writes are disabled (e.g., access denied on folder, or compressed `.json.gz` opened read-only), showing existing comments read-only, with one practical next step ("Copy the package to a folder you can write to" or "Ask your administrator for write access").

---

## 11. Text Wireframes (`960 x 640` and `1440 x 900`)

All wireframes use fictional sample providers only.

### 11.1 First Run

**At 960 x 640 (`one-pane` / centered card, 100% text):**
```
+----------------------------------------------------------------------+
| Foliolight                                             [Book] [Gear] |
+----------------------------------------------------------------------+
|                                                                      |
|                   +------------------------------------+             |
|                   |  [FolderOpen]                      |             |
|                   |  Open a package library            |             |
|                   |                                    |             |
|                   |  Point Foliolight at a folder      |             |
|                   |  containing system packages.       |             |
|                   |  Foliolight only reads your files  |             |
|                   |  and never modifies package data.  |             |
|                   |                                    |             |
|                   |  [ Choose library folder... ]      |             |
|                   |                                    |             |
|                   |  Open a single file instead        |             |
|                   +------------------------------------+             |
|                                                                      |
+----------------------------------------------------------------------+
| Ready | Offline                                                      |
+----------------------------------------------------------------------+
```

**At 1440 x 900 (centered card with generous warm canvas margins, 100% text):**
```
+------------------------------------------------------------------------------------------------------+
| Foliolight                                                                   (o) [Book] [Gear]       |
+------------------------------------------------------------------------------------------------------+
|                                                                                                      |
|                                                                                                      |
|                        +----------------------------------------------------+                        |
|                        |  [FolderOpen]                                      |                        |
|                        |  Open a package library                            |                        |
|                        |                                                    |                        |
|                        |  Choose a folder containing one or more system     |                        |
|                        |  folders. Foliolight checks each system's files    |                        |
|                        |  against known views so you can confirm them once. |                        |
|                        |  Nothing is written into your library folders.     |                        |
|                        |                                                    |                        |
|                        |  [ Choose library folder... ]   [ Open a file... ] |                        |
|                        |                                                    |                        |
|                        |  Recent libraries: (none yet)                      |                        |
|                        +----------------------------------------------------+                        |
|                                                                                                      |
|                                                                                                      |
+------------------------------------------------------------------------------------------------------+
| Ready | Offline | Update checks: off                                                                 |
+------------------------------------------------------------------------------------------------------+
```

### 11.2 Review Files Screen (BUILD.md Section 4)

**At 960 x 640 (`two-pane` / full-width review view, 100% text):**
```
+----------------------------------------------------------------------+
| [=] Foliolight | Library: [Agency packages v]         [Book] [Gear]  |
+----------------------------------------------------------------------+
| Review files: Cobalt Example Systems                                 |
| [v Matches: 3]  [(/) Looks like: 1]  [? Not recognized: 1]           |
|                                         [ Confirm 3 matches ] [Skip] |
|----------------------------------------------------------------------|
| Folder / File            Status            Suggested view / Action   |
|----------------------------------------------------------------------|
| VulnReports/             [v Matches]       Vulnerability Detail Rep. |
|  vdr-2026-10.json                          Included in Confirm       |
| Accepted/                [v Matches]       Accepted Vulnerabilities  |
|  acc-2026-10.json                          Included in Confirm       |
| DecisionRecords/         [v Matches]       Security Decision Record  |
|  sdr-2026-10.json                          Included in Confirm       |
|----------------------------------------------------------------------|
| History/                 [(/) Looks like]  Vulnerability Activity H. |
|  hist-2026-10.json       Diff: missing field "generatedAt"           |
|                          [Use this view]  [Build a view]  [Skip]     |
|----------------------------------------------------------------------|
| Notes/                   [? Not recog.]    No known view matched     |
|  qa-checklist.json       [Open in Outline] [Build a view] [Skip]     |
|----------------------------------------------------------------------|
| CloudSync/               [Cloud] Skipped   Cloud-only file           |
|----------------------------------------------------------------------|
| Choices save to Foliolight settings only. Nothing written to library.|
+----------------------------------------------------------------------+
| Scan complete: 6 files checked (1 cloud-only skipped)                |
+----------------------------------------------------------------------+
```

**At 1440 x 900 (Library open on left + Review files in main area, 100% text):**
```
+------------------------------------------------------------------------------------------------------+
| [=] Foliolight | Library: [Agency packages v] | [Find in file...           ] | (o) [Book] [Gear]     |
+------------------------+-----------------------------------------------------------------------------+
| LIBRARY            [R] | Review files: Cobalt Example Systems                                        |
| [Filter systems...   ] | 3 Matches  |  1 Looks like  |  1 Not recognized  |  1 Cloud-only skipped    |
|                        |                                  [ Confirm 3 matches ]   [ Open library ]   |
| v Aster Example Cloud  |-----------------------------------------------------------------------------|
|   > SSP            (2) | Folder / File          Status             Suggested view & details          |
|   > POAM           (6) |-----------------------------------------------------------------------------|
| v Cobalt Example Sys.  | VulnReports/           [v Matches]        Vulnerability Detail Report       |
|   (New: review files)  |   vdr-2026-10.json                        Included in Confirm   [Change...] |
|   > VulnReports    (1) | Accepted/              [v Matches]        Accepted Vulnerabilities          |
|   > Accepted       (1) |   acc-2026-10.json                        Included in Confirm   [Change...] |
|   > DecisionRecords(1) | DecisionRecords/       [v Matches]        Security Decision Record          |
|   > History        (1) |   sdr-2026-10.json                        Included in Confirm   [Change...] |
|   > Notes          (1) |-----------------------------------------------------------------------------|
|                        | History/               [(/) Looks like]   Vulnerability Activity History    |
|                        |   hist-2026-10.json    Differences: missing required field "generatedAt"    |
|                        |                        [Use this view]   [Build a view]   [Skip]            |
|                        |-----------------------------------------------------------------------------|
|                        | Notes/                 [? Not recognized] No known view matched             |
|                        |   qa-checklist.json    [Open in Outline] [Build a view]   [Skip]            |
|                        |-----------------------------------------------------------------------------|
|                        | CloudSync/             [Cloud] Skipped    Cloud-only (not downloaded)       |
|                        |-----------------------------------------------------------------------------|
|                        | Saved in app settings only. Nothing is written inside library folders.      |
+------------------------+-----------------------------------------------------------------------------+
| Reviewing Cobalt Example Systems | 6 files scanned | 0 written to library                            |
+------------------------------------------------------------------------------------------------------+
```

### 11.3 Document View with Dashboard

**At 960 x 640 (`two-pane`: Library + Viewer; Side panel collapsed to `[Details/Comments]` toggle, 100% text):**
```
+----------------------------------------------------------------------+
| [=] Foliolight | [Agency packages v] | [Find... ] | [Side] [?] [*]   |
+--------------------+-------------------------------------------------+
| LIBRARY        [R] | Cobalt > VulnReports > vdr-2026-10.json         |
| [Filter...       ] | Report period: 2026-10    [# vdr-2026 ..41ab]   |
|                    | [Document] [Outline] [Source]  View: [VDR   v]  |
| v Cobalt Example   | Pages: [Overview] [Open records] [All records]  |
|   v VulnReports    |-------------------------------------------------|
|     * vdr-2026-10  | Filters: [Exposure: IRV+LEV x]   [Show tables]  |
|   > Accepted       | +---------------+ +---------------+ +---------+ |
|   > DecisionRec.   | | Total records | | Open records  | | Overdue | |
| > Aster Example    | |    60         | |   48 (80%)    | | [x]  7  | |
| > Brightwater Ex.  | +---------------+ +---------------+ +---------+ |
|                    | Records by rating (0-5)       [Show as table]   |
|                    | 5  ##########  14   4  ########  11             |
|                    | 3  ######       9   2  ####       6             |
|                    | Not stated ##   2                               |
|                    |                                                 |
|                    | Open records by reachability & exploitability   |
|                    | (stacked bar with SVG patterns + legend)        |
+--------------------+-------------------------------------------------+
| JSON | View: Vulnerability Detail Report | Structure check: 0 issues |
+----------------------------------------------------------------------+
```

**At 1440 x 900 (`three-pane`: Library + Viewer + Side panel open, 100% text):**
```
+------------------------------------------------------------------------------------------------------+
| [=] Foliolight | Library: [Agency packages v] | [Find in file...           ] | (o) [Book] [Gear]     |
+--------------------+----------------------------------------------------------+----------------------+
| LIBRARY        [R] | Cobalt Example Systems > VulnReports > vdr-2026-10.json  | DETAILS | COMMENTS 2 |
| [Filter...       ] | Report period: 2026-10-01 to 2026-10-31 [# vdr ..41ab]   |----------------------+
|                    | [Document] [Outline] [Source]   View: [VDR Dashboard v]  | Selected record      |
| v Cobalt Example   | Pages: [Overview] [Open records] [All records]           | ID        VDR-0014   |
|   v VulnReports    |----------------------------------------------------------| Rating    4          |
|     * vdr-2026-10  | Filters: (none)          [Edit charts] [Show all tables] | Reachable Yes        |
|       vdr-2026-09  | +-----------------+ +-----------------+ +--------------+ | Exploitable Yes      |
|   > Accepted   (1) | | Total records   | | Open records    | | [x] Overdue  | | Overdue   Yes        |
|   > DecisionR. (1) | |    60           | |    48  (80%)    | |     7        | |           (as stated)|
| v Aster Example    | +-----------------+ +-----------------+ +--------------+ | Detected  2026-08-12 |
|   > SSP        (2) | Records by disposition       Records by rating (0-5)     | Source    Scanner A  |
|   > POAM       (6) | Open      ########## 48      5  ######## 14   (solid)    |                      |
| > Brightwater Ex.  | Accepted  ###         6      4  ######   11   (hatch)    | Supplementary risk   |
|                    | Mitigated ##          3      3  #####     9   (dots)     | info (verbatim text):|
|                    |           [Show as table]    Not stated # 2   [Table]    | "Example text written |
|                    |                                                          |  by the provider"    |
|                    | Reachability x Exploitability (matrix)  [Export data]    |                      |
|                    |                Exploitable: Yes   No   Not stated        | Package overview URL |
|                    | Reachable Yes         [18]        [6]       [1]          | https://example.org/ |
|                    | Reachable No          [12]       [11]       [3]          | [Copy link]          |
+--------------------+----------------------------------------------------------+----------------------+
| JSON | View: Vulnerability Detail Report | Structure check (informational): 0 issues | 2 comments    |
+------------------------------------------------------------------------------------------------------+
```

### 11.4 Outline View

**At 960 x 640 (`two-pane`: Library + Outline, 100% text):**
```
+----------------------------------------------------------------------+
| [=] Foliolight | [Agency packages v] | [Find... ] | [Side] [?] [*]   |
+--------------------+-------------------------------------------------+
| LIBRARY        [R] | Aster Example Cloud > SSP > ssp-2026-10.json    |
| [Filter...       ] | Current | 12.4 MB          [# ssp-2026 ..41ab]  |
|                    | [Document] [Outline*] [Source]                  |
| v Aster Example    |-------------------------------------------------|
|   v SSP        (2) | [Expand all] [Collapse all] Find: [status] 14   |
|     * ssp-2026-10  | v system-security-plan   {object, 6 keys}       |
|       ssp-2026-07  |   > uuid                 "8a3f..."              |
|   > SAR        (3) |   v metadata             {object, 7 keys}       |
|   > POAM       (6) |       title              "Aster Example SSP"    |
| > Brightwater Ex.  |       last-modified      "2026-10-14T10:00:00Z" |
|                    |   v control-implementation {object}             |
|                    |     v implemented-requirements [array, 325]     |
|                    |       > [0]  control-id: ac-1                   |
|                    |       > [1]  control-id: ac-2  (2 comments)     |
|                    |-------------------------------------------------|
|                    | Path: /system-security-plan/.../1      [Copy]   |
+--------------------+-------------------------------------------------+
| JSON | OSCAL SSP 1.1.2 | Indexed | 2 comments                        |
+----------------------------------------------------------------------+
```

**At 1440 x 900 (`three-pane`: Library + Outline + Side panel Details, 100% text):**
```
+------------------------------------------------------------------------------------------------------+
| [=] Foliolight | Library: [Agency packages v] | [Find in file...           ] | (o) [Book] [Gear]     |
+--------------------+----------------------------------------------------------+----------------------+
| LIBRARY        [R] | Aster Example Cloud > SSP > ssp-2026-10.json             | DETAILS | COMMENTS 2 |
| [Filter...       ] | Current | 12.4 MB                   [# ssp-2026 ..41ab]  |----------------------+
|                    | [Document] [Outline*] [Source]                           | Selected node        |
| v Aster Example    |----------------------------------------------------------| Path:                |
|   v SSP        (2) | [Expand all] [Collapse all]  Find: [status   ] 14 [<][>] | /system-security-plan|
|     * ssp-2026-10  | v system-security-plan          {object, 6 keys}         | /control-implement.../
|       ssp-2026-07  |   > uuid                        "8a3f..."                | implemented-req.../1 |
|   > SAP        (1) |   v metadata                    {object, 7 keys}         | [Copy path]          |
|   > SAR        (3) |       title                     "Aster Example SSP"      |                      |
|   > POAM       (6) |       last-modified             "2026-10-14T10:00:00Z"   | Type     object      |
| > Brightwater Ex.  |   > system-characteristics      {object, 9 keys}         | Keys     4           |
| > Cobalt Example   |   v control-implementation      {object, 2 keys}         | Line     4,128       |
|                    |     v implemented-requirements  [array, 325 items]       |                      |
|                    |       > [0]  control-id: ac-1                            | Comments on item: 2  |
|                    |       * [1]  control-id: ac-2           (2 comments)     | [View in Comments]   |
|                    |       > [2]  control-id: ac-2(1)                         |                      |
|                    |----------------------------------------------------------|                      |
|                    | Path: /system-security-plan/control-implementation/.../1   |                      |
+--------------------+----------------------------------------------------------+----------------------+
| JSON | OSCAL SSP 1.1.2 | View: builtin:oscal/ssp | Indexed | 2 comments (1 changed)                  |
+------------------------------------------------------------------------------------------------------+
```

### 11.5 Settings: Text Size Control

**At 960 x 640 (dialog centered with internal scroll, 100% text):**
```
+----------------------------------------------------------------------+
|  Settings                                                       [X]  |
|----------------------------------------------------------------------|
|  [Appearance*]  [Views & packs]  [Files & links]  [Updates]          |
|----------------------------------------------------------------------|
|  Theme                                                               |
|  (o) Follow system   ( ) Light   ( ) Dark                            |
|                                                                      |
|  Text size                                                           |
|  Scales text, table rows, and spacing together (90% to 160%).        |
|  Separate from Ctrl+Plus zoom.                                       |
|                                                                      |
|  [ - ]  |====o==========|  [ + ]   130%     [ Reset to 100% ]        |
|         90  100 110 120 130 140 150 160                              |
|                                                                      |
|  Live preview                                                        |
|  +----------------------------------------------------------------+  |
|  | [v Matches]  vdr-2026-10.json   60 records   2026-10-14        |  |
|  | Open records: 48 (80%)          [ Sample button ]              |  |
|  +----------------------------------------------------------------+  |
|----------------------------------------------------------------------|
|                                                            [ Done ]  |
+----------------------------------------------------------------------+
```

**At 1440 x 900 (two-column settings layout inside modal dialog, 100% text):**
```
+------------------------------------------------------------------------------------------------------+
|                        +----------------------------------------------------+                        |
|                        | Settings                                       [X] |                        |
|                        |----------------------------------------------------|                        |
|                        | Appearance*     | Theme                            |                        |
|                        | Views & packs   | (o) Follow system ( ) Light ( ) Dark                      |
|                        | Files & links   |                                  |                        |
|                        | Updates         | Text size                        |                        |
|                        |                 | Scales text, row heights, and    |                        |
|                        |                 | spacing from 90% to 160%.        |                        |
|                        |                 | Separate from Ctrl+Plus zoom.    |                        |
|                        |                 |                                  |                        |
|                        |                 | [-] |===o=========| [+]  130%    |                        |
|                        |                 |     90 100 ... 130 ... 160       |                        |
|                        |                 | [ Reset to 100% ]                |                        |
|                        |                 |                                  |                        |
|                        |                 | Live preview                     |                        |
|                        |                 | +------------------------------+ |                        |
|                        |                 | | [v Matches] vdr-2026-10.json | |                        |
|                        |                 | | 60 records | Open: 48 (80%)  | |                        |
|                        |                 | | [ Primary ]  [ Secondary ]   | |                        |
|                        |                 | +------------------------------+ |                        |
|                        |----------------------------------------------------|                        |
|                        |                                          [ Done ]  |                        |
|                        +----------------------------------------------------+                        |
+------------------------------------------------------------------------------------------------------+
```

---

## 12. Wording Rules (UI Copy Discipline)

1. **Views and fields, never "schema".** In all UI labels, notices, tooltips, buttons, and empty states, say **view** (how a file is displayed) and **fields** (named data items inside a file). Never say "schema".
2. **Structure, never compliance judgements.** "Matches" means a file has the expected top-level structure for a known view. Never say **compliant**, **valid for submission**, or **accepted** as an app judgement. (The word "Accepted" appears only when displaying a category name defined by the document itself, such as "Accepted Vulnerabilities".)
3. **Hashes compare bytes, never authenticity.** For file SHA-256 checks, say "Match. This file's SHA-256 matches the hash you pasted." or "Does not match." Never say **authentic**, **genuine**, or **verified** for file hashes. (The word "verified" is reserved exclusively for cryptographic minisign signature verification of signed app updates and signed view packs.)
4. **Records, not inflated finding counts.** Label vulnerability counts as **records** when one entry in the file may represent multiple findings.
5. **Missing values stay honest.** Display **Not stated** and count absent values explicitly. Never infer, default, or estimate a missing rating or status.
6. **Stated dates and overdue flags.** Show the report period or generated date prominently. Display overdue status as stated in the file; never recalculate it.
7. **Free text stays verbatim.** Render free-text fields such as `supplementaryRiskInformation` as plain text without extracting provider-specific conventions.
8. **URLs are data.** Show URLs (such as package overview links) with a copy action; never fetch them.
