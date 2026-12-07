use anyhow::{Context, Result};
use crossterm::cursor::{Hide, Show};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    self, disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use std::io::{stdout, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::capture::spawn_capture_thread;
use crate::config::{Config, RenderMode};
use crate::frame::{
    adjust_brightness_contrast, adjust_gamma, auto_contrast, fit_to_terminal, resize_nearest_into,
    Frame,
};
use crate::render::{
    render_ascii_into, render_blocks_into, render_braille_into, render_dither_into,
    render_edge_into, render_quadrant_into, render_shade_into,
};

struct TerminalGuard;

impl TerminalGuard {
    fn enter() -> Result<Self> {
        enable_raw_mode().context("failed to enable raw mode")?;
        let mut out = stdout();
        if let Err(e) = execute!(out, EnterAlternateScreen, Hide) {
            let _ = disable_raw_mode();
            return Err(e).context("failed to enter alternate screen");
        }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Quality {
    Full,
    High,
    Balanced,
    Fast,
}

impl Quality {
    fn next(self) -> Self {
        match self {
            Self::Full => Self::High,
            Self::High => Self::Balanced,
            Self::Balanced => Self::Fast,
            Self::Fast => Self::Full,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::High => "high",
            Self::Balanced => "balanced",
            Self::Fast => "fast",
        }
    }

    fn scale(self) -> f32 {
        match self {
            Self::Full => 1.0,
            Self::High => 0.75,
            Self::Balanced => 0.5,
            Self::Fast => 0.35,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Preset {
    Natural,
    Night,
    Vivid,
    Art,
}

impl Preset {
    fn next(self) -> Self {
        match self {
            Self::Natural => Self::Night,
            Self::Night => Self::Vivid,
            Self::Vivid => Self::Art,
            Self::Art => Self::Natural,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Natural => "natural",
            Self::Night => "night",
            Self::Vivid => "vivid",
            Self::Art => "art",
        }
    }

    fn apply(self, state: &mut AppState) {
        match self {
            Self::Natural => {
                state.color = true;
                state.quality = Quality::Full;
                state.brightness = 0;
                state.contrast = 100;
                state.grain = 100;
                state.auto_contrast = false;
                state.gamma = 1.0;
                state.edge_sensitivity = 1.0;
                state.palette = Palette::Natural;
            }
            Self::Night => {
                state.color = true;
                state.quality = Quality::High;
                state.brightness = 25;
                state.contrast = 120;
                state.grain = 120;
                state.auto_contrast = true;
                state.gamma = 0.8;
                state.edge_sensitivity = 1.2;
                state.palette = Palette::Green;
            }
            Self::Vivid => {
                state.color = true;
                state.quality = Quality::Full;
                state.brightness = 5;
                state.contrast = 150;
                state.grain = 100;
                state.auto_contrast = true;
                state.gamma = 1.1;
                state.edge_sensitivity = 1.0;
                state.palette = Palette::Natural;
            }
            Self::Art => {
                state.color = false;
                state.mode = RenderMode::Braille;
                state.quality = Quality::Balanced;
                state.brightness = 0;
                state.contrast = 140;
                state.grain = 130;
                state.auto_contrast = true;
                state.gamma = 1.0;
                state.edge_sensitivity = 1.8;
                state.palette = Palette::Thermal;
            }
        }
        state.preset = self;
    }
}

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
            // 0..255 -> blue-cyan-green-yellow-red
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

struct AppState {
    mode: RenderMode,
    color: bool,
    mirror: bool,
    fps: u8,
    running: bool,
    paused: bool,
    show_help: bool,
    quality: Quality,
    brightness: i16, // -100..100
    contrast: i16,   // 50..200 (percent)
    grain: u16,      // 50..300 (%), 100 = normal, higher = coarser
    auto_contrast: bool,
    gamma: f32,            // 0.5..2.5, 1.0 = neutral
    edge_sensitivity: f32, // 0.3..3.0, 1.0 = neutral
    preset: Preset,
    palette: Palette,
    screenshot: bool,
}

impl AppState {
    fn from_config(cfg: &Config) -> Self {
        let mut state = Self {
            mode: cfg.mode,
            color: cfg.color,
            mirror: cfg.mirror,
            fps: cfg.fps.clamp(1, 60),
            running: true,
            paused: false,
            show_help: false,
            quality: Quality::Full,
            brightness: 0,
            contrast: 100,
            grain: 100,
            auto_contrast: false,
            gamma: 1.0,
            edge_sensitivity: 1.0,
            preset: Preset::Natural,
            palette: Palette::Natural,
            screenshot: false,
        };
        Preset::Natural.apply(&mut state);
        state.mode = cfg.mode;
        state.color = cfg.color;
        state
    }
}

pub fn run(cfg: Config) -> Result<()> {
    let shared: Arc<Mutex<Option<Arc<Frame>>>> = Arc::new(Mutex::new(None));
    let err_slot: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let _capture = spawn_capture_thread(
        cfg.device.clone(),
        cfg.width,
        cfg.height,
        Arc::clone(&shared),
        Arc::clone(&err_slot),
        cfg.debug,
    );

    let _guard = TerminalGuard::enter()?;
    let mut state = AppState::from_config(&cfg);
    let mut out = std::io::BufWriter::new(stdout().lock());
    let mut last_draw = Instant::now() - Duration::from_secs(1);
    let mut buf: Vec<u8> = Vec::with_capacity(256 * 1024);
    let mut render_buf: Vec<u8> = Vec::with_capacity(256 * 1024);
    let mut prev_render_buf: Vec<u8> = Vec::new();
    let mut sample_buf: Frame = Frame::new(1, 1, vec![0, 0, 0]);
    let mut resized_buf: Frame = Frame::new(1, 1, vec![0, 0, 0]);
    let mut dirty = true;
    let mut last_frame_ptr: usize = 0;
    let mut last_cols: u16 = 0;
    let mut last_rows: u16 = 0;
    let mut frozen_frame: Option<Arc<Frame>> = None;
    let mut notice: Option<(String, Instant)> = None;

    while state.running {
        if let Some(msg) = take_error(&err_slot) {
            // show fatal capture error and exit cleanly (guard restores terminal)
            return Err(anyhow::anyhow!(msg));
        }

        let frame_interval = Duration::from_millis((1000u64 / state.fps.max(1) as u64).max(1));
        let timeout = frame_interval.saturating_sub(last_draw.elapsed());
        if event::poll(timeout).context("event poll failed")? {
            match event::read().context("event read failed")? {
                Event::Key(key) => {
                    if handle_key(key, &mut state) {
                        dirty = true;
                    }
                }
                Event::Resize(_, _) => {
                    dirty = true;
                }
                _ => {}
            }
        }

        if last_draw.elapsed() >= frame_interval {
            let incoming = {
                let slot = shared.lock().unwrap_or_else(|p| p.into_inner());
                slot.clone()
            };
            if !state.paused {
                if incoming.is_some() {
                    frozen_frame = incoming;
                }
            } else if frozen_frame.is_none() {
                frozen_frame = incoming;
            }
            let frame = frozen_frame.clone();
            let (cols, rows) = terminal::size().context("failed to read terminal size")?;
            let size_changed = cols != last_cols || rows != last_rows;
            let frame_ptr = frame.as_ref().map(|f| Arc::as_ptr(f) as usize).unwrap_or(0);
            let frame_changed = frame_ptr != last_frame_ptr;

            if !dirty && !size_changed && !frame_changed {
                last_draw = Instant::now();
                continue;
            }

            if let Some(frame) = frame.as_ref() {
                render_frame_into(
                    frame,
                    cols,
                    rows,
                    &state,
                    &mut sample_buf,
                    &mut resized_buf,
                    &mut render_buf,
                    notice.as_ref().map(|(text, _)| text.as_str()),
                );
                if state.screenshot {
                    state.screenshot = false;
                    notice = Some((
                        match save_screenshot(&resized_buf) {
                            Ok(path) => format!("saved {}", path.display()),
                            Err(err) => format!("screenshot failed: {err}"),
                        },
                        Instant::now(),
                    ));
                    dirty = true;
                }
                if let Some((_, at)) = notice.as_ref() {
                    if at.elapsed() >= Duration::from_secs(3) {
                        notice = None;
                        dirty = true;
                    }
                }
                if dirty || size_changed || frame_changed || render_buf != prev_render_buf {
                    buf.clear();
                    buf.extend_from_slice(b"\x1b[?2026h\x1b[?25l\x1b[H");
                    buf.extend_from_slice(&render_buf);
                    if dirty || size_changed {
                        // clear leftovers only when layout may change; avoids visible frame flash
                        buf.extend_from_slice(b"\x1b[J");
                    }
                    buf.extend_from_slice(b"\x1b[?2026l");
                    out.write_all(&buf).context("failed to write frame")?;
                    out.flush().context("failed to flush frame")?;
                    prev_render_buf.clear();
                    prev_render_buf.extend_from_slice(&render_buf);
                }
            } else {
                let msg = format!(
                    "acli-zerkalo: waiting for camera {} ... (q to quit)",
                    cfg.device
                );
                let msg_bytes = msg.as_bytes();
                if dirty || size_changed || prev_render_buf != msg_bytes {
                    buf.clear();
                    buf.extend_from_slice(b"\x1b[?2026h\x1b[?25l\x1b[H");
                    buf.extend_from_slice(msg_bytes);
                    buf.extend_from_slice(b"\x1b[K\x1b[J\x1b[?2026l");
                    out.write_all(&buf).context("failed to write frame")?;
                    out.flush().context("failed to flush frame")?;
                    prev_render_buf.clear();
                    prev_render_buf.extend_from_slice(msg_bytes);
                }
            }

            last_frame_ptr = frame_ptr;
            last_cols = cols;
            last_rows = rows;
            dirty = false;
            last_draw = Instant::now();
        }
    }

    Ok(())
}

fn save_screenshot(frame: &Frame) -> std::io::Result<std::path::PathBuf> {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let path = std::path::PathBuf::from(format!("acli-zerkalo-{millis}.ppm"));
    let mut out = Vec::with_capacity(16 + frame.rgb.len());
    out.extend_from_slice(format!("P6\n{} {}\n255\n", frame.width, frame.height).as_bytes());
    out.extend_from_slice(&frame.rgb);
    std::fs::write(&path, out)?;
    Ok(path)
}

fn take_error(err_slot: &Arc<Mutex<Option<String>>>) -> Option<String> {
    let mut slot = err_slot.lock().unwrap_or_else(|p| p.into_inner());
    slot.take()
}

fn handle_key(key: KeyEvent, state: &mut AppState) -> bool {
    if key.kind != KeyEventKind::Press {
        return false;
    }
    match key.code {
        KeyCode::Char('q') | KeyCode::Esc => {
            state.running = false;
            true
        }
        KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            state.running = false;
            true
        }
        KeyCode::Char('m') => {
            state.mode = state.mode.next();
            true
        }
        KeyCode::Char('c') => {
            state.color = !state.color;
            true
        }
        KeyCode::Char('f') => {
            state.mirror = !state.mirror;
            true
        }
        KeyCode::Char('+') | KeyCode::Char('=') => {
            let next = (state.grain + 10).min(300);
            let changed = next != state.grain;
            state.grain = next;
            changed
        }
        KeyCode::Char('-') | KeyCode::Char('_') => {
            let next = state.grain.saturating_sub(10).max(20);
            let changed = next != state.grain;
            state.grain = next;
            changed
        }
        KeyCode::Char('0') => {
            let next = (state.fps.saturating_add(1)).min(60);
            let changed = next != state.fps;
            state.fps = next;
            changed
        }
        KeyCode::Char('9') => {
            let next = (state.fps.saturating_sub(1)).max(1);
            let changed = next != state.fps;
            state.fps = next;
            changed
        }
        KeyCode::Char('p') => {
            state.paused = !state.paused;
            true
        }
        KeyCode::Char('h') | KeyCode::Char('?') => {
            state.show_help = !state.show_help;
            true
        }
        KeyCode::Char('d') => {
            state.quality = state.quality.next();
            true
        }
        KeyCode::Char('[') => {
            let next = (state.brightness - 5).max(-100);
            let changed = next != state.brightness;
            state.brightness = next;
            changed
        }
        KeyCode::Char(']') => {
            let next = (state.brightness + 5).min(100);
            let changed = next != state.brightness;
            state.brightness = next;
            changed
        }
        KeyCode::Char(',') => {
            let next = (state.contrast - 10).max(20);
            let changed = next != state.contrast;
            state.contrast = next;
            changed
        }
        KeyCode::Char('.') => {
            let next = (state.contrast + 10).min(250);
            let changed = next != state.contrast;
            state.contrast = next;
            changed
        }
        KeyCode::Char('a') => {
            state.auto_contrast = !state.auto_contrast;
            true
        }
        KeyCode::Char('g') => {
            let next = (state.gamma - 0.1).max(0.5);
            let changed = (next - state.gamma).abs() > f32::EPSILON;
            state.gamma = next;
            changed
        }
        KeyCode::Char('G') => {
            let next = (state.gamma + 0.1).min(2.5);
            let changed = (next - state.gamma).abs() > f32::EPSILON;
            state.gamma = next;
            changed
        }
        KeyCode::Char('s') => {
            state.screenshot = true;
            false
        }
        KeyCode::Char('t') => {
            state.preset = state.preset.next();
            state.preset.apply(state);
            true
        }
        KeyCode::Char('k') => {
            state.palette = state.palette.next();
            true
        }
        KeyCode::Char('e') => {
            let next = (state.edge_sensitivity - 0.2).max(0.3);
            let changed = (next - state.edge_sensitivity).abs() > f32::EPSILON;
            state.edge_sensitivity = next;
            changed
        }
        KeyCode::Char('E') => {
            let next = (state.edge_sensitivity + 0.2).min(3.0);
            let changed = (next - state.edge_sensitivity).abs() > f32::EPSILON;
            state.edge_sensitivity = next;
            changed
        }
        KeyCode::Char('r') => {
            let changed = state.paused
                || state.preset != Preset::Natural
                || state.brightness != 0
                || state.contrast != 100
                || state.quality != Quality::Full
                || state.grain != 100
                || state.auto_contrast
                || (state.gamma - 1.0).abs() > f32::EPSILON
                || (state.edge_sensitivity - 1.0).abs() > f32::EPSILON
                || state.palette != Palette::Natural
                || !state.color;
            state.paused = false;
            Preset::Natural.apply(state);
            changed
        }
        _ => false,
    }
}

#[allow(dead_code)]
fn render_frame(frame: &Frame, cols: u16, rows: u16, state: &AppState) -> String {
    let mut out = Vec::new();
    let mut sample_buf = Frame::new(1, 1, vec![0, 0, 0]);
    let mut resized_buf = Frame::new(1, 1, vec![0, 0, 0]);
    render_frame_into(
        frame,
        cols,
        rows,
        state,
        &mut sample_buf,
        &mut resized_buf,
        &mut out,
        None,
    );
    String::from_utf8(out).expect("frame output should be valid UTF-8")
}

#[allow(clippy::too_many_arguments)]
fn render_frame_into(
    frame: &Frame,
    cols: u16,
    rows: u16,
    state: &AppState,
    sample_buf: &mut Frame,
    resized_buf: &mut Frame,
    out: &mut Vec<u8>,
    notice: Option<&str>,
) {
    let cols = cols.max(2) as u32;
    let rows = rows.max(2) as u32;
    // reserve 1 line for status (+ optional help lines)
    let help_lines = if state.show_help { 2 } else { 0 };
    let draw_rows = rows.saturating_sub(1 + help_lines).max(1);

    let (grid_w, grid_h, pixel_w, pixel_h) = match state.mode {
        RenderMode::Blocks => {
            let (gw, gh) = fit_to_terminal(frame.width, frame.height, cols, draw_rows, 2.0);
            (gw, gh, gw, gh * 2)
        }
        RenderMode::Ascii
        | RenderMode::Shade
        | RenderMode::Edge
        | RenderMode::Dither
        | RenderMode::Stipple
        | RenderMode::Neon => {
            let (gw, gh) = fit_to_terminal(frame.width, frame.height, cols, draw_rows, 2.0);
            (gw, gh, gw, gh)
        }
        RenderMode::Braille => {
            let (gw, gh) = fit_to_terminal(frame.width, frame.height, cols, draw_rows, 2.0);
            (gw, gh, gw * 2, gh * 4)
        }
        RenderMode::Quadrant => {
            let (gw, gh) = fit_to_terminal(frame.width, frame.height, cols, draw_rows, 2.0);
            (gw, gh, gw * 2, gh * 2)
        }
        RenderMode::Sextant => {
            let (gw, gh) = fit_to_terminal(frame.width, frame.height, cols, draw_rows, 2.0);
            (gw, gh, gw * 2, gh * 3)
        }
    };

    // Grain controls internal sampling resolution INSIDE a fixed-size frame.
    // 100% = native resolution for current grid. Higher % = chunkier (fewer pixels).
    // Lower % approaches native (capped at 1:1, cannot exceed terminal/cell resolution).
    let res_scale = (state.quality.scale() * (100.0 / state.grain as f32)).clamp(0.05, 1.0);
    let sample_w = ((pixel_w as f32 * res_scale).round() as u32).clamp(1, pixel_w.max(1));
    let sample_h = ((pixel_h as f32 * res_scale).round() as u32).clamp(1, pixel_h.max(1));

    resize_nearest_into(frame, sample_w, sample_h, state.mirror, sample_buf);
    if sample_w != pixel_w.max(1) || sample_h != pixel_h.max(1) {
        resize_nearest_into(
            sample_buf,
            pixel_w.max(1),
            pixel_h.max(1),
            false,
            resized_buf,
        );
    } else {
        std::mem::swap(sample_buf, resized_buf);
    }
    adjust_brightness_contrast(resized_buf, state.brightness, state.contrast);
    if state.auto_contrast {
        auto_contrast(resized_buf);
    }
    adjust_gamma(resized_buf, state.gamma);
    if state.color && state.palette != Palette::Natural {
        apply_palette_to_frame(resized_buf, state.palette);
    }

    match state.mode {
        RenderMode::Blocks => render_blocks_into(resized_buf, state.color, out),
        RenderMode::Ascii => render_ascii_into(resized_buf, state.color, out),
        RenderMode::Braille => render_braille_into(resized_buf, state.color, out),
        RenderMode::Shade => render_shade_into(resized_buf, state.color, out),
        RenderMode::Edge => render_edge_into(resized_buf, state.color, state.edge_sensitivity, out),
        RenderMode::Dither => render_dither_into(resized_buf, state.color, out),
        RenderMode::Quadrant => render_quadrant_into(resized_buf, state.color, out),
        // Temporary fallback until Task 4-7 add dedicated renderers.
        RenderMode::Sextant => render_ascii_into(resized_buf, state.color, out),
        RenderMode::Stipple => render_ascii_into(resized_buf, state.color, out),
        RenderMode::Neon => render_edge_into(resized_buf, state.color, state.edge_sensitivity, out),
    }

    let paused = if state.paused { " paused" } else { "" };
    let notice_text = notice.map(|n| format!(" {n}")).unwrap_or_default();
    let status = format!(
        "\x1b[0m\x1b[2m[{}] {}x{} color:{} mirror:{} fps:{} grain:{}% q:{} bri:{} con:{} ac:{} g:{:.1} es:{:.1} ps:{} pal:{}{}{}  (h help, q quit)\x1b[0m\x1b[K",
        state.mode.as_str(),
        grid_w,
        grid_h,
        if state.color { "on" } else { "off" },
        if state.mirror { "on" } else { "off" },
        state.fps,
        state.grain,
        state.quality.label(),
        state.brightness,
        state.contrast,
        if state.auto_contrast { "on" } else { "off" },
        state.gamma,
        state.edge_sensitivity,
        state.preset.label(),
        state.palette.label(),
        paused,
        notice_text,
    );
    out.extend_from_slice(status.as_bytes());

    if state.show_help {
        let help1 =
            "\r\n\x1b[2mkeys: q/esc quit  m mode  c color  f mirror  +/- grain  9/0 fps  t preset  p pause  d quality\x1b[0m\x1b[K";
        let help2 =
            "\r\n\x1b[2m      [ ] brightness  , . contrast  a auto-contrast  g/G gamma  e/E edge  s shot  k palette  r reset  h hide\x1b[0m\x1b[K";
        out.extend_from_slice(help1.as_bytes());
        out.extend_from_slice(help2.as_bytes());
    }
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
        handle_key(
            KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.mode, RenderMode::Ascii);
        handle_key(
            KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE),
            &mut state,
        );
        assert!(!state.color);
        handle_key(
            KeyEvent::new(KeyCode::Char('f'), KeyModifiers::NONE),
            &mut state,
        );
        assert!(!state.mirror);
    }

    #[test]
    fn handle_key_quit_fps_and_grain() {
        let mut state = AppState::from_config(&cfg());
        handle_key(
            KeyEvent::new(KeyCode::Char('0'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.fps, 31);
        handle_key(
            KeyEvent::new(KeyCode::Char('9'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.fps, 30);
        handle_key(
            KeyEvent::new(KeyCode::Char('+'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.grain, 110);
        handle_key(
            KeyEvent::new(KeyCode::Char('-'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.grain, 100);
        handle_key(
            KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE),
            &mut state,
        );
        assert!(!state.running);
    }

    #[test]
    fn preset_cycles_and_applies() {
        let mut state = AppState::from_config(&cfg());
        assert_eq!(state.preset, Preset::Natural);
        handle_key(
            KeyEvent::new(KeyCode::Char('t'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.preset, Preset::Night);
        assert!(state.auto_contrast);
        handle_key(
            KeyEvent::new(KeyCode::Char('t'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.preset, Preset::Vivid);
        handle_key(
            KeyEvent::new(KeyCode::Char('t'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.preset, Preset::Art);
        assert_eq!(state.mode, RenderMode::Braille);
        handle_key(
            KeyEvent::new(KeyCode::Char('t'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.preset, Preset::Natural);
    }

    #[test]
    fn edge_sensitivity_is_bounded_and_resets() {
        let mut state = AppState::from_config(&cfg());
        for _ in 0..30 {
            handle_key(
                KeyEvent::new(KeyCode::Char('E'), KeyModifiers::NONE),
                &mut state,
            );
        }
        assert!((state.edge_sensitivity - 3.0).abs() < f32::EPSILON);
        for _ in 0..30 {
            handle_key(
                KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE),
                &mut state,
            );
        }
        assert!((state.edge_sensitivity - 0.3).abs() < f32::EPSILON);
        handle_key(
            KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE),
            &mut state,
        );
        assert!((state.edge_sensitivity - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn render_frame_returns_non_empty_status() {
        let frame = Frame::new(4, 4, vec![128; 4 * 4 * 3]);
        let state = AppState::from_config(&cfg());
        let out = render_frame(&frame, 40, 20, &state);
        assert!(out.contains("blocks"));
        assert!(out.contains("quit"));
        assert!(out.contains("natural"));
    }

    #[test]
    fn handle_key_ctrl_c_esc_and_bounds() {
        let mut state = AppState::from_config(&cfg());
        state.fps = 1;
        handle_key(
            KeyEvent::new(KeyCode::Char('9'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.fps, 1);
        state.fps = 60;
        handle_key(
            KeyEvent::new(KeyCode::Char('0'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.fps, 60);

        state.grain = 20;
        handle_key(
            KeyEvent::new(KeyCode::Char('-'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.grain, 20);
        state.grain = 300;
        handle_key(
            KeyEvent::new(KeyCode::Char('+'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.grain, 300);

        let mut state = AppState::from_config(&cfg());
        handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), &mut state);
        assert!(!state.running);

        let mut state = AppState::from_config(&cfg());
        handle_key(
            KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
            &mut state,
        );
        assert!(!state.running);
    }

    #[test]
    fn handle_key_ignores_release_events() {
        let mut state = AppState::from_config(&cfg());
        let mut release = KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE);
        release.kind = crossterm::event::KeyEventKind::Release;
        handle_key(release, &mut state);
        assert_eq!(state.mode, RenderMode::Blocks);
    }

    #[test]
    fn handle_key_runtime_tuning() {
        let mut state = AppState::from_config(&cfg());
        handle_key(
            KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.quality, Quality::High);
        handle_key(
            KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE),
            &mut state,
        );
        assert!(state.paused);
        handle_key(
            KeyEvent::new(KeyCode::Char('h'), KeyModifiers::NONE),
            &mut state,
        );
        assert!(state.show_help);
        handle_key(
            KeyEvent::new(KeyCode::Char(']'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.brightness, 5);
        handle_key(
            KeyEvent::new(KeyCode::Char('['), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.brightness, 0);
        handle_key(
            KeyEvent::new(KeyCode::Char('.'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.contrast, 110);
        handle_key(
            KeyEvent::new(KeyCode::Char(','), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.contrast, 100);
        handle_key(
            KeyEvent::new(KeyCode::Char('+'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.grain, 110);
        handle_key(
            KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.quality, Quality::Full);
        assert!(!state.paused);
        assert_eq!(state.brightness, 0);
        assert_eq!(state.contrast, 100);
        assert_eq!(state.grain, 100);
    }

    #[test]
    fn palette_cycles_and_applies() {
        let mut state = AppState::from_config(&cfg());
        assert_eq!(state.palette, Palette::Natural);
        handle_key(
            KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.palette, Palette::Amber);
        handle_key(
            KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.palette, Palette::Green);
        handle_key(
            KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE),
            &mut state,
        );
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

    #[test]
    fn palette_changes_render_output_color() {
        // Red input: without palette it renders as 38;2;200;50;50.
        // With Green palette R/B are zeroed, so output must contain 38;2;0;.
        let frame = Frame::new(1, 1, vec![200, 50, 50]);
        let mut state = AppState::from_config(&cfg());
        state.mode = RenderMode::Ascii;
        state.palette = Palette::Green;
        let out = render_frame(&frame, 10, 5, &state);
        assert!(out.contains("38;2;0;"), "output was: {out}");
    }
}
