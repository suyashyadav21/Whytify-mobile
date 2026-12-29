# Whytify Mobile — Visual Design & User Experience Specification

**Document Type:** Standalone Visual Design & UX Specification  
**Target Platforms:** Android (Primary) & iOS (Future Parity)  
**Reference Baseline:** Whytify Desktop Visual & UX Audit (2026-12-15)  
**Status:** R3 closed after final visual approval and targeted device verification.

> **Scope & Roadmap Notice:** This specification defines visual, structural, and user-experience targets for Whytify Mobile so it is unmistakably part of the Whytify product family while feeling native on touch devices. It does **not** alter the existing P0–P4 development roadmap and does **not** authorise premature implementation of deferred features. Every requirement is tagged as **Preserved** (carried directly from desktop), **Adapted** (translated for touch/mobile), or **Mobile-Only / Excluded** (new mobile pattern or desktop pattern intentionally omitted).

**R3 implementation note:** The Android shell, player surfaces, queue controls, and existing screen adaptations are implemented and accepted. Device evidence and measured timing are recorded in `docs/PROJECT_STATUS.md`. R3 uses the requested floating mini-player geometry: `8 dp` outer margins and `12 dp` corner radius. Tablet queue starts collapsed. TalkBack and an unavailable Home recommendations state were not device-verified.

### R3 shared mobile implementation measurements
- Phone viewport on SM-A176B: `384 × 832 dp` at `450 dpi` (`DPR 2.8125`); shared mobile gutter `16 dp`, section spacing `22 dp`, page headings `24–28 dp`, section headings `18–22 dp`, album cards `128–144 dp`, mini-player minimum height `64 dp`, and interactive minimum `48 dp`.
- The tablet rail appears at the responsive width breakpoint. Landscape was forced on the physical phone and tablet width was simulated with Android viewport overrides; these are viewport checks, not separate tablet hardware tests.
- Mobile hides persistent scrollbars while retaining scroll, suppresses hover tooltips for coarse pointers, and caps glass blur. `prefers-reduced-motion` and low-power modes use reduced animation and solid surfaces. The desktop Settings layout is not affected by mobile-only selectors.
- Final 90 Hz interaction sample: 417 frames, 23 janky (5.52%), UI p50/p90/p95/p99 `17/21/27/34 ms`; see `target/r3-evidence/final-review/performance-gfxinfo.txt` and `docs/PROJECT_STATUS.md` for baseline comparison and method.

### R7.4C compact hero, startup theme & branding addendum (2026-12-29)
- **Now Playing (`C01`):** `.ow-np-artist-btn` is excluded from both `.ow-mobile-shell button:not(...)` and `.ow-mobile-now-playing button:not(...)` so inline artist height stays compact (`93 px` / `31 dp` live vs `147 px` / `49 dp` prior) with tight `16 dp / 3 dp / 15 dp` vertical rhythm.
- **Compact Artist (`C04`) & Album/Single (`C05`):** Mobile heroes scale down with viewport height (`clamp(112px, min(33vw, 17vh), 144px)` Artist round; `clamp(124px, min(36vw, 19vh), 156px)` Album square), `Play`/`Shuffle`/`Save` (`detail.save_short` / `detail.saved_short`, full `aria-label`) stay on one horizontal row, and `TrackList` `header_title` places `Popular songs` / `Tracks` beside `Select` on one row so 2–3 complete track rows appear above the floating `MiniPlayer` (tablet `>=840px` restores `176×176` 2-col).
- **Startup appearance & launcher/splash icon (`C03`):** `initial_theme_head_snippet()`, `whytify_appearance_prefs` + `MainActivity.onCreate()`/`onWebViewReady()`, DayNight + `v31`/`night-v31` `AppTheme` (`#e9e6df` Kağıt / `#0f0f0e` Gece), Whytify PNG `mipmap/ic_launcher`, adaptive icon vectors, and `whytify_splash_icon` replace Dioxus's default white theme and green robot icon. See [R7_4C_CORRECTIVE_RELEASE.md](audit/R7_4C_CORRECTIVE_RELEASE.md).
- Now Playing metadata grouping excludes inline `.ow-np-artist-btn` from the `48 dp` square button minimum so song title and clickable artist stay tightly grouped (`gap-4`, `mb-4`, `mt-3`, `mt-2`).
- Album/single and artist detail routes use single-column centered `.ow-mobile-shell .ow-detail-hero` headers (`clamp(160px, 60vw, 224px)` artwork, `clamp(24px, 6.6vw, 30px)` title up to 3 lines, compact horizontal wrapping action row; `>=840px` restores 2-col). Mobile Artist orders **`Top songs → Albums → About`** via CSS flex order while desktop DOM order stays untouched.
- Mobile Album/Artist suppress the duplicate global-header Back arrow (`Route::shows_mobile_header_back`) so `Whytify` stays left-aligned and only the single in-page `BackButton` renders. Home quick-access slot 1 uses scoped `"home.quick.liked": "Liked Songs"` (`library.tab.liked` unchanged). See [R7_PHASE_7_8_MOBILE_UI_REFINEMENT.md](audit/R7_PHASE_7_8_MOBILE_UI_REFINEMENT.md).

---

## 1. Product Visual Identity and Design Philosophy

### 1.1 Core Identity
Whytify is a local-first, privacy-respecting, ad-free personal audio player covering music, internet radio, podcasts, and local audio files. Its visual personality is **calm, tactile, and atmospheric**:
- **Warm Neutral Canvas:** Rather than sterile `#000000` black or `#FFFFFF` white, Whytify pairs a warm charcoal dark canvas (**"Gece"**, `#0F0F0E`) and a warm paper light canvas (**"Kağıt"**, `#E9E6DF`) with crisp off-white (`#F1EEE8`) or deep ink (`#191816`) typography.
- **Signature Indigo Accent:** Default **Indigo (`#6366F1`)** paired with a **Violet (`#8B5CF6`)** secondary gradient seed, dynamically overridden by active cover artwork when **Cover Accent** mode is enabled.
- **Translucent Glass Layering:** Floating navigation bars, mini-player, bottom sheets, and dialogs use translucent tinted surfaces over a softly blurred, cover-derived ambient backdrop, with an explicit **Low-Power / Reduced Transparency** opaque fallback.
- **Equalizer Mark Identity:** Geometric equalizer bars in Indigo and white form the Whytify emblem and app icon.

### 1.2 Design Principles for Mobile
1. **Family Recognition Without Desktop Clutter:** Preserve exact semantic palettes, typography, Indigo/Cover accent behaviour, forced-dark Now Playing stage, and clean `1:1` artwork framing while replacing desktop chrome (window controls, `248 px` sidebar, hover tooltips, right-click menus) with native touch ergonomics.
2. **Thumb-First Ergonomics:** Primary navigation, mini-player, transport controls, and overflow sheets sit in the lower half of the screen with `>= 48 dp` touch targets and edge-to-edge system bar insets.
3. **Explicit Affordances Over Hover States:** Desktop hover-only play discs, hover-delayed tooltips (`450 ms`), and pointer-only drag-and-drop must become visible touch actions, clear labels, drag handles, or action-sheet options.
4. **Strict Visual Honesty:** Live radio clearly shows `LIVE` with seeking disabled; missing local files show an amber `Missing` pill; unavailable radio stations show an `Unavailable` badge; opt-in network features (Lyrics, Radio, Podcasts, Scrobbling, Listen Together, Share) stay clearly gated until enabled.

---

## 2. Complete Semantic Colour Tokens (Dark & Light Themes)

Whytify supports **Dark ("Gece", default)**, **Light ("Kağıt")**, and **System** (follows OS appearance). All colours below preserve the exact audited desktop values.

### 2.1 Surface, Text, Border & Interaction Tokens

