# acli-zerkalo Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Построить Linux/Rust CLI-приложение `acli-zerkalo`, которое показывает live-видео с V4L2-камеры в терминале в виде детального ASCII/blocks/braille-арта с зеркалированием по умолчанию.

**Architecture:** Нативный Rust: поток захвата читает кадры из `/dev/video*` через `v4l` и публикует последний `Frame` в `Arc<Mutex<Option<Frame>>>`. Главный цикл на `crossterm` обрабатывает клавиши/resize, масштабирует кадр под терминал, рендерит выбранным режимом (blocks/ascii/braille) в ANSI-буфер и выводит одним `write_all + flush`. Чистая логика (конверсия, масштабирование, flip, рендер символов) вынесена в тестируемые функции.

**Tech Stack:** Rust (edition 2021), `v4l`, `image` (jpeg decode), `crossterm`, `anyhow`.

---

## File Map

- Create: `Cargo.toml` — зависимости и метаданные бинаря.
- Create: `src/main.rs` — точка входа, CLI-парсинг, запуск app.
- Create: `src/config.rs` — `RenderMode`, `Config`, парсинг аргументов.
- Create: `src/frame.rs` — `Frame`, luma, resize, horizontal flip.
- Create: `src/render.rs` — рендер в ANSI (blocks/ascii/braille).
- Create: `src/capture.rs` — V4L2 захват, YUYV->RGB, decode MJPEG, capture thread.
- Create: `src/app.rs` — terminal guard, event loop, runtime state, wiring.
- Create: `docs/superpowers/specs/2026-12-06-acli-zerkalo-design.md` — уже есть (спека).

Все тесты — inline `#[cfg(test)] mod tests` внутри модулей (без реальной камеры).

### Task 1: Scaffold проекта и конфиг CLI

**Files:**
- Create: `Cargo.toml`
- Create: `src/main.rs`
- Create: `src/config.rs`

- [ ] **Step 1: Инициализировать Cargo-проект (если не инициализирован)**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo init --name acli-zerkalo --vcs none`
Expected: создан `Cargo.toml` и `src/main.rs` (или сообщение что уже существует).

- [ ] **Step 2: Записать `Cargo.toml`**

```toml
[package]
name = "acli-zerkalo"
version = "0.1.0"
edition = "2021"

[dependencies]
anyhow = "1"
crossterm = "0.28"
image = { version = "0.25", default-features = false, features = ["jpeg"] }
v4l = "0.14"
```

- [ ] **Step 3: Создать `src/config.rs` с типами и парсером аргументов**

```rust
use anyhow::{bail, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderMode {
    Blocks,
    Ascii,
    Braille,
}

impl RenderMode {
    pub fn next(self) -> Self {
        match self {
            Self::Blocks => Self::Ascii,
            Self::Ascii => Self::Braille,
            Self::Braille => Self::Blocks,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Blocks => "blocks",
            Self::Ascii => "ascii",
            Self::Braille => "braille",
        }
    }
}

impl std::str::FromStr for RenderMode {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        match s.to_lowercase().as_str() {
            "blocks" | "block" => Ok(Self::Blocks),
            "ascii" => Ok(Self::Ascii),
            "braille" => Ok(Self::Braille),
            _ => bail!("unknown mode '{s}' (expected: blocks|ascii|braille)"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub device: String,
    pub fps: u8,
    pub mode: RenderMode,
    pub color: bool,
    pub mirror: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            device: "/dev/video0".to_string(),
            fps: 30,
            mode: RenderMode::Blocks,
            color: true,
            mirror: true,
        }
    }
}

impl Config {
    pub fn parse<I, S>(args: I) -> Result<Self>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut cfg = Self::default();
        let mut it = args.into_iter();
        // skip program name if present
        let _ = it.next();
        while let Some(arg) = it.next() {
            let arg = arg.as_ref();
            match arg {
                "--help" | "-h" => {
                    print_help();
                    std::process::exit(0);
                }
                "--version" | "-V" => {
                    println!("acli-zerkalo {}", env!("CARGO_PKG_VERSION"));
                    std::process::exit(0);
                }
                "--device" => {
                    let value = it.next().ok_or_else(|| anyhow::anyhow!("--device requires a value"))?;
                    cfg.device = value.as_ref().to_string();
                }
                "--fps" => {
                    let value = it.next().ok_or_else(|| anyhow::anyhow!("--fps requires a value"))?;
                    let fps: u8 = value.as_ref().parse().map_err(|_| anyhow::anyhow!("--fps must be a number 1..60"))?;
                    if !(1..=60).contains(&fps) {
                        bail!("--fps must be in range 1..60");
                    }
                    cfg.fps = fps;
                }
                "--mode" => {
                    let value = it.next().ok_or_else(|| anyhow::anyhow!("--mode requires a value"))?;
                    cfg.mode = value.as_ref().parse()?;
                }
                "--no-color" => cfg.color = false,
                "--no-mirror" => cfg.mirror = false,
                other => bail!("unknown argument: {other}"),
            }
        }
        Ok(cfg)
    }
}

