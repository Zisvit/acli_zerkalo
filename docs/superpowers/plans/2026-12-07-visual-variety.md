# Visual Variety (Modes + Palettes) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add 3 new render modes (`sextant`, `stipple`, `neon`) and 4 color palettes (`natural`, `amber`, `green`, `thermal`) cycled by `k`, preserving the existing terminal-art aesthetic and all current controls.

**Architecture:** Extend `RenderMode`/config parsing/help, add renderers in `src/render.rs` following existing `*_into(frame, color, out)` byte-buffer pattern, add `Palette` + `apply_palette(r,g,b,palette)->(u8,u8,u8)` in `src/app.rs`, and wire palette/mode dispatch in `src/app.rs` (status/help/presets/key). Neon computes Sobel magnitude internally (uses `edge_sensitivity`) and paints a darkened base with edge glow.

**Tech Stack:** Rust, `image`/existing frame pipeline, crossterm app loop, cargo fmt/clippy/test.

---

## File Structure

- Modify: `src/config.rs` — add `Sextant|Stipple|Neon` to `RenderMode`, cycle order, `as_str`/`FromStr`, help/USAGE strings, mode tests.
- Modify: `src/render.rs` — add `render_sextant_into`, `render_stipple_into`, `render_neon_into` (+ wrappers for tests), keep ASCII/edge conventions.
- Modify: `src/app.rs` — add `Palette` enum, `palette` field in `AppState`, `apply_palette` fn, `k` key, status/help, palette application in color render paths (or helper used by renderers via app-side wrappers), preset palette assignments, mode sizing/dispatch, tests.
- Modify: `README.md` — document new modes and `k` palette key.

Note: to keep renderers simple and avoid changing every renderer signature, palette will be applied in `src/app.rs` by transforming frame colors before rendering when palette != Natural (for color mode). Neon/stipple/sextant still render from frame pixels; palette transform makes all color modes consistent. For neon's glow tint, transform is applied to the base frame and the glow uses transformed edge color.


### Task 1: Extend RenderMode/config for new modes

**Files:**
- Modify: `src/config.rs`
- Test: `src/config.rs` (inline tests)

- [ ] **Step 1: Write the failing tests**

Update `mode_cycles` and add parse/label expectations:

```rust
    #[test]
    fn mode_cycles() {
        assert_eq!(RenderMode::Blocks.next(), RenderMode::Ascii);
        assert_eq!(RenderMode::Ascii.next(), RenderMode::Braille);
        assert_eq!(RenderMode::Braille.next(), RenderMode::Shade);
        assert_eq!(RenderMode::Shade.next(), RenderMode::Edge);
        assert_eq!(RenderMode::Edge.next(), RenderMode::Dither);
        assert_eq!(RenderMode::Dither.next(), RenderMode::Quadrant);
        assert_eq!(RenderMode::Quadrant.next(), RenderMode::Sextant);
        assert_eq!(RenderMode::Sextant.next(), RenderMode::Stipple);
        assert_eq!(RenderMode::Stipple.next(), RenderMode::Neon);
        assert_eq!(RenderMode::Neon.next(), RenderMode::Blocks);
    }

    #[test]
    fn parse_new_modes() {
        assert_eq!(Config::parse(["acli-zerkalo", "--mode", "sextant"]).unwrap().mode, RenderMode::Sextant);
        assert_eq!(Config::parse(["acli-zerkalo", "--mode", "stipple"]).unwrap().mode, RenderMode::Stipple);
        assert_eq!(Config::parse(["acli-zerkalo", "--mode", "neon"]).unwrap().mode, RenderMode::Neon);
    }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo test config -- --nocapture`
Expected: FAIL (missing variants/strings).

- [ ] **Step 3: Write minimal implementation**

In `src/config.rs`:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderMode {
    Blocks,
    Ascii,
    Braille,
    Shade,
    Edge,
    Dither,
    Quadrant,
    Sextant,
    Stipple,
    Neon,
}
```

Update `next()`:

```rust
    pub fn next(self) -> Self {
        match self {
            Self::Blocks => Self::Ascii,
            Self::Ascii => Self::Braille,
            Self::Braille => Self::Shade,
            Self::Shade => Self::Edge,
            Self::Edge => Self::Dither,
            Self::Dither => Self::Quadrant,
            Self::Quadrant => Self::Sextant,
            Self::Sextant => Self::Stipple,
            Self::Stipple => Self::Neon,
            Self::Neon => Self::Blocks,
        }
    }