| Semantic Token | Purpose | Dark Theme ("Gece") | Light Theme ("Kağıt") | Provenance |
|---|---|---|---|---|
| `Canvas Background` | Root screen and page background | `#0F0F0E` | `#E9E6DF` | Preserved |
| `Panel Surface` | Floating shell panels (bottom nav, mini-player, top bar) | `rgba(24, 23, 28, 0.46)` *(alpha user-tunable)* | `rgba(255, 255, 255, 0.46)` *(alpha user-tunable; default `0.46` runtime, `0.50` base)* | Preserved |
| `Surface Recessed` | Segmented control track, recessed containers | `rgba(255, 255, 255, 0.05)` | `rgba(25, 24, 22, 0.04)` | Preserved |
| `Surface Elevated` | Inputs, secondary buttons, active nav pill, artwork placeholder | `rgba(255, 255, 255, 0.08)` | `rgba(25, 24, 22, 0.065)` | Preserved |
| `Glass Overlay` | Bottom sheets, dialogs, menus, toasts | `rgba(30, 29, 34, 0.95)` | `rgba(255, 255, 255, 0.96)` | Preserved |
| `Glass Solid Fallback` | Opaque fallback when Low-Power / Reduce Transparency is active | `#1F1E22` | `#FDFCFA` | Preserved |
| `Card Resting` | Media card and tile resting background | `rgba(255, 255, 255, 0.035)` | `rgba(25, 24, 22, 0.03)` | Preserved |
| `Segmented Track` | Segmented control outer track | `rgba(255, 255, 255, 0.04)` | `rgba(25, 24, 22, 0.05)` | Preserved |
| `Text Primary` | Headings, track titles, primary labels | `#F1EEE8` | `#191816` | Preserved |
| `Text Secondary` | Artist names, subtitles, descriptions, settings labels | `#B4AFA6` | `#55514A` | Preserved |
| `Text Tertiary / Faint` | Timestamps, durations, subtle metadata | `#858078` | `#7D786F` | Preserved |
| `Text Placeholder` | Input placeholder text | `#9A958C` | `#6E6A62` | Preserved |
| `Deep Ink` | Deep dark ink contrast token | `#0C0B0A` | `#0C0B0A` | Preserved |
| `Border Hairline` | Standard `1 dp` divider and card/panel border | `rgba(255, 255, 255, 0.10)` | `rgba(25, 24, 22, 0.10)` | Preserved |
| `Border Strong` | Emphasized input, secondary hero button, keycap border | `rgba(255, 255, 255, 0.34)` | `rgba(25, 24, 22, 0.42)` | Preserved |
| `State Hover / Focus Tint` | Focus/hover highlight surface | `rgba(255, 255, 255, 0.06)` | `rgba(25, 24, 22, 0.05)` | Preserved |
| `State Pressed / Track` | Touch ripple/press surface & slider/progress inactive track | `rgba(255, 255, 255, 0.10)` | `rgba(25, 24, 22, 0.09)` | Preserved |
| `Modal Scrim` | Backdrop dimming behind modal dialogs & bottom sheets | `rgba(0, 0, 0, 0.66)` | `rgba(25, 24, 22, 0.40)` | Preserved |
| `Panel Inner Highlight` | Top `1 dp` inner sheen on glass panels | `rgba(255, 255, 255, 0.07)` | `rgba(255, 255, 255, 0.70)` | Preserved |
| `Glass Sheen` | Subtle specular glass overlay | `rgba(255, 255, 255, 0.045)` | `rgba(255, 255, 255, 0.35)` | Preserved |

### 2.2 Semantic Status & Accent-Derived Tokens

| Semantic Token | Purpose | Dark Theme ("Gece") | Light Theme ("Kağıt") | Provenance |
|---|---|---|---|---|
| `Danger Accent` | Destructive icon and error indicator | `#F2705E` | `#B0301E` | Preserved |
| `Danger Text` | Error messages and destructive action labels | `#F58A7A` | `#A52B1A` | Preserved |
| `Danger Solid Fill` | Solid destructive confirmation button background | `#F2705E` | `#B0301E` | Preserved |
| `On Danger` | Foreground text/icon on solid danger button | `#1F0702` | `#FFFFFF` | Preserved |
| `Success` | Completed downloads, valid connection, positive toast | `#5FCB8A` | `#176A3B` | Preserved |
| `Warning` | Missing local file pill, experimental tag notice, caution banner | `#E8B23A` | `#8F5A00` | Preserved |
| `Info` | Informational banners and toasts | `#8EBCFB` | `#1F55D6` | Preserved |
| `Accent Tint` | Active track row & selected pill background | `15%` Accent mixed with transparent | `13%` Accent mixed with transparent | Preserved |
| `Accent Text` | Accessible foreground accent text & active icons | Theme-specific `Dark Accent Text` | Theme-specific `Light Accent Text` | Preserved |
| `Disabled Opacity` | Disabled controls and buttons | `0.50` opacity | `0.50` opacity | Preserved |

> **Mobile Contrast Correction (Adapted):** Desktop uses a few hardcoded amber utility classes and a hardcoded `#0C0A12` checkmark on accent swatches. On mobile, all warning pills must use `Warning` + `13–15%` Warning tint, and accent-swatch checkmarks must use `On Accent` (`#08130F` for Teal, `#FFFFFF` for all other presets, or luminance-computed ink for custom/cover colours) so contrast always meets `>= 4.5:1`.

---

## 3. Accent Presets, Custom Accents & Artwork-Derived Colour Behaviour

### 3.1 Seven Built-In Accent Presets

| Preset Name | Primary Accent | On-Accent Foreground | Dark Mode Accent Text | Light Mode Accent Text | Status |
|---|---|---|---|---|---|
| **Indigo** *(default)* | `#6366F1` | `#FFFFFF` | `#818CF8` | `#4338CA` | Preserved |
| **Teal** | `#35D0B0` | `#08130F` | `#4FDCB9` | `#0A6E5F` | Preserved |
| **Blue** | `#5AA2FF` | `#FFFFFF` | `#7DB3FF` | `#1D4ED8` | Preserved |
| **Violet** | `#A78BFA` | `#FFFFFF` | `#B7A0FB` | `#5B3FD0` | Preserved |
| **Rose** | `#FB7185` | `#FFFFFF` | `#FD8C9C` | `#BE123C` | Preserved |
| **Orange** | `#FB923C` | `#FFFFFF` | `#FB923C` | `#A64A06` | Preserved |
| **Green** | `#4ADE80` | `#FFFFFF` | `#4ADE80` | `#146B33` | Preserved |

*(Note: Secondary palette seed defaults to `#8B5CF6` Violet for gradients and dynamic fallback.)*

### 3.2 Accent Modes
1. **Cover *(Default)*:** Extracts the dominant chromatic colour from the currently playing track's artwork, derives theme-safe `Dark Accent Text` and `Light Accent Text` variants plus a luminance-scaled scrim alpha (`0.60` dark / `0.62` light initial), and smoothly interpolates root accent tokens over `700 ms` (`ease-in-out`). When no track is playing or artwork fails to load, falls back to **Indigo (`#6366F1`)**.
2. **Preset:** Locks the app to one of the 7 presets above regardless of playing artwork.
3. **Custom:** Lets the user choose any hex colour via a native colour-wheel/swatch sheet or hex input (`#RRGGBB`), automatically computing readable `On Accent`, `Dark Accent Text`, and `Light Accent Text` values meeting WCAG AA (`>= 4.5:1` for text).

---

## 4. Typography System (Adapted for Mobile)

### 4.1 Font Families
- **UI Sans Family:** `Inter` (Variable, weights `100–900`) — used for body copy, track rows, artist links, buttons, tabs, settings, and captions.
- **Display Family:** `Plus Jakarta Sans` (Variable, weights `200–800`) — used for screen headers, hero titles, section headings, dialog/sheet titles, and wordmark.
- **Fallback Stack:**
  - Android: `Roboto`, system sans-serif.
  - Future iOS: `SF Pro Text` / `SF Pro Display`, system sans-serif.
- **Numeric Formatting:** Tabular figures (`tabular-nums`) are **mandatory** on all track durations, seek timestamps, play counts, sleep countdowns, storage sizes, and bitrate/gain values so numbers never jitter during playback.

### 4.2 Mobile Type Scale (`sp`)

Desktop `px` values are mapped to `sp` so all text scales with OS Accessibility Font Size settings.

| Role | Desktop Baseline | Mobile Size (`sp`) | Line Height (`sp`) | Weight | Letter Spacing | Family | Usage |
|---|---|---|---|---|---|---|---|
| **Hero Title** | `40–64 px` (`1.04`) | `28–34 sp` (tablet `40–48 sp`) | `32–38 sp` | `700` | `-0.03 em` | Display | Album, Artist, Playlist, Smart Playlist hero headers |
| **Screen Heading (`H1`)** | `40 px / 46 px` | `28 sp` | `34 sp` | `700–800` | `-0.02 em` | Display | Top-level page titles (`Home`, `Search`, `Library`, `More`, `Radio`, `Podcasts`, `Stats`) |
| **Section / Sheet Heading (`H2`)** | `24 px / 32 px` | `20 sp` | `26 sp` | `700–800` | `-0.02 em` | Display | Home shelf headings, Bottom Sheet / Dialog titles, Settings section titles |
| **Subheading (`H3`)** | `20 px / 28 px` | `18 sp` | `24 sp` | `700` | `-0.02 em` | Display | Empty-state titles, sub-section headers |
| **Card / Prominent Title** | `16–18 px` | `15–16 sp` | `20–22 sp` | `600–700` | `0` | Display / Sans | Now Playing title, Playlist/Media card titles, large buttons |
| **Body & Track Title** | `14 px / 20 px` | `14 sp` | `20 sp` | `400` (body) / `600` (title) | `0` | Sans | Track row titles, artist names, settings labels, body paragraphs, standard buttons |
| **Caption & Metadata** | `12 px / 16 px` | `12 sp` | `16 sp` | `400` (meta) / `600` (label) | `0` | Sans | Secondary metadata, timestamps, helper text, error hints, tab labels |
| **Micro Badge** | `10–11 px` | `10–11 sp` | `12–14 sp` | `500–600` | `0` | Sans | Source pills (`Local`, `YouTube`, `SoundCloud`, `Audius`, `Jamendo`, `Archive`), `LIVE`, `Missing`, `Unavailable` |

### 4.3 Overflow & Wrapping Rules
- Track row titles, artist links, album links, and Now Playing single-line labels use single-line ellipsis truncation (`maxLines = 1`).
- Card titles and card subtitles allow up to 2 lines (`maxLines = 2`) with ellipsis truncation.
- Settings labels, banner descriptions, and error messages wrap freely across multiple lines and must never clip at `200%` OS font scaling.