pub fn print_help() {
    println!("acli-zerkalo - terminal camera mirror (ASCII/blocks/braille)");
    println!();
    println!("USAGE:");
    println!("  acli-zerkalo [--device /dev/video0] [--fps 30] [--mode blocks|ascii|braille] [--no-color] [--no-mirror]");
    println!();
    println!("OPTIONS:");
    println!("  --device <path>   Camera device (default: /dev/video0)");
    println!("  --fps <n>         FPS cap, 1..60 (default: 30)");
    println!("  --mode <mode>     blocks | ascii | braille (default: blocks)");
    println!("  --no-color        Disable truecolor output");
    println!("  --no-mirror       Disable horizontal mirror");
    println!("  -h, --help        Show this help");
    println!("  -V, --version     Show version");
    println!();
    println!("KEYS: q/Esc quit | m mode | c color | f flip mirror | +/- fps");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_expected() {
        let cfg = Config::default();
        assert_eq!(cfg.device, "/dev/video0");
        assert_eq!(cfg.fps, 30);
        assert_eq!(cfg.mode, RenderMode::Blocks);
        assert!(cfg.color);
        assert!(cfg.mirror);
    }

    #[test]
    fn parse_custom_args() {
        let cfg = Config::parse(["acli-zerkalo", "--device", "/dev/video2", "--fps", "15", "--mode", "ascii", "--no-color", "--no-mirror"]).unwrap();
        assert_eq!(cfg.device, "/dev/video2");
        assert_eq!(cfg.fps, 15);
        assert_eq!(cfg.mode, RenderMode::Ascii);
        assert!(!cfg.color);
        assert!(!cfg.mirror);
    }

    #[test]
    fn parse_rejects_bad_fps() {
        let err = Config::parse(["acli-zerkalo", "--fps", "0"]).unwrap_err().to_string();
        assert!(err.contains("1..60"));
    }

    #[test]
    fn parse_rejects_unknown_mode() {
        let err = Config::parse(["acli-zerkalo", "--mode", "nope"]).unwrap_err().to_string();
        assert!(err.contains("unknown mode"));
    }

    #[test]
    fn mode_cycles() {
        assert_eq!(RenderMode::Blocks.next(), RenderMode::Ascii);
        assert_eq!(RenderMode::Ascii.next(), RenderMode::Braille);
        assert_eq!(RenderMode::Braille.next(), RenderMode::Blocks);
    }
}
```

- [ ] **Step 4: Создать минимальный `src/main.rs`**

```rust
mod config;

use anyhow::Result;
use config::Config;

fn main() -> Result<()> {
    let cfg = Config::parse(std::env::args())?;
    println!("acli-zerkalo starting with: device={} fps={} mode={} color={} mirror={}",
        cfg.device, cfg.fps, cfg.mode.as_str(), cfg.color, cfg.mirror);
    Ok(())
}
```

- [ ] **Step 5: Запустить тесты конфига**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo test config -- --nocapture`
Expected: `4 passed; 0 failed` (тесты модуля config).

- [ ] **Step 6: Быстрая проверка сборки/линта**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo fmt --all --check && cargo clippy --all-targets -- -D warnings && cargo build`
Expected: все команды завершаются кодом 0.

- [ ] **Step 7: Commit**

```bash
cd /home/deb/Projects/acli_zerkalo
git add Cargo.toml Cargo.lock src/main.rs src/config.rs
git commit -m "feat: scaffold project and CLI config"
```

### Task 2: Frame и операции изображения (flip, resize, luma)

**Files:**
- Create: `src/frame.rs`
- Modify: `src/main.rs`

- [ ] **Step 1: Написать тесты для frame-операций**

Создать `src/frame.rs`:

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>, // len = width * height * 3
}

impl Frame {
    pub fn new(width: u32, height: u32, rgb: Vec<u8>) -> Self {
        assert_eq!(rgb.len(), (width * height * 3) as usize);
        Self { width, height, rgb }
    }

    pub fn get_pixel(&self, x: u32, y: u32) -> (u8, u8, u8) {
        let idx = ((y * self.width + x) * 3) as usize;
        (self.rgb[idx], self.rgb[idx + 1], self.rgb[idx + 2])
    }
}

pub fn luma(r: u8, g: u8, b: u8) -> u8 {
    // Rec. 601 approximation
    ((77u16 * r as u16 + 150u16 * g as u16 + 29u16 * b as u16) >> 8) as u8
}

pub fn flip_horizontal(frame: &Frame) -> Frame {
    let mut out = vec![0u8; frame.rgb.len()];
    let w = frame.width as usize;
    let h = frame.height as usize;
    for y in 0..h {
        for x in 0..w {
            let src = (y * w + x) * 3;
            let dst = (y * w + (w - 1 - x)) * 3;
            out[dst..dst + 3].copy_from_slice(&frame.rgb[src..src + 3]);
        }
    }
    Frame::new(frame.width, frame.height, out)
}

/// Resize using nearest-neighbor to exact target size.
pub fn resize_nearest(frame: &Frame, target_w: u32, target_h: u32) -> Frame {
    assert!(target_w > 0 && target_h > 0);
    let mut out = vec![0u8; (target_w * target_h * 3) as usize];
    for ty in 0..target_h {
        let sy = ((ty as u64 * frame.height as u64) / target_h as u64) as u32;
        for tx in 0..target_w {
            let sx = ((tx as u64 * frame.width as u64) / target_w as u64) as u32;
            let src = ((sy * frame.width + sx) * 3) as usize;
            let dst = ((ty * target_w + tx) * 3) as usize;
            out[dst..dst + 3].copy_from_slice(&frame.rgb[src..src + 3]);
        }
    }
    Frame::new(target_w, target_h, out)
}

/// Compute target grid size in terminal cells for the given mode.
/// `cell_aspect` is how many vertical pixel units one cell represents:
/// blocks mode uses 2 vertical pixels per cell (cell_aspect = 2.0),
/// ascii uses 1 but characters are ~2x tall so we compensate with char_aspect.
pub fn fit_to_terminal(
    src_w: u32,
    src_h: u32,
    term_cols: u32,
    term_rows: u32,
    cell_aspect: f32,
) -> (u32, u32) {
    let term_cols = term_cols.max(1);
    let term_rows = term_rows.max(1);
    let src_w = src_w.max(1) as f32;
    let src_h = src_h.max(1) as f32;
    let max_w = term_cols as f32;
    let max_h = term_rows as f32 * cell_aspect;
    let scale = (max_w / src_w).min(max_h / src_h).max(0.01);
    let out_w = ((src_w * scale).round() as u32).clamp(1, term_cols);
    let out_h_cells = ((src_h * scale / cell_aspect).round() as u32).clamp(1, term_rows);
    (out_w.max(1), out_h_cells.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame_2x2() -> Frame {
        // (0,0)=red (1,0)=green (0,1)=blue (1,1)=white
        Frame::new(2, 2, vec![
            255, 0, 0,   0, 255, 0,
            0, 0, 255,   255, 255, 255,
        ])
    }

    #[test]
    fn luma_basic() {
        assert_eq!(luma(0, 0, 0), 0);
        assert_eq!(luma(255, 255, 255), 254);
        assert!(luma(255, 0, 0) < luma(0, 255, 0));
    }

    #[test]
    fn flip_horizontal_swaps_columns() {
        let f = frame_2x2();
        let flipped = flip_horizontal(&f);
        assert_eq!(flipped.get_pixel(0, 0), (0, 255, 0));
        assert_eq!(flipped.get_pixel(1, 0), (255, 0, 0));
        assert_eq!(flipped.get_pixel(0, 1), (255, 255, 255));
        assert_eq!(flipped.get_pixel(1, 1), (0, 0, 255));
    }

    #[test]
    fn resize_nearest_same_size() {
        let f = frame_2x2();
        let out = resize_nearest(&f, 2, 2);
        assert_eq!(out, f);
    }

    #[test]
    fn resize_nearest_scales_up() {
        let f = Frame::new(1, 1, vec![10, 20, 30]);
        let out = resize_nearest(&f, 3, 2);
        assert_eq!(out.width, 3);
        assert_eq!(out.height, 2);
        assert!(out.rgb.chunks(3).all(|p| p == [10, 20, 30]));
    }

    #[test]
    fn fit_to_terminal_preserves_aspect_for_blocks() {
        // 100x100 source, 80 cols x 40 rows terminal, blocks use 2 vertical pixels per cell
        let (w, h) = fit_to_terminal(100, 100, 80, 40, 2.0);
        assert!(w <= 80);
        assert!(h <= 40);
        // aspect: w / (h*2) should be close to 1.0
        let ratio = w as f32 / (h as f32 * 2.0);
        assert!((ratio - 1.0).abs() < 0.15, "ratio {ratio}");
    }

    #[test]
    fn fit_to_terminal_small_terminal() {
        let (w, h) = fit_to_terminal(640, 480, 10, 5, 2.0);
        assert!(w >= 1 && w <= 10);
        assert!(h >= 1 && h <= 5);
    }
}
```