```

Update `as_str()`:

```rust
            Self::Sextant => "sextant",
            Self::Stipple => "stipple",
            Self::Neon => "neon",
```

Update `FromStr`:

```rust
            "sextant" => Ok(Self::Sextant),
            "stipple" => Ok(Self::Stipple),
            "neon" => Ok(Self::Neon),
            _ => bail!(
                "unknown mode '{s}' (expected: blocks|ascii|braille|shade|edge|dither|quadrant|sextant|stipple|neon)"
            ),
```

Update help strings:

```rust
    println!("acli-zerkalo - terminal camera mirror (ASCII/blocks/braille/shade/edge)");
```
keep name line as-is or generalize to `terminal camera mirror`; and:

```rust
    println!("  acli-zerkalo [--device /dev/video0] [--size 1280x720] [--fps 30] [--mode blocks|ascii|braille|shade|edge|dither|quadrant|sextant|stipple|neon] [--list-devices] [--debug] [--no-color] [--no-mirror]");
```

```rust
    println!(
        "  --mode <mode>       blocks|ascii|braille|shade|edge|dither|quadrant|sextant|stipple|neon (default: blocks)"
    );
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo test config -- --nocapture`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
cd /home/deb/Projects/acli_zerkalo
git add src/config.rs
git commit -m "feat: add sextant stipple neon render modes"
```

### Task 2: Add Palette + apply_palette in app

**Files:**
- Modify: `src/app.rs`
- Test: `src/app.rs` (inline tests)

- [ ] **Step 1: Write the failing tests**

Add tests:

```rust
    #[test]
    fn palette_cycles_and_applies() {
        let mut state = AppState::from_config(&cfg());
        assert_eq!(state.palette, Palette::Natural);
        handle_key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE), &mut state);
        assert_eq!(state.palette, Palette::Amber);
        handle_key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE), &mut state);
        assert_eq!(state.palette, Palette::Green);
        handle_key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE), &mut state);
        assert_eq!(state.palette, Palette::Thermal);
    }

    #[test]
    fn apply_palette_transforms_colors() {
        let (r, g, b) = apply_palette(100, 150, 200, Palette::Natural);
        assert_eq!((r, g, b), (100, 150, 200));
        let (r, g, b) = apply_palette(100, 150, 200, Palette::Green);
        assert_eq!(r, 0);
        assert_eq!(b, 0);
        assert!(g > 0);
    }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo test palette -- --nocapture`
Expected: FAIL (missing Palette/apply_palette/field).

- [ ] **Step 3: Write minimal implementation**

Add in `src/app.rs`:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Palette {
    Natural,
    Amber,
    Green,
    Thermal,
}

impl Palette {
    fn next(self) -> Self {
        match self {
            Self::Natural => Self::Amber,
            Self::Amber => Self::Green,
            Self::Green => Self::Thermal,
            Self::Thermal => Self::Natural,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Natural => "natural",
            Self::Amber => "amber",
            Self::Green => "green",
            Self::Thermal => "thermal",
        }
    }
}

fn apply_palette(r: u8, g: u8, b: u8, palette: Palette) -> (u8, u8, u8) {
    let lum = ((77u16 * r as u16 + 150u16 * g as u16 + 29u16 * b as u16) >> 8) as u8;
    match palette {
        Palette::Natural => (r, g, b),
        Palette::Amber => {
            let rr = ((lum as u16 * 255) / 255) as u8;
            let gg = ((lum as u16 * 180) / 255) as u8;
            let bb = ((lum as u16 * 60) / 255) as u8;
            (rr, gg, bb)
        }
        Palette::Green => (0, lum, 0),
        Palette::Thermal => {
            // 0..255 -> blue-cyan-green-yellow-red-white
            let t = lum as f32 / 255.0;
            let (rf, gf, bf) = if t < 0.25 {
                (0.0, t * 4.0, 1.0)
            } else if t < 0.5 {
                (0.0, 1.0, 1.0 - (t - 0.25) * 4.0)
            } else if t < 0.75 {
                ((t - 0.5) * 4.0, 1.0, 0.0)
            } else {
                (1.0, 1.0 - (t - 0.75) * 4.0, 0.0)
            };
            ((rf * 255.0) as u8, (gf * 255.0) as u8, (bf * 255.0) as u8)
        }
    }
}
```

Add field to `AppState`:

```rust
    palette: Palette,