---

## 5. Spacing, Radii, Borders, Shadows, Gradients & Glass Effects

### 5.1 Spacing Scale (`4 dp` Base Grid)
- **Base Unit:** `4 dp`
- **Standard Steps:** `4`, `8`, `12`, `16`, `20`, `24`, `32`, `40`, `48`, `64 dp`
- **Screen Horizontal Gutter:**
  - Compact phones (`< 600 dp`): `16 dp`
  - Large phones / foldables (`600–839 dp`): `24 dp`
  - Tablets (`>= 840 dp`): `32–48 dp` (matching desktop `clamp(20, 2.6vw, 48)`).
- **Grid & Row Gaps:** `8 dp` standard list/control gap; `12–16 dp` card grid gap; `24 dp` vertical section spacing.

### 5.2 Corner Radii

| Token | Desktop | Mobile (`dp`) | Usage |
|---|---|---|---|
| `Radius XS` | `4 px` | `4 dp` | Micro badges, source pills, progress strips |
| `Radius SM` | `6 px` | `6 dp` | Small keycaps/chips |
| `Radius MD` | `8 px` | `8 dp` | Square track artwork (`40–48 dp`), text inputs, menu rows |
| `Radius LG` | `12 px` | `12 dp` | Media cards, banners, toasts, grouped settings cards |
| `Radius XL` | `14–16 px` | `14–16 dp` | Dialogs, playlist cards, Now Playing large artwork (`16 dp`) |
| `Radius Sheet` | — | `20–24 dp` (top corners) | Modal bottom sheets |
| `Radius Full` | `9999 px` | `50%` / `9999 dp` | Pill buttons, search bar, circular artist avatars, switches, play discs |

### 5.3 Borders, Shadows, Gradients & Glass
- **Borders:** `1 dp` `Border Hairline` on cards, glass panels, and dividers; `1 dp` `Border Strong` on text inputs and secondary hero buttons; `1 dp` `Panel Inner Highlight` on the top edge of floating glass panels.
- **Shadows / Elevation:**
  - Floating panels (mini-player, bottom bar): `0 dp` X, `8 dp` Y, `28–32 dp` blur (`rgba(0,0,0,0.32)` dark / `rgba(25,24,22,0.10)` light).
  - Sheets / dialogs / toasts: `0 dp` X, `12 dp` Y, `32 dp` blur (`rgba(0,0,0,0.50)` dark / `rgba(25,24,22,0.16)` light + `1 dp` subtle border).
- **Gradients:** Primary accent fills (`GradientPlayButton`, primary CTA buttons) use a subtle diagonal or vertical accent gradient anchored at `Primary Accent` with `#8B5CF6` secondary harmony when using default Indigo.
- **Glass Blur:**
  - Floating glass surfaces (`Glass Overlay`, `Panel Surface`): `24 dp` backdrop blur where supported by the OS (Android 12+ RenderEffect / iOS `UIBlurEffect`).
  - Pre-Android 12 or **Low-Power Mode**: Backdrop blur is disabled and surfaces use `Glass Solid Fallback` (`#1F1E22` dark / `#FDFCFA` light) or high-opacity `Glass Overlay` (`0.95–0.96` alpha).

---

## 6. Ambient Artwork Background, Blur, Brightness, Dimming & Low-Power Fallbacks

1. **Layer Structure:** Behind scrollable content sits a full-bleed ambient artwork layer displaying the active track's cover image scaled to fill (`cover` crop).
2. **Default Visual Treatment:**
   - **Blur Radius:** `56 dp` (user-tunable in Appearance Settings).
   - **Dark Theme Adjustments:** Saturation `1.15×`, Brightness `0.80×`, combined with a radial/vertical dark scrim (`rgba(15, 15, 14, ~0.60)` scaled by artwork luminance) so `#F1EEE8` text always maintains high readability.
   - **Light Theme Adjustments:** Saturation `1.00×`, Brightness `1.00×`, combined with a warm paper scrim (`rgba(233, 230, 223, ~0.62)` scaled by artwork luminance).
   - **User Tuning:** Users can toggle Ambient Backdrop On/Off and adjust Blur, Brightness, and Dimming in **Settings → Appearance**.
3. **Transitions:** Changing tracks crossfades the old and new artwork layers over `700 ms` (`ease-in-out`). If artwork fails to load or no track is active, the backdrop smoothly settles to a flat solid `Canvas Background` (`#0F0F0E` / `#E9E6DF`).
4. **Low-Power / Reduced-Motion Fallback:** When **Low-Power Mode** or OS Battery Saver / Reduce Motion is active, blur rendering and `700 ms` crossfades are bypassed in favour of a flat tinted `Canvas Background`.

---

## 7. Mobile Navigation Architecture (`Home`, `Search`, `Library`, `More`)

Desktop's `248 px` left sidebar and `48 px` top search/window bar are replaced by a **4-destination Bottom Navigation Bar** on phones (and a **Navigation Rail** on tablets `>= 840 dp`) plus a clean **Top App Bar** per screen.

### 7.1 Primary Destinations

| Tab | Icon (Lucide) | Contents & Sub-Destinations | Provenance |
|---|---|---|---|
| **Home** | `house` | Welcome card (first run), Quick Action cards, Recommended, Mixes, Discover mood chips & shelves, Genre taste rows, Recent plays, Liked strip, Import card | Preserved (content) / Adapted (layout) |
| **Search** | `search` | Persistent top search field, Idle view (Recent searches + Suggestion tiles), Tabbed results (`Songs`, `Artists`, `Albums`, `Playlists`, `SoundCloud`), URL auto-play | Adapted (dedicated tab instead of titlebar input) |
| **Library** | `library` | Top horizontal tab strip: `Playlists` (with folders & smart playlists), `Liked`, `Downloads`, `History`, `Local Music` + toolbar actions (`+ New`, `Import`, `Duplicates`) | Adapted |
| **More** | `ellipsis` / `menu` | Hub listing **Radio**, **Podcasts**, **Listening Stats**, **Listen Together**, **Import**, and **Settings** (with active status badges, e.g., Radio `LIVE`, Podcast unplayed count, active downloads) | Mobile-Only hub |

### 7.2 Navigation Chrome Geometry
- **Bottom Navigation Bar (Phones):** Height `64 dp` + bottom system gesture/navigation-bar safe-area inset (`WindowInsets`). Translucent `Panel Surface` with `1 dp` top `Border Hairline`. Active tab uses `Accent Text` icon + label (`12 sp` `600`), plus a subtle `32 × 3 dp` top or pill indicator in `Accent Tint`.
- **Top App Bar:** Height `56 dp` + top status-bar safe-area inset. Left: `Back` button (`48 × 48 dp`) on detail/sub-screens, or Whytify Emblem + screen `H1` (`28 sp`) on root tabs. Right: contextual actions (e.g., Search filter, `+` create, Settings gear shortcut).
- **Back Stack & State Preservation:** Each of the 4 root tabs maintains its own independent navigation stack. Switching tabs preserves scroll position and active search query; system predictive back pops the top-most modal sheet/dialog first, then the current tab's detail route, before exiting.

### 7.3 Textual Wireframe — App Shell (Portrait Phone)

```text
+------------------------------------------+
| [Status Bar Safe Area]                   |
| [Emblem] Whytify / Screen Title  [+ / *] |  <- 56 dp Top App Bar
+------------------------------------------+
|                                          |
|   Scrollable Screen Content              |
|   (over Ambient Blurred Backdrop)        |
|                                          |
|                                          |
+------------------------------------------+
| [44dp Art] Track Title - Artist [♥] [▶]  |  <- 64 dp Mini-Player (when loaded)
| ==3dp progress bar====================== |
+------------------------------------------+
|  [Home]   [Search]   [Library]   [More]  |  <- 64 dp Bottom Nav + Bottom Inset
+------------------------------------------+
```

---

## 8. Persistent Mini-Player Design and Interactions

Adapted from desktop's `88 px` Player Bar and `380 × 150 px` Mini Player, the Mobile Mini-Player sits directly above the Bottom Navigation Bar whenever a track, podcast, or radio station is loaded (hidden when queue is completely empty).

### 8.1 Layout & Anatomy
- **Height:** `64 dp` + `2–3 dp` flush bottom progress bar (`ProgressBar`, non-interactive).
- **Surface:** Floating or docked card (`12 dp` radius if floating with `8 dp` horizontal margin, or full-width docked glass bar) using `Glass Overlay` / `Panel Surface` + `1 dp` `Border Hairline` + `Panel Inner Highlight`.
- **Regions (Left to Right):**
  1. **Artwork (`44 × 44 dp`, `8 dp` radius):** Displays cover art or centered `"music"` fallback icon.
  2. **Metadata Stack (`flex-1`, `min-width: 0`):**
     - Line 1: Track/Episode/Station title (`14 sp`, weight `600`, `Text Primary`, 1-line ellipsis).
     - Line 2: Artist / Podcast name / Radio ICY metadata or `"Connecting..."` / `"Finding similar..."` (`12 sp`, `Text Secondary`, 1-line ellipsis). When live Radio is active, prefixed with a compact `LIVE` accent pill.
  3. **Quick Action 1 (`48 × 48 dp`):** Like heart (Music) or Favorite heart (Radio; never adds radio to Liked songs) or `15 s` Skip-Forward (Podcasts, optional).
  4. **Quick Action 2 (`48 × 48 dp`):** Play / Pause button (morphing icon, `Accent Text` or `Text Primary`, with subtle spinner state while `Connecting` / `Loading`).