- [ ] **Step 2: Подключить модуль в `src/main.rs`**

Заменить `src/main.rs` на:

```rust
mod config;
mod frame;

use anyhow::Result;
use config::Config;

fn main() -> Result<()> {
    let cfg = Config::parse(std::env::args())?;
    println!("acli-zerkalo starting with: device={} fps={} mode={} color={} mirror={}",
        cfg.device, cfg.fps, cfg.mode.as_str(), cfg.color, cfg.mirror);
    Ok(())
}
```

- [ ] **Step 3: Запустить тесты frame**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo test frame -- --nocapture`
Expected: `5 passed; 0 failed`.

- [ ] **Step 4: Проверка fmt/clippy**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo fmt --all && cargo clippy --all-targets -- -D warnings`
Expected: exit 0.

- [ ] **Step 5: Commit**

```bash
cd /home/deb/Projects/acli_zerkalo
git add src/frame.rs src/main.rs
git commit -m "feat: add frame model and image transforms"
```

### Task 3: Рендер ASCII

**Files:**
- Create: `src/render.rs`
- Modify: `src/main.rs`

- [ ] **Step 1: Создать `src/render.rs` с ASCII-рендером и тестами**

```rust
use crate::frame::{luma, Frame};

const ASCII_RAMP: &[u8] = b" .:-=+*#%@";

pub fn render_ascii(frame: &Frame, color: bool) -> String {
    // frame is already resized to target cols x rows
    let mut out = String::with_capacity((frame.width * frame.height * 20) as usize);
    for y in 0..frame.height {
        for x in 0..frame.width {
            let (r, g, b) = frame.get_pixel(x, y);
            let lum = luma(r, g, b) as usize;
            let idx = (lum * (ASCII_RAMP.len() - 1)) / 255;
            let ch = ASCII_RAMP[idx] as char;
            if color {
                out.push_str(&format!("\x1b[38;2;{r};{g};{b}m{ch}"));
            } else {
                out.push(ch);
            }
        }
        if color {
            out.push_str("\x1b[0m");
        }
        if y + 1 < frame.height {
            out.push_str("\r\n");
        }
    }
    if color {
        // ensure reset at end
        out.push_str("\x1b[0m");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_ramp_maps_dark_to_space_and_bright_to_at() {
        let dark = Frame::new(1, 1, vec![0, 0, 0]);
        let bright = Frame::new(1, 1, vec![255, 255, 255]);
        let out_dark = render_ascii(&dark, false);
        let out_bright = render_ascii(&bright, false);
        assert_eq!(out_dark, " ");
        assert_eq!(out_bright, "@");
    }

    #[test]
    fn ascii_render_preserves_dimensions_with_newlines() {
        let frame = Frame::new(2, 2, vec![
            0, 0, 0, 255, 255, 255,
            255, 0, 0, 0, 255, 0,
        ]);
        let out = render_ascii(&frame, false);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].chars().count(), 2);
        assert_eq!(lines[1].chars().count(), 2);
    }

    #[test]
    fn ascii_color_contains_ansi_prefix() {
        let frame = Frame::new(1, 1, vec![10, 20, 30]);
        let out = render_ascii(&frame, true);
        assert!(out.contains("\x1b[38;2;10;20;30m"));
        assert!(out.ends_with("\x1b[0m"));
    }
}
```