```

Initialize in `from_config` struct literal:

```rust
            palette: Palette::Natural,
```

Apply in preset mapping (add line in each preset branch, or set after match):
- Natural => `state.palette = Palette::Natural;`
- Night => `state.palette = Palette::Green;`
- Vivid => `state.palette = Palette::Natural;`
- Art => `state.palette = Palette::Thermal;`

Add key handling in `handle_key`:

```rust
        KeyCode::Char('k') => {
            state.palette = state.palette.next();
            true
        }
```

Add palette to status line (after `ps:{}` or near it):

```rust
        " ... ps:{} pal:{}{}{} ...",
        ...
        state.preset.label(),
        state.palette.label(),
        paused,
        notice_text,
```

(Keep existing fields; insert `pal:{}`.)

Add key to help line 2:

```rust
            "\r\n\x1b[2m      [ ] brightness  , . contrast  a auto-contrast  g/G gamma  e/E edge  s shot  k palette  r reset  h hide\x1b[0m\x1b[K";
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo test palette -- --nocapture`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
cd /home/deb/Projects/acli_zerkalo
git add src/app.rs
git commit -m "feat: add color palettes and k toggle"
```

### Task 3: Apply palette to rendered frame

**Files:**
- Modify: `src/app.rs`
- Test: `src/app.rs`

- [ ] **Step 1: Write the failing test**

```rust
    #[test]
    fn palette_changes_render_output_color() {
        let mut frame = Frame::new(1, 1, vec![0, 120, 0]);
        let mut state = AppState::from_config(&cfg());
        state.mode = RenderMode::Ascii;
        state.palette = Palette::Green;
        let out = render_frame(&frame, 10, 5, &state);
        assert!(out.contains("38;2;0;"));
    }
```

(Adjust assertion to be stable: green palette zeroes R/B; check contains `\x1b[38;2;0;` is enough.)

- [ ] **Step 2: Run test to verify it fails**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo test palette_changes_render_output_color -- --nocapture`
Expected: FAIL (palette not applied to pixels).

- [ ] **Step 3: Write minimal implementation**

In `render_frame_into`, after gamma/auto-contrast and before dispatch:

```rust
    if state.color && state.palette != Palette::Natural {
        apply_palette_to_frame(resized_buf, state.palette);
    }