### 8.2 Touch Gestures
- **Tap anywhere on artwork or metadata:** Expands **Full-Screen Now Playing** (`280 ms` vertical slide-up).
- **Horizontal swipe left/right on metadata:** Skips to **Next** / **Previous** track (disabled for single live Radio stream; respects `3.0 s` restart threshold on Previous).
- **Vertical swipe up on mini-player:** Opens **Full-Screen Now Playing**.

---

## 9. Full-Screen Now Playing Experience

Preserves desktop's **forced Dark Theme (`"Gece"`)** regardless of system/app theme so bright album artwork never washes out controls, layered over a deep `56 dp` blurred cover backdrop with dark scrim.

### 9.1 Portrait Phone Wireframe

```text
+------------------------------------------+
| [v Collapse]   Playing From   [FX] [...] |  <- Top Bar (48dp targets)
+------------------------------------------+
|                                          |
|        +------------------------+        |
|        |                        |        |
|        |   1:1 Album Artwork    |        |
|        |   (max 340dp, 16dp r)  |        |
|        |                        |        |
|        +------------------------+        |
|                                          |
|  Track Title Here               [♥ Like] |  <- 20sp Display + 48dp Heart
|  Artist Name (tappable)                  |  <- 14sp Secondary
|  [Source Pill]  [A-B]  [Speed 1.2x]      |  <- Contextual status chips
|                                          |
|  =====(o)==============================  |  <- Seek Slider (48dp hit height)
|  1:24                              3:48  |  <- 12sp tabular-nums (or LIVE)
|                                          |
|  [Shuffle]  [|<]   (  ▶  )   [>|] [Rep]  |  <- 64dp Play Disc + 48dp transport
|                                          |
|  [Lyrics]   [Queue]   [Sleep]  [Device]  |  <- Bottom Utility Bar
+------------------------------------------+
```

### 9.2 Key Elements & Interactions
- **Top Bar:** Collapse chevron (`48 × 48 dp`, or swipe down anywhere on header/artwork to dismiss), centered context label (`"Playing from Playlist"` / `"Radio"` / `"Podcast"`), **Audio Effects (`FX`)** button, and **Overflow (`⋯`)** menu (Add to playlist, Go to Album/Artist, Share, Download, Edit tags for local files).
- **Interactive Stage Toggle:** Tapping a **Visualizer** or **Lyrics** pill swaps or overlays the artwork stage with either:
  - **Synced Lyrics View:** Centered large karaoke lines (`450 ms` opacity, active line glow, tap any line to seek, `Translate` and `±500 ms` offset controls).
  - **48-Bar Audio Visualizer:** Live frequency bars rendered cleanly beneath/over the stage when enabled.
- **Transport Row:**
  - `Shuffle` (`48 × 48 dp`, accent dot indicator when active).
  - `Previous` (`48 × 48 dp`; restarts track if `> 3.0 s` elapsed; for Podcasts, optional `-15 s` / `-30 s` or Previous).
  - `Play / Pause` (`64 × 64 dp` `GradientPlayButton` disc, `Primary Accent` fill, `On Accent` morphing icon).
  - `Next` (`48 × 48 dp`).
  - `Repeat` (`48 × 48 dp`, cycles `Off` → `All` → `One` with `1` badge and accent dot).
- **Seek Bar:** `48 dp` vertical touch target, `4 dp` track expanding to `6 dp` while scrubbing, `16 dp` thumb, `tabular-nums` elapsed/remaining/total timestamps. Disabled on live Radio (replaced by `LIVE` badge + elapsed listening timer). Shows `A` and `B` loop markers when A–B Loop is active.
- **Landscape / Tablet Split Layout:** Two-column layout: Left 45% holds Artwork + Title/Artist + Up Next preview card; Right 55% holds Transport + Seek + inline Queue/Lyrics tabs.

---

## 10. Detailed Mobile Layouts for All 33 Audited Screens & Overlays