- [ ] **Step 2: Подключить модуль в `src/main.rs`**

```rust
mod config;
mod frame;
mod render;

use anyhow::Result;
use config::Config;

fn main() -> Result<()> {
    let cfg = Config::parse(std::env::args())?;
    println!("acli-zerkalo starting with: device={} fps={} mode={} color={} mirror={}",
        cfg.device, cfg.fps, cfg.mode.as_str(), cfg.color, cfg.mirror);
    Ok(())
}
```

- [ ] **Step 3: Запустить тесты рендера**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo test render -- --nocapture`
Expected: `3 passed; 0 failed`.

- [ ] **Step 4: fmt/clippy**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo fmt --all && cargo clippy --all-targets -- -D warnings`
Expected: exit 0.

- [ ] **Step 5: Commit**

```bash
cd /home/deb/Projects/acli_zerkalo
git add src/render.rs src/main.rs
git commit -m "feat: add ascii renderer"
```

### Task 4: Рендер Blocks (half-block, самый детальный)

**Files:**
- Modify: `src/render.rs`

- [ ] **Step 1: Добавить blocks-рендер и тесты в `src/render.rs`**

Добавить в `src/render.rs` ниже `render_ascii`:

```rust
/// Render using upper half-block '▀'.
/// `frame` must be sized to (cols, rows*2) pixels: two vertical pixels per terminal cell.
pub fn render_blocks(frame: &Frame, color: bool) -> String {
    let cols = frame.width;
    let rows = (frame.height + 1) / 2;
    let mut out = String::with_capacity((cols * rows * 40) as usize);
    for row in 0..rows {
        let top_y = row * 2;
        let bot_y = top_y + 1;
        for x in 0..cols {
            let (tr, tg, tb) = frame.get_pixel(x, top_y);
            let (br, bg, bb) = if bot_y < frame.height {
                frame.get_pixel(x, bot_y)
            } else {
                (0, 0, 0)
            };
            if color {
                out.push_str(&format!(
                    "\x1b[38;2;{tr};{tg};{tb}m\x1b[48;2;{br};{bg};{bb}m▀"
                ));
            } else {
                // monochrome: pick char by average luminance of top/bottom
                let top_l = luma(tr, tg, tb);
                let bot_l = luma(br, bg, bb);
                let ch = match (top_l >= 128, bot_l >= 128) {
                    (true, true) => '█',
                    (true, false) => '▀',
                    (false, true) => '▄',
                    (false, false) => ' ',
                };
                out.push(ch);
            }
        }
        if color {
            out.push_str("\x1b[0m");
        }
        if row + 1 < rows {
            out.push_str("\r\n");
        }
    }
    if color {
        out.push_str("\x1b[0m");
    }
    out
}
```

Добавить тесты в `mod tests` внутри `src/render.rs`:

```rust
    #[test]
    fn blocks_two_pixels_become_one_cell() {
        // 1 col x 2 rows pixels -> 1 cell
        let frame = Frame::new(1, 2, vec![255, 0, 0, 0, 0, 255]);
        let out = render_blocks(&frame, true);
        assert!(out.contains("\x1b[38;2;255;0;0m"));
        assert!(out.contains("\x1b[48;2;0;0;255m"));
        assert!(out.contains('▀'));
        assert_eq!(out.lines().count(), 1);
    }

    #[test]
    fn blocks_mono_uses_half_blocks() {
        // top bright, bottom dark -> '▀'
        let frame = Frame::new(1, 2, vec![255, 255, 255, 0, 0, 0]);
        let out = render_blocks(&frame, false);
        assert_eq!(out, "▀");
    }

    #[test]
    fn blocks_mono_full_and_empty() {
        let full = Frame::new(1, 2, vec![255, 255, 255, 255, 255, 255]);
        let empty = Frame::new(1, 2, vec![0, 0, 0, 0, 0, 0]);
        let bottom = Frame::new(1, 2, vec![0, 0, 0, 255, 255, 255]);
        assert_eq!(render_blocks(&full, false), "█");
        assert_eq!(render_blocks(&empty, false), " ");
        assert_eq!(render_blocks(&bottom, false), "▄");
    }
```

- [ ] **Step 2: Запустить тесты**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo test render -- --nocapture`
Expected: `6 passed; 0 failed`.

- [ ] **Step 3: fmt/clippy**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo fmt --all && cargo clippy --all-targets -- -D warnings`
Expected: exit 0.

- [ ] **Step 4: Commit**

```bash
cd /home/deb/Projects/acli_zerkalo
git add src/render.rs
git commit -m "feat: add half-block renderer"
```

### Task 5: Рендер Braille (высокая детализация)

**Files:**
- Modify: `src/render.rs`

- [ ] **Step 1: Добавить braille-рендер и тесты в `src/render.rs`**

Добавить в `src/render.rs`:

```rust
const BRAILLE_BASE: u32 = 0x2800;
const BRAILLE_THRESHOLD: u8 = 128;

/// Map (dx, dy) within a 2x4 braille cell to a bit index.
fn braille_bit(dx: u32, dy: u32) -> u8 {
    match (dx, dy) {
        (0, 0) => 0,
        (0, 1) => 1,
        (0, 2) => 2,
        (0, 3) => 6,
        (1, 0) => 3,
        (1, 1) => 4,
        (1, 2) => 5,
        (1, 3) => 7,
        _ => 0,
    }
}

/// Render using braille characters.
/// `frame` must be sized to (cols*2, rows*4) pixels.
pub fn render_braille(frame: &Frame, color: bool) -> String {
    let cols = frame.width / 2;
    let rows = frame.height / 4;
    let mut out = String::with_capacity((cols * rows * 20) as usize);
    for row in 0..rows {
        for col in 0..cols {
            let mut bits: u8 = 0;
            let mut r_sum: u32 = 0;
            let mut g_sum: u32 = 0;
            let mut b_sum: u32 = 0;
            let mut count: u32 = 0;
            for dy in 0..4 {
                for dx in 0..2 {
                    let x = col * 2 + dx;
                    let y = row * 4 + dy;
                    if x >= frame.width || y >= frame.height {
                        continue;
                    }
                    let (r, g, b) = frame.get_pixel(x, y);
                    r_sum += r as u32;
                    g_sum += g as u32;
                    b_sum += b as u32;
                    count += 1;
                    if luma(r, g, b) >= BRAILLE_THRESHOLD {
                        bits |= 1 << braille_bit(dx, dy);
                    }
                }
            }
            let ch = char::from_u32(BRAILLE_BASE + bits as u32).unwrap_or(' ');
            if color {
                let (r, g, b) = if count > 0 {
                    ((r_sum / count) as u8, (g_sum / count) as u8, (b_sum / count) as u8)
                } else {
                    (255, 255, 255)
                };
                out.push_str(&format!("\x1b[38;2;{r};{g};{b}m{ch}"));
            } else {
                out.push(ch);
            }
        }
        if color {
            out.push_str("\x1b[0m");
        }
        if row + 1 < rows {
            out.push_str("\r\n");
        }
    }
    if color {
        out.push_str("\x1b[0m");
    }
    out
}
```

Добавить тесты в `mod tests` внутри `src/render.rs`:

```rust
    #[test]
    fn braille_bit_mapping() {
        assert_eq!(braille_bit(0, 0), 0);
        assert_eq!(braille_bit(0, 3), 6);
        assert_eq!(braille_bit(1, 0), 3);
        assert_eq!(braille_bit(1, 3), 7);
    }

    #[test]
    fn braille_blank_for_black() {
        let frame = Frame::new(2, 4, vec![0; 2 * 4 * 3]);
        let out = render_braille(&frame, false);
        assert_eq!(out, "\u{2800}");
    }

    #[test]
    fn braille_full_for_white() {
        let frame = Frame::new(2, 4, vec![255; 2 * 4 * 3]);
        let out = render_braille(&frame, false);
        assert_eq!(out, "\u{28FF}");
    }

    #[test]
    fn braille_single_dot_top_left() {
        let mut rgb = vec![0u8; 2 * 4 * 3];
        // (0,0) white
        rgb[0] = 255;
        rgb[1] = 255;
        rgb[2] = 255;
        let frame = Frame::new(2, 4, rgb);
        let out = render_braille(&frame, false);
        assert_eq!(out, "\u{2801}"); // dot 1 only
    }
```

- [ ] **Step 2: Запустить тесты**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo test render -- --nocapture`
Expected: `10 passed; 0 failed`.

- [ ] **Step 3: fmt/clippy**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo fmt --all && cargo clippy --all-targets -- -D warnings`
Expected: exit 0.

- [ ] **Step 4: Commit**

```bash
cd /home/deb/Projects/acli_zerkalo
git add src/render.rs
git commit -m "feat: add braille renderer"
```

### Task 6: Захват камеры (V4L2) + декод кадров

**Files:**
- Create: `src/capture.rs`
- Modify: `src/main.rs`

- [ ] **Step 1: Создать `src/capture.rs`**