```

Add helper in `src/app.rs`:

```rust
fn apply_palette_to_frame(frame: &mut Frame, palette: Palette) {
    let mut i = 0usize;
    while i + 2 < frame.rgb.len() {
        let (r, g, b) = apply_palette(frame.rgb[i], frame.rgb[i + 1], frame.rgb[i + 2], palette);
        frame.rgb[i] = r;
        frame.rgb[i + 1] = g;
        frame.rgb[i + 2] = b;
        i += 3;
    }
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo test palette -- --nocapture`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
cd /home/deb/Projects/acli_zerkalo
git add src/app.rs
git commit -m "feat: apply selected palette to color rendering"
```

### Task 4: Add sextant renderer

**Files:**
- Modify: `src/render.rs`
- Test: `src/render.rs`

- [ ] **Step 1: Write the failing tests**

```rust
    #[test]
    fn sextant_renders_full_block() {
        let frame = Frame::new(2, 3, vec![255; 2 * 3 * 3]);
        let out = render_sextant(&frame, false);
        let first = out.split("\x1b[K").next().unwrap();
        assert_eq!(first.chars().count(), 1);
        // full 2x3 mask = all bits set => U+1FB3F in sextant block set; use char check by mask result
        assert_eq!(first.chars().next().unwrap(), sextant_char(0b11_1111));
    }

    #[test]
    fn sextant_renders_empty_as_space() {
        let frame = Frame::new(2, 3, vec![0; 2 * 3 * 3]);
        let out = render_sextant(&frame, false);
        let first = out.split("\x1b[K").next().unwrap();
        assert_eq!(first, " ");
    }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo test sextant -- --nocapture`
Expected: FAIL (missing function).

- [ ] **Step 3: Write minimal implementation**

Add to `src/render.rs`:

```rust
fn sextant_char(mask: u8) -> char {
    // Bits: (x=0,y=0)=bit0, (x=1,y=0)=bit1, (x=0,y=1)=bit2, (x=1,y=1)=bit3, (x=0,y=2)=bit4, (x=1,y=2)=bit5
    // Unicode sextant block symbols: U+1FB00..U+1FB3B map masks 1..63 except some; use a lookup table.
    // Table indexed by mask 0..63.
    const TABLE: [char; 64] = [
        ' ',      '🬀', '🬁', '🬂', '🬃', '🬄', '🬅', '🬆',
        '🬇', '🬈', '🬉', '🬊', '🬋', '🬌', '🬍', '🬎',
        '🬏', '🬐', '🬑', '🬒', '🬓', '▌', '🬔', '🬕',
        '🬖', '🬗', '🬘', '🬙', '🬚', '🬛', '🬜', '🬝',
        '🬞', '🬟', '🬠', '🬡', '🬢', '🬣', '🬤', '🬥',
        '🬦', '🬧', '▐', '🬨', '🬩', '🬪', '🬫', '🬬',
        '🬭', '🬮', '🬯', '🬰', '🬱', '🬲', '🬳', '🬴',
        '🬵', '🬶', '🬷', '🬸', '🬹', '🬺', '🬻', '█',
    ];
    TABLE[(mask & 0x3f) as usize]
}

#[allow(dead_code)]
pub fn render_sextant(frame: &Frame, color: bool) -> String {
    let mut out = Vec::with_capacity(frame.width as usize * frame.height as usize * 12);
    render_sextant_into(frame, color, &mut out);
    String::from_utf8(out).expect("sextant output should be valid UTF-8")
}

pub fn render_sextant_into(frame: &Frame, color: bool, out: &mut Vec<u8>) {
    out.clear();
    let cols = frame.width.div_ceil(2);
    let rows = frame.height.div_ceil(3);
    out.reserve((cols as usize) * (rows as usize) * 20);
    for cy in 0..rows {
        for cx in 0..cols {
            let mut mask = 0u8;
            let mut r_sum = 0u32;
            let mut g_sum = 0u32;
            let mut b_sum = 0u32;
            let mut count = 0u32;
            let mut avg_l = 0u32;
            let coords = [(0u32, 0u32, 1u8), (1, 0, 2u8), (0, 1, 4u8), (1, 1, 8u8), (0, 2, 16u8), (1, 2, 32u8)];
            for (dx, dy, _) in coords {
                let x = cx * 2 + dx;
                let y = cy * 3 + dy;
                if x < frame.width && y < frame.height {
                    let (r, g, b) = frame.get_pixel(x, y);
                    avg_l += luma(r, g, b) as u32;
                    r_sum += r as u32;
                    g_sum += g as u32;
                    b_sum += b as u32;
                    count += 1;
                }
            }
            let t = if count > 0 { (avg_l / count).clamp(64, 220) as u8 } else { 128 };
            let mut fg_r = 0u32; let mut fg_g = 0u32; let mut fg_b = 0u32; let mut fg_n = 0u32;
            let mut bg_r = 0u32; let mut bg_g = 0u32; let mut bg_b = 0u32; let mut bg_n = 0u32;
            for (dx, dy, bit) in coords {
                let x = cx * 2 + dx;
                let y = cy * 3 + dy;
                let (r, g, b) = if x < frame.width && y < frame.height {
                    frame.get_pixel(x, y)
                } else {
                    (0, 0, 0)
                };
                if luma(r, g, b) >= t {
                    mask |= bit;
                    fg_r += r as u32; fg_g += g as u32; fg_b += b as u32; fg_n += 1;
                } else {
                    bg_r += r as u32; bg_g += g as u32; bg_b += b as u32; bg_n += 1;
                }
            }
            let ch = sextant_char(mask);
            if color {
                let (fr, fg, fb) = if fg_n > 0 { ((fg_r / fg_n) as u8, (fg_g / fg_n) as u8, (fg_b / fg_n) as u8) } else { ((r_sum.max(1) / count.max(1)) as u8, (g_sum.max(1) / count.max(1)) as u8, (b_sum.max(1) / count.max(1)) as u8) };
                let (br, bg, bb) = if bg_n > 0 { ((bg_r / bg_n) as u8, (bg_g / bg_n) as u8, (bg_b / bg_n) as u8) } else { (0, 0, 0) };
                push_fg_bg(out, fr, fg, fb, br, bg, bb);
            }
            push_utf8(out, ch);
        }
        if color {
            out.extend_from_slice(b"\x1b[0m\x1b[K\r\n");
        } else {
            out.extend_from_slice(b"\x1b[K\r\n");
        }
    }
    if color {
        out.extend_from_slice(b"\x1b[0m");
    }
}
```

NOTE: the sextant table above is illustrative; during implementation verify exact Unicode code points map to the intended bitmasks. The test must assert by using `sextant_char(mask)` helper (public in tests via `super::*`/`pub(super)` or `#[cfg(test)] use`) rather than hardcoding glyph literal if uncertain. If glyph mapping is hard to verify, implement table by generating from known sextant layout: use Unicode Symbols for Legacy Computing block order. Simpler safe alternative: define `sextant_char` with explicit match for 0 and 63 and a complete 64-entry table; add test that empty->space and full->`█` (U+2588) or the table's full entry.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo test sextant -- --nocapture`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
cd /home/deb/Projects/acli_zerkalo
git add src/render.rs
git commit -m "feat: add sextant renderer"
```

### Task 5: Add stipple renderer

**Files:**
- Modify: `src/render.rs`
- Test: `src/render.rs`

- [ ] **Step 1: Write the failing test**

```rust
    #[test]
    fn stipple_renders_expected_dimensions() {
        let frame = Frame::new(4, 2, vec![128; 4 * 2 * 3]);
        let out = render_stipple(&frame, false);
        let lines: Vec<&str> = out.split("\x1b[K\r\n").filter(|l| !l.is_empty()).collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].chars().count(), 4);
    }
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo test stipple -- --nocapture`
Expected: FAIL.

- [ ] **Step 3: Write minimal implementation**

Add to `src/render.rs`:

```rust
#[allow(dead_code)]
pub fn render_stipple(frame: &Frame, color: bool) -> String {
    let mut out = Vec::with_capacity(frame.width as usize * frame.height as usize * 12);
    render_stipple_into(frame, color, &mut out);
    String::from_utf8(out).expect("stipple output should be valid UTF-8")
}

