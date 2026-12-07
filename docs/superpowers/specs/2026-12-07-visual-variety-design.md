# Visual Variety Design

## Goal
Make `acli-zerkalo` output more visually diverse while preserving its existing terminal-art aesthetic (Unicode/ASCII + ANSI truecolor).

## Constraints
- Keep current behavior and controls working (all 7 existing modes, presets, tuning, screenshots, debug).
- Minimal, focused changes: extend render modes and add palette styling; no unrelated refactors.
- Linux/V4L2/Rust/crossterm architecture unchanged.
- No secrets in code/logs; verification required before claiming done.

## 1. New render modes
Add 3 modes to `RenderMode` and renderer dispatch:

- `sextant` — Unicode sextant blocks (2x3 pixels per terminal cell, U+1FB00 range) for denser geometric detail than quadrant/braille. Pixel grid: `gw*2 x gh*3`. Color: average fg/bg by on/off pixels (same approach as quadrant). Mono: same characters, no ANSI color.
- `stipple` — ordered Bayer 4x4 dither texture mapped through the existing ASCII ramp. Produces a retro/print stipple look while reusing ASCII style. Pixel grid: `gw x gh` (1:1 like ascii). Uses luma + Bayer threshold to choose ramp index.
- `neon` — dark stylized mode: low-contrast luma base plus Sobel edge highlight tinted by source color. Uses existing `edge_sensitivity`. Pixel grid: `gw x gh`. In color mode edges glow with source hue; dark areas remain subdued. In mono mode behaves like a contrasty edge/shade hybrid.

`RenderMode::next()` cycles through all 10 modes in order:
`Blocks -> Ascii -> Braille -> Shade -> Edge -> Dither -> Quadrant -> Sextant -> Stipple -> Neon -> Blocks`.

CLI `--mode` accepts: `blocks ascii braille shade edge dither quadrant sextant stipple neon` (plus existing aliases). Help text updated.

## 2. Color palettes
Add `Palette` enum: `Natural`, `Amber`, `Green`, `Thermal`.
- `Natural`: original RGB.
- `Amber`: monochrome amber tint from luma (warm orange/yellow).
- `Green`: monochrome green tint from luma (matrix/terminal green).
- `Thermal`: luma-mapped gradient (dark blue -> magenta/red -> yellow/white).

Runtime key: `k` cycles palette. Status shows `pal:<name>`. Help/README updated.

Implementation:
- `AppState` gets `palette: Palette` (default Natural).
- Central pure function `apply_palette(r,g,b,palette) -> (u8,u8,u8)` in `src/app.rs`.
- Palette is applied to color output consistently: for per-pixel modes pass palette-adjusted colors; for fg/bg modes apply to fg/bg colors before emitting ANSI. Existing mono mode (`color=false`) is unaffected.
- Presets set palette explicitly: Natural -> Natural, Night -> Green, Vivid -> Natural, Art -> Thermal.

## 3. App/render integration
- `src/render.rs`: add `render_sextant_into`, `render_stipple_into`, `render_neon_into` (+ wrappers for tests). Reuse helpers (`push_fg`, `push_fg_bg`, `push_utf8`, `push_u8`, `luma`).
- `src/app.rs`: extend sizing/dispatch for 3 modes; sextant uses 2x3 pixel cell like braille/quadrant family; stipple/neon use 1x1.
- `render_edge_into` keeps sensitivity parameter. `neon` computes Sobel magnitude internally (same formula as edge) and applies `edge_sensitivity` for the glow threshold/intensity.
- `README.md` and `print_help()` list new modes/keys.

## 4. Tests
Add/adjust tests:
- `config`: parse new mode names; mode cycle includes new modes.
- `app`: key `k` cycles palette; status contains palette name; preset behavior includes palette where specified.
- `render`: sextant renders expected cell count for 2x3 input; stipple/neon produce non-empty output with expected line structure; palette function maps black/white/luma deterministically (if unit-tested).

## 5. Verification
Before completion run:
- `cargo fmt --all --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test`
- `cargo build --release`

## Non-goals
- No new external dependencies.
- No Sixel/Kitty graphics protocol.
- No refactor of capture pipeline.