```rust
use anyhow::{anyhow, bail, Context, Result};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::frame::Frame;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PixelFormat {
    Mjpeg,
    Yuyv,
}

pub fn yuyv_to_rgb(yuyv: &[u8], width: u32, height: u32) -> Result<Frame> {
    let expected = (width as usize) * (height as usize) * 2;
    if yuyv.len() < expected {
        bail!("YUYV buffer too small: got {}, expected {}", yuyv.len(), expected);
    }
    let mut rgb = vec![0u8; (width as usize) * (height as usize) * 3];
    let pixels = (width as usize) * (height as usize);
    let mut i = 0usize; // pixel index
    let mut j = 0usize; // yuyv index
    while i + 1 < pixels && j + 3 < yuyv.len() {
        let y0 = yuyv[j] as f32;
        let u = yuyv[j + 1] as f32 - 128.0;
        let y1 = yuyv[j + 2] as f32;
        let v = yuyv[j + 3] as f32 - 128.0;

        let (r0, g0, b0) = yuv_to_rgb_pixel(y0, u, v);
        let (r1, g1, b1) = yuv_to_rgb_pixel(y1, u, v);

        let o0 = i * 3;
        let o1 = (i + 1) * 3;
        rgb[o0] = r0;
        rgb[o0 + 1] = g0;
        rgb[o0 + 2] = b0;
        rgb[o1] = r1;
        rgb[o1 + 1] = g1;
        rgb[o1 + 2] = b1;

        i += 2;
        j += 4;
    }
    Ok(Frame::new(width, height, rgb))
}

fn yuv_to_rgb_pixel(y: f32, u: f32, v: f32) -> (u8, u8, u8) {
    let r = y + 1.402 * v;
    let g = y - 0.344136 * u - 0.714136 * v;
    let b = y + 1.772 * u;
    (clamp_u8(r), clamp_u8(g), clamp_u8(b))
}

fn clamp_u8(v: f32) -> u8 {
    if v <= 0.0 {
        0
    } else if v >= 255.0 {
        255
    } else {
        v as u8
    }
}

pub fn decode_mjpeg(bytes: &[u8]) -> Result<Frame> {
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg)
        .context("failed to decode MJPEG frame")?;
    let rgb = img.to_rgb8();
    let (width, height) = rgb.dimensions();
    Ok(Frame::new(width, height, rgb.into_raw()))
}

fn decode_frame(bytes: &[u8], width: u32, height: u32, fmt: PixelFormat) -> Result<Frame> {
    match fmt {
        PixelFormat::Mjpeg => decode_mjpeg(bytes),
        PixelFormat::Yuyv => yuyv_to_rgb(bytes, width, height),
    }
}

/// Start capture thread. Publishes latest frame into `shared`.
/// Returns join handle (thread runs until process exit; on fatal error it stops updating).
pub fn spawn_capture_thread(
    device: String,
    shared: Arc<Mutex<Option<Frame>>>,
    err_slot: Arc<Mutex<Option<String>>>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        if let Err(e) = capture_loop(&device, &shared) {
            let mut slot = err_slot.lock().unwrap_or_else(|p| p.into_inner());
            *slot = Some(format!("{e:#}"));
        }
    })
}

fn capture_loop(device: &str, shared: &Arc<Mutex<Option<Frame>>>) -> Result<()> {
    use v4l::buffer::Type;
    use v4l::io::mmap::Stream;
    use v4l::io::traits::CaptureStream;
    use v4l::video::Capture;
    use v4l::Device;

    let dev = Device::with_path(device)
        .with_context(|| format!("cannot open camera device {device}. Check path and permissions (group 'video')."))?;

    let formats = dev.enum_formats().context("failed to enumerate camera formats")?;
    let chosen = choose_format(&formats)?;

    let mut fmt = dev.format().context("failed to read current format")?;
    fmt.width = if fmt.width == 0 { 640 } else { fmt.width };
    fmt.height = if fmt.height == 0 { 480 } else { fmt.height };
    fmt.fourcc = chosen_fourcc(chosen);
    let fmt = dev.set_format(&fmt).context("failed to set camera format")?;
    let width = fmt.width;
    let height = fmt.height;
    let actual = match fourcc_to_pixel_format(fmt.fourcc) {
        Some(p) => p,
        None => bail!("camera returned unsupported pixel format {}", fmt.fourcc),
    };

    let mut stream = Stream::with_buffers(&dev, Type::VideoCapture, 4)
        .context("failed to create capture stream")?;

    loop {
        let (buf, _meta) = stream.next().context("camera read failed")?;
        match decode_frame(buf, width, height, actual) {
            Ok(frame) => {
                let mut slot = shared.lock().unwrap_or_else(|p| p.into_inner());
                *slot = Some(frame);
            }
            Err(_) => {
                // skip bad frame, keep going
                thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

fn chosen_fourcc(fmt: PixelFormat) -> v4l::FourCC {
    match fmt {
        PixelFormat::Mjpeg => v4l::FourCC::new(b"MJPG"),
        PixelFormat::Yuyv => v4l::FourCC::new(b"YUYV"),
    }
}

fn fourcc_to_pixel_format(fourcc: v4l::FourCC) -> Option<PixelFormat> {
    let bytes = fourcc.repr;
    if &bytes == b"MJPG" {
        Some(PixelFormat::Mjpeg)
    } else if &bytes == b"YUYV" {
        Some(PixelFormat::Yuyv)
    } else {
        None
    }
}

fn choose_format(formats: &[v4l::FormatDescription]) -> Result<PixelFormat> {
    let names: Vec<[u8; 4]> = formats.iter().map(|f| f.fourcc.repr).collect();
    choose_format_from_fourccs(&names)
}

fn choose_format_from_fourccs(names: &[[u8; 4]]) -> Result<PixelFormat> {
    let mut has_yuyv = false;
    for fourcc in names {
        if fourcc == b"MJPG" {
            return Ok(PixelFormat::Mjpeg);
        }
        if fourcc == b"YUYV" {
            has_yuyv = true;
        }
    }
    if has_yuyv {
        return Ok(PixelFormat::Yuyv);
    }
    let available: Vec<String> = names
        .iter()
        .map(|f| String::from_utf8_lossy(f).to_string())
        .collect();
    bail!(
        "no supported camera format found (need MJPG or YUYV). Available: {}",
        if available.is_empty() { "<none>".to_string() } else { available.join(", ") }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yuyv_to_rgb_converts_black_and_white() {
        // full-range values: 0,128,128 -> black; 255,128,128 -> white
        let yuyv = vec![0u8, 128, 255, 128];
        let frame = yuyv_to_rgb(&yuyv, 2, 1).unwrap();
        let (r0, g0, b0) = frame.get_pixel(0, 0);
        let (r1, g1, b1) = frame.get_pixel(1, 0);
        assert!(r0 < 5 && g0 < 5 && b0 < 5, "black pixel got {r0},{g0},{b0}");
        assert!(r1 > 250 && g1 > 250 && b1 > 250, "white pixel got {r1},{g1},{b1}");
    }

    #[test]
    fn yuyv_to_rgb_rejects_small_buffer() {
        let err = yuyv_to_rgb(&[0u8; 3], 2, 1).unwrap_err().to_string();
        assert!(err.contains("too small"));
    }

    #[test]
    fn choose_format_prefers_mjpg() {
        let formats = vec![*b"YUYV", *b"MJPG"];
        let chosen = choose_format_from_fourccs(&formats).unwrap();
        assert_eq!(chosen, PixelFormat::Mjpeg);
    }

    #[test]
    fn choose_format_errors_when_none_supported() {
        let formats = vec![*b"RGB3"];
        let err = choose_format_from_fourccs(&formats).unwrap_err().to_string();
        assert!(err.contains("no supported camera format"));
        assert!(err.contains("RGB3"));
    }
}
```

- [ ] **Step 2: Подключить модуль в `src/main.rs`**

```rust
mod capture;
mod config;
mod frame;
mod render;

use anyhow::Result;
use config::Config;

fn main() -> Result<()> {
    let cfg = Config::parse(std::env::args())?;
    println!("acli-zerkalo starting with: device={} fps={} mode={} color={} mirror={}",
        cfg.device, cfg.fps, cfg.mode.as_str(), cfg.color, cfg.mirror);
    Ok(())
}
```