pub fn render_stipple_into(frame: &Frame, color: bool, out: &mut Vec<u8>) {
    const BAYER4: [[u8; 4]; 4] = [
        [0, 8, 2, 10],
        [12, 4, 14, 6],
        [3, 11, 1, 9],
        [15, 7, 13, 5],
    ];
    out.clear();
    out.reserve((frame.width as usize) * (frame.height as usize) * 8);
    let mut last_rgb: u32 = u32::MAX;
    let levels = (ASCII_RAMP.len() - 1) as i32;
    for y in 0..frame.height {
        for x in 0..frame.width {
            let (r, g, b) = frame.get_pixel(x, y);
            let lum = luma(r, g, b) as i32;
            let threshold = BAYER4[(y % 4) as usize][(x % 4) as usize] as i32; // 0..15
            // spread threshold around center: -8..+7 over 255 scale
            let dithered = (lum + (threshold - 8) * 4).clamp(0, 255);
            let idx = (dithered * levels / 255).clamp(0, levels) as usize;
            let ch = ASCII_RAMP[idx];
            if color {
                let rgb = ((r as u32) << 16) | ((g as u32) << 8) | b as u32;
                if rgb != last_rgb {
                    push_fg(out, r, g, b);
                    last_rgb = rgb;
                }
            }
            out.push(ch);
        }
        if color {
            out.extend_from_slice(b"\x1b[0m\x1b[K\r\n");
            last_rgb = u32::MAX;
        } else {
            out.extend_from_slice(b"\x1b[K\r\n");
        }
    }
    if color {
        out.extend_from_slice(b"\x1b[0m");
    }
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo test stipple -- --nocapture`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
cd /home/deb/Projects/acli_zerkalo
git add src/render.rs
git commit -m "feat: add stipple renderer"
```

### Task 6: Add neon renderer

**Files:**
- Modify: `src/render.rs`
- Test: `src/render.rs`

- [ ] **Step 1: Write the failing test**

```rust
    #[test]
    fn neon_renders_expected_dimensions() {
        let frame = Frame::new(4, 2, vec![100; 4 * 2 * 3]);
        let out = render_neon(&frame, false, 1.0);
        let lines: Vec<&str> = out.split("\x1b[K\r\n").filter(|l| !l.is_empty()).collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].chars().count(), 4);
    }
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo test neon -- --nocapture`
Expected: FAIL.

- [ ] **Step 3: Write minimal implementation**

Add to `src/render.rs`:

```rust
#[allow(dead_code)]
pub fn render_neon(frame: &Frame, color: bool, edge_sensitivity: f32) -> String {
    let mut out = Vec::with_capacity(frame.width as usize * frame.height as usize * 12);
    render_neon_into(frame, color, edge_sensitivity, &mut out);
    String::from_utf8(out).expect("neon output should be valid UTF-8")
}

pub fn render_neon_into(frame: &Frame, color: bool, edge_sensitivity: f32, out: &mut Vec<u8>) {
    out.clear();
    out.reserve(frame.width as usize * frame.height as usize * 12);
    let mut last_rgb: u32 = u32::MAX;
    for y in 0..frame.height as i32 {
        for x in 0..frame.width as i32 {
            let (r, g, b) = frame.get_pixel(x as u32, y as u32);
            let base_l = (luma(r, g, b) as f32 * 0.25) as u8;
            let p00 = luma_at(frame, x - 1, y - 1);
            let p10 = luma_at(frame, x, y - 1);
            let p20 = luma_at(frame, x + 1, y - 1);
            let p01 = luma_at(frame, x - 1, y);
            let p21 = luma_at(frame, x + 1, y);
            let p02 = luma_at(frame, x - 1, y + 1);
            let p12 = luma_at(frame, x, y + 1);
            let p22 = luma_at(frame, x + 1, y + 1);
            let gx = -p00 - 2 * p01 - p02 + p20 + 2 * p21 + p22;
            let gy = -p00 - 2 * p10 - p20 + p02 + 2 * p12 + p22;
            let mag = (((gx.abs() + gy.abs()) as f32 * edge_sensitivity) as u32).min(255) as u8;
            // neon: dark base + glowing edge
            let base_idx = ((base_l as usize) * (ASCII_RAMP.len() - 1)) / 255;
            let edge_idx = ((mag as usize) * (ASCII_RAMP.len() - 1)) / 255;
            let use_edge = mag > 40;
            let ch = if use_edge { ASCII_RAMP[edge_idx] } else { ASCII_RAMP[base_idx] };
            if color {
                let (nr, ng, nb) = if use_edge {
                    // glow: boost edge by original color, clamp
                    let boost = 80u16 + mag as u16;
                    (
                        ((r as u16 * boost) / 180).min(255) as u8,
                        ((g as u16 * boost) / 180).min(255) as u8,
                        ((b as u16 * boost) / 180).min(255) as u8,
                    )
                } else {
                    ((r as u16 / 5) as u8, (g as u16 / 5) as u8, (b as u16 / 5) as u8)
                };
                let rgb = ((nr as u32) << 16) | ((ng as u32) << 8) | nb as u32;
                if rgb != last_rgb {
                    push_fg(out, nr, ng, nb);
                    last_rgb = rgb;
                }
            }
            out.push(ch);
        }
        if color {
            out.extend_from_slice(b"\x1b[0m\x1b[K\r\n");
            last_rgb = u32::MAX;
        } else {
            out.extend_from_slice(b"\x1b[K\r\n");
        }
    }
    if color {
        out.extend_from_slice(b"\x1b[0m");
    }
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo test neon -- --nocapture`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
cd /home/deb/Projects/acli_zerkalo
git add src/render.rs
git commit -m "feat: add neon renderer"
```

### Task 7: Wire modes into app, docs, and verify

**Files:**
- Modify: `src/app.rs`
- Modify: `README.md`
- Test: `src/app.rs`, `src/config.rs`, full suite

- [ ] **Step 1: Write/update failing tests**

Update app test `render_frame_returns_non_empty_status` is not mode-specific except "blocks"; add:

```rust
    #[test]
    fn render_frame_supports_new_modes() {
        let frame = Frame::new(4, 6, vec![128; 4 * 6 * 3]);
        for mode in [RenderMode::Sextant, RenderMode::Stipple, RenderMode::Neon] {
            let mut state = AppState::from_config(&cfg());
            state.mode = mode;
            let out = render_frame(&frame, 40, 20, &state);
            assert!(out.contains(mode.as_str()), "status should contain mode {}", mode.as_str());
            assert!(out.contains("quit"));
        }
    }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo test render_frame_supports_new_modes -- --nocapture`
Expected: FAIL until dispatch/sizing/imports updated.

- [ ] **Step 3: Write minimal implementation**

In `src/app.rs` imports add:

```rust
use crate::render::{
    render_ascii_into, render_blocks_into, render_braille_into, render_dither_into,
    render_edge_into, render_neon_into, render_quadrant_into, render_sextant_into,
    render_shade_into, render_stipple_into,
};
```

In `render_frame_into` grid sizing match:

```rust
        RenderMode::Ascii | RenderMode::Shade | RenderMode::Edge | RenderMode::Dither | RenderMode::Stipple | RenderMode::Neon => {
            let (gw, gh) = fit_to_terminal(frame.width, frame.height, cols, draw_rows, 2.0);
            (gw, gh, gw, gh)
        }
```

Add sextant case:

```rust
        RenderMode::Sextant => {
            let (gw, gh) = fit_to_terminal(frame.width, frame.height, cols, draw_rows, 2.0);
            (gw, gh, gw * 2, gh * 3)
        }
```

In the second match (scale recalculation) include same groupings:

```rust
            RenderMode::Ascii | RenderMode::Shade | RenderMode::Edge | RenderMode::Dither | RenderMode::Stipple | RenderMode::Neon => {
                pixel_w = grid_w;
                pixel_h = grid_h;
            }
            RenderMode::Sextant => {
                pixel_w = (grid_w * 2).max(1);
                pixel_h = (grid_h * 3).max(1);
            }
```

Dispatch:

```rust
        RenderMode::Sextant => render_sextant_into(resized_buf, state.color, out),
        RenderMode::Stipple => render_stipple_into(resized_buf, state.color, out),
        RenderMode::Neon => render_neon_into(resized_buf, state.color, state.edge_sensitivity, out),
```

Update README (`README.md`): add `sextant|stipple|neon` to mode list/CLI help examples, and add `k` palette key.

Example README lines to update:
- options line: include `--mode blocks|ascii|braille|shade|edge|dither|quadrant|sextant|stipple|neon`
- keys: add `- `k` — cycle color palette (natural/amber/green/thermal)`

- [ ] **Step 4: Run tests to verify they pass**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo test -- --nocapture`
Expected: PASS.

- [ ] **Step 5: Full verification**

Run:
```bash
cd /home/deb/Projects/acli_zerkalo
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test -- --nocapture
cargo build --release
```
Expected: all exit 0, tests PASS.

- [ ] **Step 6: Commit**

```bash
cd /home/deb/Projects/acli_zerkalo
git add src/app.rs README.md
git commit -m "feat: wire new visual modes, palettes, and docs"
```

## Self-Review

- Spec coverage: new modes (sextant/stipple/neon) — Tasks 1,4,5,6,7. Palette modes Natural/Amber/Green/Thermal + `k` key + status — Tasks 2,3,7. Preset palette mapping — Task 2. Existing controls intact — no removals. No heavy deps — only std math. Tests/verification — every task + Task 7.
- Placeholders: none (`TBD/TODO` absent; code blocks included).
- Type consistency: `render_neon_into(frame, color, edge_sensitivity, out)` matches neon call in Task 7 and wrapper in Task 6; `render_sextant_into/stipple_into(frame,color,out)` match dispatch; `apply_palette(r,g,b,palette)->(u8,u8,u8)` and `apply_palette_to_frame(&mut Frame, Palette)` defined in Tasks 2/3.
- Notes for implementer: confirm sextant Unicode glyphs render as single-cell in target terminal; if any glyph is missing, keep table but document fallback (tests use `sextant_char`).