| # | Audited Screen / Overlay | Mobile Adaptation & Layout Specification | Status |
|---|---|---|---|
| 1 | **Shell, TopBar & Sidebar** | Replaced by `64 dp` 4-tab Bottom Navigation (`Home`, `Search`, `Library`, `More`), `56 dp` Top App Bar, and `64 dp` Mini-Player. Window titlebar controls excluded. | Adapted |
| 2 | **Home** | Single-column vertical scroll with `16 dp` gutters. `WelcomeCard` stacks vertically; `ActionCards` stack `1` column on phones (`3` cols on tablets); horizontal snap carousels (`ScrollRow`, no arrow buttons) for Recommended, Mixes, Discover (with horizontally scrollable mood chips), Genre Rows, Recent, Liked, and Import Card. | Adapted |
| 3 | **Search & Results** | Dedicated **Search** tab. Top pinned pill search bar (`48 dp` height) with Clear (`X`) button. Idle state shows `RecentSearches` removable chips and `2`-column `SuggestionTile` grid (`3` cols on tablet). Active query (`250 ms` debounce) shows scrollable horizontal `Tabs` (`Songs`, `Artists`, `Albums`, `Playlists`, `SoundCloud`) + `TrackList` or `2`-column `CardGrid`. | Adapted |
| 4 | **Album / Catalog Playlist** | Full-screen detail push route. Top bar with Back. Compact centered/left `160 × 160 dp` artwork, `28 sp` title, tappable artist link, metadata line, full-width `Play` + `Shuffle` + `Save` action row, followed by `TrackList`. | Adapted |
| 5 | **Artist** | Full-screen detail push route. Circular `144 × 144 dp` artist avatar, `28 sp` name, `Play` / `Shuffle` / `Artist Radio` pills, expandable `Bio` (`aria-expanded` toggle), `Top Songs` (`TrackList`), and `Albums` horizontal carousel. | Adapted |
| 6 | **Library — Playlists Tab** | Toolbar pills (`+ New Playlist`, `New Folder`, `Smart Playlist`, `Find Duplicates`). Collapsible folder sections with folder `⋯` menu (`Rename`, `Delete` — never deletes contained playlists). `2`-column `PlaylistCard` grid (`3–4` cols on tablet) + `NewPlaylistCard`. Folder moves via `⋯ → Move to folder` sheet instead of desktop drag-drop. | Adapted |
| 7 | **Library — Liked Tab** | Sticky action header (`Play`, `Shuffle`, track count, `Download All` icon, `Sort` chip) above virtualized `TrackList`. | Adapted |
| 8 | **Library — Downloads Tab** | Active download progress card (`QueuePanel`) at top, followed by `Play` / `Shuffle` / `Export` / total storage summary, and downloaded `TrackList` with delete action in row `⋯` sheet. | Adapted |
| 9 | **Library — History Tab** | Header with total count + `Clear History` button (opens confirmation dialog). Day-grouped sticky headers (`Today`, `Yesterday`, formatted date) over `TrackList` with played-at timestamp. | Adapted |
| 10 | **Library — Local Music Tab** | Header with `Play`, `Shuffle`, `Add Folder`, `Add File`, `Refresh Tags` actions, followed by `TrackList` (hiding album column on narrow phones to keep layout clean). Missing files show an amber `Missing` pill and skip to next on play. | Adapted |
| 11 | **Playlist Detail** | `160 × 160 dp` `2×2` Mosaic cover (tappable to change cover), inline-editable title (via tap or `⋯ → Rename`), `Play`, `Shuffle`, `Download`, `Share`, `⋯` menu (FX preset, Move to folder, Export M3U8/CSV with privacy/compatibility notice, Delete), and `TrackList` with visible touch drag handles in Edit mode. | Adapted |
| 12 | **Smart Playlist & Rule Builder** | Detail screen shows `2×2` Mosaic, scope notice (`Saved tracks only`), `Play`/`Shuffle` (disabled when 0 matches), `Edit Rules`, `Delete` (with confirmation), and `TrackList`. Rule Builder opens as a full-screen modal sheet where every rule card stacks vertically (`Field`, `Operator`, `Value` — **all with explicit accessible labels**), plus `AND`/`OR` toggle, `Sort`, and `Limit` (`>= 1`). | Adapted |
| 13 | **Duplicates Finder** | Pushed from Library. Undo `Banner` at top after a merge. Each duplicate group renders as a card with radio rows; mixed-source groups (e.g., local + online) require explicit selection (none preselected). Sticky bottom `Merge Summary` + `Merge` CTA. | Adapted |
| 14 | **Radio** | Pushed from **More**. Opt-in banner if disabled (`Favorites` still visible). Top `SegmentedControl` (`Top`, `Search`, `Favorites`). Search expands a collapsible 4-field filter card (`Name`, `Tag`, `Country`, `Language` — debounced). Station rows show `44 dp` artwork, name, bitrate/country, `Connecting` / `LIVE` / `Unavailable` pill, Favorite heart (accent-filled when saved), and `⋯` menu. | Adapted |
| 15 | **Podcasts** | Pushed from **More**. Opt-in banner if disabled. Top tabs (`Subscriptions`, `Search`) + `Refresh` and `OPML` menu. Subscriptions show `2`-col feed cards (or list) with unplayed badge; tapping a feed opens its detail view with per-feed speed selector pill (`0.5×–3.0×`), `Unsubscribe`, and episode rows (unplayed dot, played muted title, resume timestamp, download & mark-played actions). | Adapted |
| 16 | **Listening Stats** | Pushed from **More**. `2 × 2` grid of metric tiles (`Plays`, `Tracks`, `Artists`, `Skips`, `tabular-nums`), followed by `Top Tracks` (`TrackList`) and `Top Artists` tappable list. | Adapted |
| 17 | **Persistent Player Bar** | Replaced on phones by the `64 dp` **Mini-Player** (Section 8). Tablets (`>= 840 dp`) may optionally show an expanded `80 dp` bottom player bar with inline seek & volume. | Adapted |
| 18 | **Mini Player (Desktop Floating)** | Replaced by Mobile **Mini-Player** (Section 8) + OS **Notification / Lock-screen Media Controls**. | Adapted / Excluded |
| 19 | **Fullscreen Player & Visualizer** | Becomes **Full-Screen Now Playing** modal sheet (Section 9) with forced Dark Theme, swipe-down dismiss, cover/lyrics/visualizer toggle, and `Next` preview in landscape/tablet. | Adapted |
| 20 | **Queue Drawer / Docked Panel** | Modal Bottom Sheet (`85%` height, expandable to full height) on phones; `344 dp` docked right panel on landscape tablets (`>= 840 dp`). Header with `Queue` / `Lyrics` tabs, `Clear`, `Save as Playlist`; active row + `Up Next` list with `48 dp` drag handles. | Adapted |
| 21 | **Lyrics Panel & Tools** | Accessible inside Now Playing stage toggle or `Lyrics` tab of the Queue/Lyrics sheet. Privacy opt-in card when disabled; 5-bar skeleton while loading; synced karaoke lines (tap to seek, RTL-aware) + floating pill bar for `Translate` and `±500 ms` sync offset. | Adapted |
| 22 | **Sound Effects Popover** | Modal Bottom Sheet (`85%` height). Sticky header with `Reset` (disabled when neutral) and `Presets` horizontal chips. Scrollable body: 6 sliders (`Speed`, `Pitch` [disabled when linked], `Reverb`, `Bass`, `Drive`, `Crossfade`), 2 switches (`Link Pitch & Speed`, `Even out loudness` with note that it pauses when ReplayGain is active), and collapsible **Equalizer** (`10-band GEQ` / `8-band PEQ` with band type selector `Low/Peak/High`, logarithmic `20 Hz–20 kHz` freq slider, `Save Curve`). | Adapted |
| 23 | **Sleep Timer Popover** | Compact Modal Bottom Sheet (`45%` height). `Setup` view with quick-pick chips (`15m`, `30m`, `45m`, `60m`), numeric stepper (`1–720 min`), `End of song` option (shows toast error if live Radio is playing), and `Start`; `Running` view shows live `tabular-nums` countdown + `Stop`. | Adapted |
| 24 | **Import Dialog** | Full-screen modal flow: `Source` (`2 × 2` tiles: Spotify, Apple Music, YouTube, Local Files) → `Link / Paste / Account` → `Busy` spinner → `Preview` (editable playlist name) → `Matching` `ProgressBar` (confirm on close) → `Result` summary + expandable `Missing` / `Failed` lists. | Adapted |
| 25 | **Listen Together Dialog** | Modal Bottom Sheet: `Start` (`Host Room` or `Join by Code` input), `Hosting` (copyable invite link + `End`), `Guest` (waiting spinner / live accent dot + `Leave`). | Adapted |
| 26 | **Share Dialog** | Modal Bottom Sheet: Loading spinner → readonly share link + `Copy Link` + system OS Share Sheet trigger, or error `Banner` + `Retry`. Excludes Smart Playlists and Radio items. | Adapted |
| 27 | **Command Palette & Shortcuts Popover** | **Desktop-only (`Ctrl+K` / `?`)** — excluded on touch phones; Search tab replaces quick launching. On tablets with attached hardware keyboards, a simplified Shortcut Reference sheet may be shown from Settings. | Excluded (Phones) |
| 28 | **Onboarding & Store Health Banners** | Inline `Glass` / `Warning` banners at top of Home/Library. Desktop external-downloader binary setup banner is **excluded on mobile** (mobile uses platform-appropriate media resolution without desktop CLI prompts). Store Health recovery banner is preserved. | Adapted |
| 29 | **Context Menus, Tag Editor & Toasts** | Context menus → Modal Bottom Sheets; Tag Editor → Full-screen modal form (Title, Artist, Album, Year, Track #, Cover picker `<= 10 MB` JPEG/PNG, M4A `Experimental` warning, `Stop & Save` if playing); Toasts → Floating pill above Mini-Player/Nav (`3` max stack, merges identical `×N`). | Adapted |
| 30 | **Settings — General** | Drill-down page from Settings root: Language selector (with 15 flags), Theme (`Dark`/`Light`/`System`), Accent (`Cover`/`Preset`/`Custom`), Enabled Providers, Integrations (`Discord`, `Jamendo`, `Spotify`, `ListenBrainz`, `Last.fm`), Provider Health card. | Adapted |
| 31 | **Settings — Customize (Appearance)** | Drill-down page: Color, Backdrop (toggle, blur, brightness, dim), Glass (opacity, border, corner radius, Low-Power), Density/Card size, Home section toggles (`7`), Chrome toggles, Reset. *User CSS editor is excluded on mobile.* | Adapted |
| 32 | **Settings — Playback & Lyrics** | Drill-down page: Double-tap/row-tap behaviour, Stream quality, Output routing / Bluetooth disconnect pause (`Pause when headphones are unplugged`), DSP & ReplayGain (`-14 LUFS` target, `Off`/`Track`/`Album`), A–B Loop Clear, Lyrics opt-in toggle. | Adapted |
| 33 | **Settings — Storage, Privacy, Shortcuts & About** | Drill-down pages: Storage (Cache size/clear, Local Music folders, Backup/Restore JSON + Pre-merge backup restore); Privacy (24-row network disclosure list including IP visibility to podcast/radio hosts, Wipe All Data confirmation requiring `"Whytify"`); Shortcuts (Hardware keyboard shortcuts on tablet only; Win32 Global Hotkeys excluded); About (Version, Open-source notices, GitHub link). | Adapted |

---

## 11. Reusable Component Design Specifications

All interactive components enforce a **`>= 48 × 48 dp` minimum touch target** (padding invisibly around smaller `36–40 dp` visual shapes where needed).

| Component | Visual Anatomy & Dimensions | States & Behaviour | Accessibility |
|---|---|---|---|
| **Primary / Secondary / Ghost / Danger Button** | Pill (`full` radius), `8 dp` icon-label gap. Heights: `40 dp` (`Sm` visual, `48 dp` hit area), `44 dp` (`Md` visual, `48 dp` hit area), `48–52 dp` (`Lg`). `14–16 sp` weight `600`. | `Primary` (`Primary Accent` gradient fill, `On Accent` text), `Secondary` (`Surface Elevated` + `1 dp` `Border Hairline`), `Ghost` (transparent), `Danger` (`Danger Solid Fill` + `On Danger`). Press scales to `0.97` (`100 ms`). Loading replaces icon with spinner. | `busy` / `disabled` state announced; `>= 4.5:1` contrast. |
| **Icon Button** | Circular (`48 × 48 dp` touch target, `20–24 dp` Lucide icon). Optional `4 × 4 dp` bottom `Accent Text` indicator dot when toggled active. | Pressed/Active uses `Accent Text` + `Accent Tint`. Morphs smoothly (`260–420 ms`) for Play/Pause, Volume, Repeat, Download. | Required content description; never relies on hover tooltip. |
| **Segmented Control** | Pill track (`Segmented Track`, `4 dp` padding, `4 dp` gap) with `40 dp` tall option pills (`48 dp` touch height). Active pill uses `Surface Elevated` + `1 dp` `Border Strong`. | Smooth `180 ms` background/text transition. | Radio-group semantics; selected state announced. |
| **Tabs** | Horizontally scrollable tab strip (`44–48 dp` height, `16 dp` horizontal padding per tab) with `2 dp` bottom `Primary Accent` indicator bar. | Active tab uses `Text Primary` (`14 sp` `600`); inactive uses `Text Secondary`. | Tablist/tab semantics; selected state announced. |
| **Slider** | `48 dp` touch height; `4 dp` track (`6 dp` while dragging) in `State Pressed`; `Primary Accent` active fill; `16 dp` circular thumb (`Text Primary` + shadow). | Dragging scales thumb slightly (`1.15×`) and shows live value tooltip/readout above thumb while finger is down. | Adjustable slider semantics with formatted value announcement (e.g., `"1 minute 24 seconds of 3 minutes 48 seconds"`). |
| **Switch** | `48 × 28 dp` pill track (`48 dp` touch target height) with `22 × 22 dp` sliding thumb. | Checked: `Primary Accent` fill + `#FFFFFF` thumb. Unchecked: `State Pressed` track + `Text Primary` thumb. `180 ms` slide. | Switch role tied to row label; state announced. |
| **Text Input & Search Input** | `Text Input`: `<label>` (`12 sp` `600`) + `48 dp` field (`Surface Elevated`, `1 dp` `Border Strong`, `8 dp` radius) + helper/error line. `Search Input`: `48 dp` pill (`Panel Surface`, `1 dp` `Border Hairline`), `18 dp` search icon, `48 dp` Clear (`X`) button. | Focus ring `2 dp` `Accent Text`. Error turns border `Danger Accent` and shows `Danger Text` hint below. | Explicit label association; error announced as alert. |
| **Progress Bar & Spinner** | `Progress Bar`: `6 dp` tall pill (`State Pressed` track, `Primary Accent` fill; `1.4 s` indeterminate sweep). `Spinner`: `20–24 dp` circular stroke (`800 ms` linear rotation). | Determinate (downloads, matching) vs indeterminate (connecting). | Progress value announced periodically without spam. |
| **Banner** | `12 dp` radius card (`Panel Surface` / `Glass Overlay`, `16 dp` padding, `12 dp` gap) with leading `20 dp` semantic icon (`Info`, `Success`, `Warning`, `Danger Accent`), wrapping copy, and action buttons. | Dismissible or persistent depending on severity (e.g. Store recovery, Opt-in prompt). | Live-region status or alert semantics. |

---

## 12. Track Rows, Album Cards, Artist Cards & Playlist Cards

### 12.1 Track Row (`Adapted`)
- **Height:** `64 dp` minimum (`56 dp` visual density on tablets; `64–72 dp` on phones for comfortable `48 dp` targets).
- **Anatomy (Left to Right):**
  1. **Leading Slot (`44 × 44 dp` Artwork, `8 dp` radius):** Optional track number (`24 dp` wide) on Album detail screens; otherwise `44 × 44 dp` `Cover` with `"music"` fallback. When active/playing, overlays a subtle dark scrim + **3-bar animated Equalizer (`15 × 16 dp`)** (freezes when paused).
  2. **Text Stack (`flex-1`, `min-width: 0`):**
     - **Row 1:** Track Title (`14 sp`, weight `600`, `Text Primary`, 1-line ellipsis; turns `Accent Text` when playing) + inline micro-badges (`Source Pill` or amber `Missing` pill when local file is absent).
     - **Row 2:** Artist name(s) (`12 sp`, `Text Secondary`, 1-line ellipsis) + optional `• Duration` (`tabular-nums`, `Text Tertiary`).
  3. **Trailing Actions:**
     - **Like Heart (`48 × 48 dp`):** Filled `Accent Text` when liked; outline `Text Secondary` otherwise. (Hidden or mapped to Favorites for Radio; hidden for Podcast episodes, which show Unplayed dot / Download state instead.)
     - **Overflow Menu (`⋯`, `48 × 48 dp`):** Opens the **Track Action Bottom Sheet**.
- **Active Highlight:** `Accent Tint` background + `3 dp` left `Primary Accent` bar.
- **Gestures:** Single tap anywhere on the row plays/switches to the track (respecting user's Double-Click / Tap setting); long-press anywhere opens the **Track Action Bottom Sheet** (and triggers multi-select mode if supported in that list).

### 12.2 Album, Artist & Playlist Cards (`Adapted`)

| Card Type | Dimensions & Aspect | Cover Shape | Content & Action |
|---|---|---|---|
| **Media Card (Album / Track Shelf)** | `144–168 dp` width in horizontal carousels; `50%` width minus gutter in 2-col phone grids (`160–216 dp` on tablets). `8 dp` inner padding, `Card Resting` bg. | `1:1` square, `12 dp` radius (`Square` `8 dp` for compact thumbs). | Cover + Title (`14 sp` `600`, max 2 lines) + Subtitle (`12 sp`, max 2 lines). **Mobile Adaptation:** Remove desktop hover-only play button; tapping card opens detail (or plays track); a compact `36 dp` translucent play badge in the bottom-right corner (`48 dp` hit area) or card `⋯` menu allows 1-tap play. |
| **Artist Card** | Same grid width as Media Card. | `1:1` circle (`Radius Full`). | Centered title (`14 sp` `600`, 1–2 lines) + `"Artist"` / genre caption (`12 sp`). Tapping opens Artist detail. |
| **Playlist Card** | `12 dp` inner padding, `14 dp` radius. | `1:1` `2×2` **Cover Mosaic** (`12 dp` radius) — or solid `Primary Accent` gradient card with white heart for **Liked Songs**; dashed `2 dp` border with `+` for **New Playlist Card**. | Title (`15 sp` `700`) + track count / smart badge (`12 sp`). Tapping opens Playlist; `36–40 dp` play button (`48 dp` touch area) at bottom-right of cover starts playback directly. |

---

## 13. Bottom Sheets, Dialogs, Menus & Notifications

### 13.1 Modal Bottom Sheets (Replaces Context Menus & Popovers)
- **Geometry:** Anchored to bottom, full width on phones (`max-width: 560 dp` centered on tablets), top corners `20–24 dp` radius, `Glass Overlay` surface, `1 dp` top `Border Hairline`, `36 × 4 dp` centered drag handle (`Border Strong`) with `12 dp` top padding, plus bottom safe-area inset.
- **Backdrop:** `Modal Scrim` (`rgba(0,0,0,0.66)` dark / `rgba(25,24,22,0.40)` light).
- **Dismissal:** Swipe down, tap scrim, or system Back gesture.
- **Standard Menu Item Row:** `48–52 dp` height, `16 dp` horizontal padding, `12 dp` gap, `20 dp` leading Lucide icon, `14 sp` label (`Danger Text` for destructive items like `Remove` or `Delete`), optional trailing checkmark (`Accent Text`) or badge.

### 13.2 Confirmation & Input Dialogs
- **Geometry:** Centered floating modal (`max-width: 400 dp` `Sm` / `560 dp` `Md`, `16 dp` screen margin), `16 dp` radius, `Glass Overlay`, `20–24 dp` padding.
- **Usage:** Destructive confirmations (`Delete Playlist`, `Clear History`, `Disconnect Scrobbler`, `Wipe All Data` requiring typing `"Whytify"`), `New Playlist` input, `OPML Import` confirmation, `Tag Editor` modal.

### 13.3 Toast Notifications
- **Placement:** Floating above Mini-Player + Bottom Nav (`16 dp` horizontal margin, `max-width: 400 dp` centered on tablets) so they never obscure transport controls.
- **Stacking & Merging:** Maximum `3` visible toasts; identical messages merge and display a `×N` counter badge.
- **Auto-Dismiss Timers:** `Info` = `5 s`, `Success` = `4 s`, `Error` = `8 s`. Touching/focusing a toast pauses its timer. Toasts carrying an explicit action button (e.g., `Undo`) remain visible until acted upon or dismissed.
- **Tone Icons:** `20 dp` `Info`, `Success`, or `Danger Text` icon + `14 sp` message + `48 × 48 dp` close (`×`) button.

---

## 14. Queue, Lyrics, Audio Effects & Playback Control Experiences

### 14.1 Queue Sheet
- **Header:** Segmented switch (`Queue` | `Lyrics`) + `Clear` + `Save as Playlist` buttons.
- **Body:** `Now Playing` pinned card at top (`Accent Tint`), followed by `Up Next` list. Each queued row has a `48 × 48 dp` trailing **drag handle (`grip-vertical`)** for touch reordering (replacing desktop's pointer-only row drag), plus swipe-to-remove or `⋯` menu (`Play now`, `Move to top`, `Remove`).

### 14.2 Lyrics Experience
- **Privacy Gate:** If Lyrics lookup is disabled, displays an inline opt-in card explaining what is sent (track title/artist/duration) with an `Enable Lyrics` CTA. Local `.lrc` files load automatically without network calls.
- **Synced View:** Active lyric line scales subtly (`1.04×`), highlights in `Text Primary` with subtle glow, and auto-scrolls smoothly to center. Manual touch scrolling pauses auto-scroll for `4 s` with a `"Jump to current"` pill.
- **Tools Pill:** Compact bottom bar offering `Translate` toggle and `-500 ms` / `+500 ms` timing offset steppers (`48 × 48 dp`).

### 14.3 Audio Effects & Equalizer Sheet
- **Controls:**
  1. Header: `Reset` button (disabled when all effects are neutral) + horizontally scrollable **Preset Chips**.
  2. **6 DSP Sliders** (`48 dp` hit height, live numeric readout): `Speed`, `Pitch` (disabled when linked to Speed), `Reverb`, `Bass Boost`, `Drive`, `Crossfade`.
  3. **2 Switches:** `Link Pitch & Speed`, `Even out loudness` (explicitly notes that real-time leveling pauses automatically when ReplayGain data is active on the track).
  4. **Collapsible Equalizer Section:** Switch between **10-Band Graphic EQ** (vertical faders in a horizontal scroll/grid) and **8-Band Parametric EQ** (band selector `1–8`, filter type segmented buttons `Low` / `Peak` / `High`, **logarithmic `20 Hz–20 kHz` Frequency slider**, Gain slider, Q slider, and `Save Curve` button that activates once the curve differs from neutral).

### 14.4 Playback Control Rules (Preserved)
- **Play & Skip Accounting:** Music plays count at `min(30 s, duration / 2)`, mutually exclusive with `< 12 s` skips. Scrobbling (if enabled) counts at `min(240 s, duration / 2)` for music tracks `>= 30 s`. Podcasts mark played at `>= 95%` and save resume position periodically.
- **Previous Button:** Restarts current track if `> 3.0 s` elapsed; otherwise goes to previous queue item.
- **End-of-Queue & Next:** Pressing `Next` at the end of a queue keeps UI and engine state strictly synchronized (either pauses cleanly or keeps playing with `"No next episode/track"` toast).
- **Bluetooth / Headphone Disconnect:** When enabled, physical unplugging or Bluetooth disconnect pauses playback and displays a single `"Paused because the output device was disconnected"` toast (never double-firing, and never triggering on manual user pauses).
- **Provider Fallback:** If a stream fails, transparent fallback searches enabled providers within a `4 s` deadline (rejecting remix/live/nightcore mismatches) and shows a single `"Playing via <provider>"` toast while preserving original track metadata.
- **A–B Loop & Sleep Timer:** A–B Loop (`>= 0.25 s` segment) and Sleep Timer (`1–720 min` or `End of song`, blocked on live Radio) are accessible from Now Playing overflow / utility bar.

---

## 15. Settings and Appearance Customisation

Desktop's fixed `208 px` two-column Settings layout becomes a **stacked drill-down list** from **More → Settings**:

1. **Settings Root:** List of 8 grouped cards (`General`, `Appearance`, `Playback`, `Lyrics`, `Storage & Library`, `Privacy`, `Hardware Keyboard` [tablet/keyboard], `About`) with `20 dp` icon chip, title, 1-line summary, and chevron (`>= 56 dp` row height).
2. **General:** Language picker sheet (15 locales with flag icons), Theme (`Dark` / `Light` / `System`), Accent mode (`Cover` / `7 Presets` / `Custom` hex), Enabled Music Providers, Integrations (`ListenBrainz`, `Last.fm`, `Spotify Import`, `Jamendo`, `Discord` where applicable), Provider Health status.
3. **Appearance (Customize):**
   - **Color:** Live preview strip + Theme & Accent selectors.
   - **Backdrop:** Toggle Ambient Artwork, Blur (`0–96 dp`), Brightness, Dimming.
   - **Glass & Surfaces:** Panel Opacity slider, Panel Border toggle, Corner Radius scale, **Low-Power / Solid Mode** toggle.
   - **Layout & Chrome:** Card Size (`Compact` / `Standard` / `Large`), Home section toggles (`7` sections), Mini-Player / Now Playing element toggles, **Reset to Defaults** button.
   - *(Desktop's `User CSS` raw stylesheet editor is excluded on mobile.)*
4. **Playback:** Row tap behaviour, Stream Quality, `Pause when headphones are unplugged` toggle, **ReplayGain** mode (`Off` / `Track` / `Album` — explicitly documents `-14 LUFS` target and that local tags are shifted `+4 dB` to match), Audio Effects defaults, Clear A–B Loop.
5. **Lyrics:** Opt-in toggle with plain-language privacy explanation.
6. **Storage & Library:** Cache usage + Clear Cache, Local Music / Watched Folders list (with `Scan Now`, progress, `Offline` badge, `Remove Missing Tracks`), Single-file JSON Backup Export/Import (explicitly notes secrets/tokens are never backed up), Restore from Pre-Merge Backup.
7. **Privacy:** Scrollable 24-item network disclosure list (stating clearly when podcast/radio hosts see the user's IP address) + **Delete All My Data** destructive action (requires typing `"Whytify"`).
8. **About:** App icon + name, Version number, Open-source third-party licences viewer, GitHub repository link.

---

## 16. Animations, Transitions, Durations & Easing

All animations preserve desktop's exact timing tokens and snap immediately to `0 ms` when **Reduced Motion** or **Low-Power Mode** is enabled.

| Motion Token / Effect | Duration | Easing Curve | Mobile Usage | Reduced-Motion / Low-Power |
|---|---|---|---|---|
| **Press Feedback** | `100 ms` | `cubic-bezier(0.2, 0.8, 0.2, 1)` | Button/card active press (`scale 0.97`) | `0 ms` |
| **Control Transition** | `180 ms` | `cubic-bezier(0.2, 0.8, 0.2, 1)` | Switch thumb slide, tab indicator, slider track (`4 -> 6 dp`), border focus | `0 ms` |
| **Dialog / Toast** | `240 ms` | `cubic-bezier(0.2, 0.8, 0.2, 1)` | Scrim fade, dialog scale-in (`0.97 -> 1.0`, `8 dp` Y), toast slide-in (`12 dp` Y) | `0 ms` |
| **Sheet / Now Playing** | `280 ms` | `cubic-bezier(0.2, 0.8, 0.2, 1)` | Bottom sheet expand/collapse, Full-Screen Now Playing slide-up/down | `0 ms` |
| **Ambient Crossfade** | `700 ms` | `ease-in-out` | Cover backdrop crossfade & dynamic accent colour interpolation | `0 ms`; flat background |
| **Icon Morphing** | `260–420 ms` | `cubic-bezier(0.2, 0.8, 0.2, 1)` | Play/Pause (`260 ms`), Volume, Repeat, Download done (`420 ms`) | Instant swap |
| **Synced Lyrics** | `450–600 ms` | `cubic-bezier(0.34, 1.4, 0.64, 1)` | Active lyric line emphasis & word fill | Instant highlight |
| **Functional Loops** | `800 ms` / `1.6 s` | Linear | Spinner (`800 ms` kept even in reduced motion); Skeleton shimmer (`1.6 s`, disabled in reduced motion) | Spinner kept; shimmer static |

---

## 17. Loading, Empty, Error, Offline & Unavailable States

| State | Visual Treatment & UX Behaviour |
|---|---|
| **Loading (Lists & Grids)** | Show `Skeleton` placeholders (`1.6 s` shimmer, or static `Surface Elevated` in reduced motion): `8` track row skeletons for lists, `1:1` card skeletons for grids, `5`-bar skeleton for lyrics, and `Spinner` (`20–24 dp`) inside buttons or modal steps. |
| **Connecting (Stream / Radio)** | Mini-player and Now Playing display `"Connecting..."` / `"Loading..."` with subtle spinner; newer play tap immediately cancels older pending connection attempts. |
| **Empty States** | Centered `64 dp` circular `Surface Elevated` icon chip + `18 sp` bold title + `14 sp` muted description + primary CTA button (e.g., `Search Music`, `Create Playlist`, `Add Local Folder`). |
| **Error States** | Inline `Banner` or full-section `ErrorState` with `Danger Text` icon, sanitized plain-language error message (no URLs, tokens, or stack traces), and an explicit `Retry` button. Transient errors auto-dismiss in `8 s` toasts. |
| **Offline Mode** | Local Music, Downloaded tracks, cached Library playlists/metadata, and previously cached Podcast episodes remain fully browsable and playable. Network-only sections show a calm offline banner with `Retry` without crashing or clearing saved data. |
| **Unavailable / Missing Items** | Missing local files show an amber `Missing` pill and skip cleanly to the next playable item with a toast. Radio stations failing repeatedly show an `Unavailable` badge while remaining in Favorites so the user can retry or remove them. |

---

## 18. Accessibility, TalkBack, Reduced Motion, Font Scaling & Touch Targets

1. **Minimum `48 × 48 dp` Touch Targets:** Every interactive control (buttons, icon buttons, track row hearts, `⋯` overflow buttons, drag handles, slider tracks, switches, tab items, bottom nav items) must have at least a `48 × 48 dp` touch target, even if the visual icon is `20–24 dp` or visual button height is `36–40 dp`.
2. **TalkBack / VoiceOver Semantics:**
   - Every icon-only button has a descriptive localized label (`"Play"`, `"Pause"`, `"Add to favorites"`, `"More options for <Title>"`). Decorative emblems and icons are hidden from screen readers.
   - All Smart Playlist rule dropdowns and value inputs must carry explicit accessible labels (fixing the desktop audit gap).
   - Live regions announce search result counts, download/import progress, active sleep timer (`timer` role), and error banners (`alert` role).
   - Modal bottom sheets and dialogs trap screen-reader focus and restore focus to the triggering element on dismissal.
   - Drag-and-drop reordering in Queue and Playlists must always have accessible alternatives (`Move up` / `Move down` / `Move to folder`) inside the row's `⋯` sheet.
3. **Font Scaling (`sp`):** Layouts must adapt cleanly up to `200%` OS font scaling without text clipping or overlapping controls (wrap settings rows vertically when needed).
4. **Reduced Motion & Low Power:** Respect both the OS `Reduce Motion` / `Animator Duration Scale = 0` setting and the in-app **Low-Power Mode** toggle.
5. **Contrast:** Maintain `>= 4.5:1` contrast for all body/caption text and `>= 3:1` for large text and UI icons across both Dark ("Gece") and Light ("Kağıt") themes and all 7 accent presets.

---

## 19. Responsive Behaviour (Android Phones & Tablets)

| Breakpoint / Form Factor | Width Class | Navigation Chrome | Content Grid & Detail Layout | Player & Sheets |
|---|---|---|---|---|
| **Compact Phone** | `< 600 dp` | `64 dp` 4-tab Bottom Nav + `56 dp` Top Bar (`16 dp` gutters) | `1`-col Home action cards; `2`-col Media/Playlist/Suggestion grids; stacked Detail Hero (`160 dp` cover) | `64 dp` Mini-Player above Bottom Nav; full-width Modal Bottom Sheets (`85–100%` height) |
| **Large Phone / Foldable (Unfolded Portrait)** | `600–839 dp` | `64 dp` Bottom Nav (`24 dp` gutters) | `2–3`-col Media/Playlist grids; side-by-side Detail Hero (`176 dp` cover) | Floating centered Mini-Player (`max-width: 560 dp`); centered `560 dp` max-width Sheets |
| **Tablet / Landscape Foldable** | `>= 840 dp` | Left `80 dp` **Navigation Rail** (`Home`, `Search`, `Library`, `More`, `Settings` at bottom) + `32–48 dp` gutters | `3–5`-col adaptive grids (`160–216 dp` cards); `3`-col Home action cards; `4`-col Stats metrics | Optional `344 dp` docked right Queue/Lyrics panel (like desktop `>= 1280 px`); split-pane Now Playing (artwork left, controls/lyrics right) |

---

## 20. User Journeys and Expected Interactions

1. **First Launch & Onboarding:** Opens on **Home** in Dark ("Gece") + Indigo (`#6366F1`) + Cover Accent active. Shows `WelcomeCard` with language quick-picker and `ActionCards` (`Search`, `Import`, `Local Music`). Opt-in features (Radio, Podcasts, Lyrics, Scrobbling) remain off until explicitly enabled.
2. **Search & Play:** Tap **Search** tab → tap pill input (keyboard opens) → type query (`250 ms` debounce) → tap track row → Mini-Player slides in, cover artwork extracts accent & crossfades ambient backdrop (`700 ms`), active row highlights with animated 3-bar equalizer.
3. **Like / Favorite:** Tap heart on Track Row, Mini-Player, or Now Playing → fills with `Accent Text`. Music tracks add to `Library → Liked`; Radio stations toggle `Radio → Favorites` (never polluting Liked songs).
4. **Create & Organize Playlists:** In `Library → Playlists`, tap `+ New Playlist` → enter name → opens Playlist Detail → add songs, reorder via `48 dp` drag handles or `⋯` menu, move into a folder via `⋯ → Move to folder`, or export M3U8/CSV via OS Save/Share sheet.
5. **Podcasts & Radio:** Open **More → Podcasts** or **More → Radio** → accept opt-in prompt once → browse/search → tap episode/station to stream. Podcasts remember per-feed speed and resume position; Radio displays `LIVE`, ICY metadata, and disables seeking.
6. **Customise Theme & Effects:** Open **More → Settings → Appearance** to tune Theme, Accent, Blur, Glass Opacity, or Low-Power mode with instant live preview; tap `FX` in Now Playing to adjust Speed, Pitch, Reverb, GEQ/PEQ, or ReplayGain.

---

## 21. Visual Acceptance Criteria & Screenshot Verification Checklist

Before any mobile milestone is visually signed off, verify screenshots across **Dark ("Gece")**, **Light ("Kağıt")**, **Compact Phone (`360×800 dp`)**, **Standard Phone (`412×915 dp`)**, and **Tablet (`1024×768 dp`)**:

- [ ] **Brand Fidelity:** Canvas matches `#0F0F0E` (Dark) / `#E9E6DF` (Light); Indigo `#6366F1` is default accent; `Inter` and `Plus Jakarta Sans` render cleanly.
- [ ] **Ambient & Glass:** Blurred cover backdrop crossfades smoothly (`700 ms`), text remains readable (`>= 4.5:1`), and Low-Power mode cleanly switches to opaque `Glass Solid Fallback`.
- [ ] **Navigation & Insets:** Bottom Nav (`64 dp`), Mini-Player (`64 dp`), and Top App Bar respect status bar, punch-hole/notch, and gesture navigation insets with zero overlap.
- [ ] **Now Playing Forced Dark:** Full-Screen Now Playing always uses Dark Theme tokens even when Light Theme is active, with bright artwork properly scrimmed.
- [ ] **No Hover/Desktop Artifacts:** Zero hover-only play buttons, zero `450 ms` tooltips, zero desktop window controls, zero clipped text at `200%` font scale.
- [ ] **Touch Targets:** Every interactive control measures `>= 48 × 48 dp` in layout bounds.
- [ ] **State Coverage:** Verified screenshots for Loading skeletons, Empty states, Offline mode, Missing local file amber pill, Radio `LIVE` + `Unavailable` badge, and Error toast/banner.

---

## 22. Asset and Dependency Licensing Requirements

### 22.1 Directly Transferable Whytify Assets
Only the **three original Whytify branding assets** (licensed under **MIT**, Whytify original work) may be transferred directly:
1. **Whytify Equalizer Emblem** (monochrome mask SVG/vector)
2. **Whytify App Icon** (Indigo + white equalizer bars SVG/adaptive icon source)
3. **Whytify Wordmark** (vector logotype)

*No source files, stylesheets, fonts, or third-party assets from the desktop repository may be copied directly.*

### 22.2 Independently Obtainable Third-Party Fonts & Icons

| Asset / Library | Source & Format | Licence | Compliance Obligation |
|---|---|---|---|
| **Inter** (Variable `100–900`) | Google Fonts / Fontsource upstream (`TTF` / `OTF` / `WOFF2`) | **SIL Open Font License 1.1 (OFL-1.1)** | Bundle full `OFL.txt` licence text in app About / Open-Source Licences screen and distribution package; do not sell font standalone. |
| **Plus Jakarta Sans** (Variable `200–800`) | Google Fonts / Fontsource upstream (`TTF` / `OTF` / `WOFF2`) | **SIL Open Font License 1.1 (OFL-1.1)** | Bundle full `OFL.txt` licence text in app About / Open-Source Licences screen and distribution package; do not sell font standalone. |
| **Lucide Icons** (`24×24`, `2 px` stroke) | Official Lucide upstream (`lucide-icons` / Android VectorDrawable / SVG) | **ISC License** *(with Feather-derived icons under **MIT**)* | Include ISC & MIT copyright/licence notices in the app's Open-Source Licences screen. |
| **Flag Icons** (15 locale flags) | Official `flag-icons` upstream (`4×3` / `1×1` SVGs) | **MIT License** | Include MIT copyright/licence notice in the app's Open-Source Licences screen. |

---

## 23. Known Limitations and Unverified Behaviour

1. **Unverified Desktop Runtime Visuals:** In the desktop audit, live external artwork palette extraction, hardware Bluetooth disconnect/SMTC overlay visuals, and multi-locale RTL runtime rendering were not verified with live external network/hardware events and therefore require first-party verification on physical Android hardware.
2. **Android Pre-API 31 Glass Blur:** Real-time `24–56 dp` backdrop blur is natively hardware-accelerated on Android 12+ (API 31+) and iOS, but requires graceful fallback to translucent/solid `Glass Solid Fallback` (`#1F1E22` / `#FDFCFA`) on Android 10–11 devices to avoid frame drops.
3. **M4A Tag Editing:** Desktop tag editing for M4A files is explicitly marked **Experimental** due to limited fixture coverage; mobile tag editing (if implemented in a later phase) must retain the same `Experimental` warning badge or defer M4A writes until verified.
4. **Desktop-Only Features Intentionally Omitted:** Window titlebar controls, floating `380 × 150 px` mini window, global Win32 hotkeys, `yt-dlp` desktop binary onboarding, and raw `User CSS` editing have no direct mobile counterpart and are excluded by design.
5. **Remaining Design Decisions Outside R3 Acceptance:**
   - **Podcast Skip Controls on Mini-Player / Notification:** Whether Podcast playback replaces Next/Previous with `-15 s` / `+30 s` seek buttons on the Mini-Player and Android `MediaSession` notification.
   - **Android Adaptive Icon Background:** Whether the Android launcher icon uses `#0F0F0E` ("Gece") or `#6366F1` (Indigo) as the adaptive background layer behind the equalizer mark.

## 24. R3 final polish implementation notes

- Mobile Home uses denser card metadata and section spacing. Carousel fading applies at the trailing edge so the first visible card stays clear. Mixes with identical track membership are collapsed; artist overlap alone is not a duplicate.
- Mobile Search recent history is committed only after explicit submission or selecting a recent/suggestion query, and only when results contain items.
- Mobile Library keeps Create Playlist primary and groups secondary actions compactly. Appearance owns mobile theme, accent, and low-power preferences; Android omits unsupported desktop tray, sidebar, player-bar, and global-shortcut controls.
- Now Playing keeps its square artwork and immersive background, adds the existing Like/Lyrics/Queue actions, and uses a more balanced vertical layout. The existing 48 dp touch target, reduced-motion, and low-power requirements continue to apply.