- [ ] **Step 3: Запустить тесты capture (только чистые функции)**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo test capture -- --nocapture`
Expected: `4 passed; 0 failed`.

Примечание: тесты не открывают реальную камеру.

- [ ] **Step 4: fmt/clippy/build**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo fmt --all && cargo clippy --all-targets -- -D warnings && cargo build`
Expected: exit 0. (Если система без libv4l-dev, возможна ошибка линковки v4l — тогда установить пакет ОС `libv4l-dev` и повторить; код при этом остаётся корректным.)

- [ ] **Step 5: Commit**

```bash
cd /home/deb/Projects/acli_zerkalo
git add src/capture.rs src/main.rs
git commit -m "feat: add v4l2 capture and frame decoding"
```

### Task 7: App loop, терминал, ввод, интеграция

**Files:**
- Create: `src/app.rs`
- Modify: `src/main.rs`

- [ ] **Step 1: Создать `src/app.rs`**

```rust
use anyhow::{Context, Result};
use crossterm::cursor::{Hide, Show};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    self, disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use std::io::{stdout, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::capture::spawn_capture_thread;
use crate::config::{Config, RenderMode};
use crate::frame::{fit_to_terminal, flip_horizontal, resize_nearest, Frame};
use crate::render::{render_ascii, render_blocks, render_braille};

struct TerminalGuard;

impl TerminalGuard {
    fn enter() -> Result<Self> {
        enable_raw_mode().context("failed to enable raw mode")?;
        let mut out = stdout();
        execute!(out, EnterAlternateScreen, Hide).context("failed to enter alternate screen")?;
        Ok(Self)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let mut out = stdout();
        let _ = execute!(out, Show, LeaveAlternateScreen);
        let _ = out.flush();
    }
}

struct AppState {
    mode: RenderMode,
    color: bool,
    mirror: bool,
    fps: u8,
    running: bool,
}

impl AppState {
    fn from_config(cfg: &Config) -> Self {
        Self {
            mode: cfg.mode,
            color: cfg.color,
            mirror: cfg.mirror,
            fps: cfg.fps.clamp(1, 60),
            running: true,
        }
    }
}

pub fn run(cfg: Config) -> Result<()> {
    let shared: Arc<Mutex<Option<Frame>>> = Arc::new(Mutex::new(None));
    let err_slot: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let _capture = spawn_capture_thread(cfg.device.clone(), Arc::clone(&shared), Arc::clone(&err_slot));

    let _guard = TerminalGuard::enter()?;
    let mut state = AppState::from_config(&cfg);
    let mut out = stdout();
    let mut last_draw = Instant::now() - Duration::from_secs(1);

    while state.running {
        if let Some(msg) = take_error(&err_slot) {
            // show fatal capture error and exit cleanly
            return Err(anyhow::anyhow!(msg));
        }

        let frame_interval = Duration::from_millis((1000u64 / state.fps as u64).max(1));
        let timeout = frame_interval.saturating_sub(last_draw.elapsed());
        if event::poll(timeout).context("event poll failed")? {
            match event::read().context("event read failed")? {
                Event::Key(key) => handle_key(key, &mut state),
                Event::Resize(_, _) => {
                    // next loop iteration will re-read terminal size
                }
                _ => {}
            }
        }

        if last_draw.elapsed() >= frame_interval {
            let frame = {
                let slot = shared.lock().unwrap_or_else(|p| p.into_inner());
                slot.clone()
            };
            let (cols, rows) = terminal::size().context("failed to read terminal size")?;
            let mut buf: Vec<u8> = Vec::with_capacity((cols as usize) * (rows as usize) * 20);
            // move cursor home
            buf.extend_from_slice(b"\x1b[H");
            if let Some(frame) = frame {
                let rendered = render_frame(&frame, cols, rows, &state);
                buf.extend_from_slice(rendered.as_bytes());
                buf.extend_from_slice(b"\x1b[J");
            } else {
                let msg = format!("acli-zerkalo: waiting for camera {} ... (q to quit)", cfg.device);
                buf.extend_from_slice(msg.as_bytes());
                buf.extend_from_slice(b"\x1b[K\x1b[J");
            }
            out.write_all(&buf).context("failed to write frame")?;
            out.flush().context("failed to flush frame")?;
            last_draw = Instant::now();
        }
    }

    Ok(())
}

fn take_error(err_slot: &Arc<Mutex<Option<String>>>) -> Option<String> {
    let mut slot = err_slot.lock().unwrap_or_else(|p| p.into_inner());
    slot.take()
}

fn handle_key(key: KeyEvent, state: &mut AppState) {
    match key.code {
        KeyCode::Char('q') | KeyCode::Esc => state.running = false,
        KeyCode::Char('c') if key.modifiers == KeyModifiers::CONTROL => state.running = false,
        KeyCode::Char('m') => state.mode = state.mode.next(),
        KeyCode::Char('c') => state.color = !state.color,
        KeyCode::Char('f') => state.mirror = !state.mirror,
        KeyCode::Char('+') | KeyCode::Char('=') => state.fps = (state.fps.saturating_add(1)).min(60),
        KeyCode::Char('-') => state.fps = (state.fps.saturating_sub(1)).max(1),
        _ => {}
    }
}

fn render_frame(frame: &Frame, cols: u16, rows: u16, state: &AppState) -> String {
    let cols = cols.max(2) as u32;
    let rows = rows.max(2) as u32;
    // reserve one row for status line
    let draw_rows = rows.saturating_sub(1).max(1);

    let (grid_w, grid_h, pixel_w, pixel_h) = match state.mode {
        RenderMode::Blocks => {
            let (gw, gh) = fit_to_terminal(frame.width, frame.height, cols, draw_rows, 2.0);
            (gw, gh, gw, gh * 2)
        }
        RenderMode::Ascii => {
            let (gw, gh) = fit_to_terminal(frame.width, frame.height, cols, draw_rows, 2.0);
            (gw, gh, gw, gh)
        }
        RenderMode::Braille => {
            let (gw, gh) = fit_to_terminal(frame.width, frame.height, cols, draw_rows, 2.0);
            (gw, gh, gw * 2, gh * 4)
        }
    };

    let mut resized = resize_nearest(frame, pixel_w.max(1), pixel_h.max(1));
    if state.mirror {
        resized = flip_horizontal(&resized);
    }

    let mut out = match state.mode {
        RenderMode::Blocks => render_blocks(&resized, state.color),
        RenderMode::Ascii => render_ascii(&resized, state.color),
        RenderMode::Braille => render_braille(&resized, state.color),
    };

    // status line
    let status = format!(
        "\r\n\x1b[0m\x1b[2m[{}] {}x{} color:{} mirror:{} fps:{}  (q quit, m mode, c color, f flip, +/- fps)\x1b[0m\x1b[K",
        state.mode.as_str(),
        grid_w,
        grid_h,
        if state.color { "on" } else { "off" },
        if state.mirror { "on" } else { "off" },
        state.fps,
    );
    out.push_str(&status);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        Config::default()
    }

    #[test]
    fn handle_key_toggles() {
        let mut state = AppState::from_config(&cfg());
        assert_eq!(state.mode, RenderMode::Blocks);
        handle_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE), &mut state);
        assert_eq!(state.mode, RenderMode::Ascii);
        handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE), &mut state);
        assert!(!state.color);
        handle_key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::NONE), &mut state);
        assert!(!state.mirror);
    }

    #[test]
    fn handle_key_quit_and_fps() {
        let mut state = AppState::from_config(&cfg());
        handle_key(KeyEvent::new(KeyCode::Char('+'), KeyModifiers::NONE), &mut state);
        assert_eq!(state.fps, 31);
        handle_key(KeyEvent::new(KeyCode::Char('-'), KeyModifiers::NONE), &mut state);
        assert_eq!(state.fps, 30);
        handle_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE), &mut state);
        assert!(!state.running);
    }

    #[test]
    fn render_frame_returns_non_empty_status() {
        let frame = Frame::new(4, 4, vec![128; 4 * 4 * 3]);
        let state = AppState::from_config(&cfg());
        let out = render_frame(&frame, 40, 20, &state);
        assert!(out.contains("blocks"));
        assert!(out.contains("quit"));
    }
}
```

- [ ] **Step 2: Обновить `src/main.rs` для запуска приложения**

```rust
mod app;
mod capture;
mod config;
mod frame;
mod render;

use anyhow::Result;
use config::Config;

fn main() -> Result<()> {
    let cfg = Config::parse(std::env::args())?;
    app::run(cfg)
}
```

- [ ] **Step 3: Запустить тесты app (чистая логика)**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo test app -- --nocapture`
Expected: `3 passed; 0 failed`.

- [ ] **Step 4: Запустить все тесты**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo test -- --nocapture`
Expected: все тесты проходят (config+frame+render+capture+app), 0 failed.

- [ ] **Step 5: fmt/clippy/build release**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo fmt --all && cargo clippy --all-targets -- -D warnings && cargo build --release`
Expected: exit 0.

- [ ] **Step 6: Commit**

```bash
cd /home/deb/Projects/acli_zerkalo
git add src/app.rs src/main.rs
git commit -m "feat: add terminal app loop and runtime controls"
```

### Task 8: Финальная верификация и smoke-test

**Files:**
- Modify: `README.md` (create)

- [ ] **Step 1: Создать `README.md` с точными командами запуска**

```markdown
# acli-zerkalo

Terminal camera mirror (Linux, V4L2, Rust). Renders live camera feed as detailed terminal art.

## Requirements

- Linux with V4L2 camera (`/dev/video0`)
- Rust toolchain (`cargo`, `rustc`)
- System packages for v4l build (Debian/Ubuntu): `sudo apt install pkg-config libv4l-dev`

## Run

```bash
cargo run --release -- --device /dev/video0
```

Options:

```bash
acli-zerkalo [--device /dev/video0] [--fps 30] [--mode blocks|ascii|braille] [--no-color] [--no-mirror]
```

## Controls

- `q` / `Esc` — quit
- `m` — switch mode (`blocks` -> `ascii` -> `braille`)
- `c` — toggle color
- `f` — toggle horizontal mirror
- `+` / `-` — FPS up/down

## Test

```bash
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```
```

- [ ] **Step 2: Запустить полную проверку**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo fmt --all --check && cargo clippy --all-targets -- -D warnings && cargo test -- --nocapture && cargo build --release`
Expected: все команды exit 0, тесты PASS.

- [ ] **Step 3: Ручной smoke-test (на машине с камерой)**

Run: `cd /home/deb/Projects/acli_zerkalo && cargo run --release -- --device /dev/video0`

Expected manual checks:
- Видно live-изображение с камеры (по умолчанию режим `blocks`, цветной, зеркальный).
- `m` переключает режимы blocks/ascii/braille.
- `c` выключает/включает цвет.
- `f` выключает/включает зеркалирование.
- `+`/`-` меняют FPS.
- Изменение размера окна терминала подхватывается без падения.
- `q` или `Esc` выходит и терминал возвращается в нормальное состояние (курсор виден, нет raw-mode артефактов).

- [ ] **Step 4: Commit**

```bash
cd /home/deb/Projects/acli_zerkalo
git add README.md
git commit -m "docs: add README with usage and controls"
```

## Execution Handoff

Plan complete and saved to `docs/superpowers/plans/2026-12-06-acli-zerkalo.md`.

Execution options:
1. **Subagent-Driven (recommended)** — fresh subagent per task + review between tasks.
2. **Inline Execution** — execute tasks in this session with checkpoints.
