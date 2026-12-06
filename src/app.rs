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
    gamma: f32, // 0.5..2.5, 1.0 = neutral
    screenshot: bool,
}

impl AppState {
    fn from_config(cfg: &Config) -> Self {
        Self {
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
            screenshot: false,
        }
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

            if state.screenshot {
                state.screenshot = false;
                if let Some(frame) = frame.as_ref() {
                    let _ = save_screenshot(frame);
                }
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
                );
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
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = std::path::PathBuf::from(format!("acli-zerkalo-{secs}.ppm"));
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
        KeyCode::Char('r') => {
            let changed = state.brightness != 0
                || state.contrast != 100
                || state.quality != Quality::Full
                || state.paused
                || state.grain != 100
                || state.auto_contrast
                || (state.gamma - 1.0).abs() > f32::EPSILON;
            state.brightness = 0;
            state.contrast = 100;
            state.quality = Quality::Full;
            state.paused = false;
            state.grain = 100;
            state.auto_contrast = false;
            state.gamma = 1.0;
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
    );
    String::from_utf8(out).expect("frame output should be valid UTF-8")
}

fn render_frame_into(
    frame: &Frame,
    cols: u16,
    rows: u16,
    state: &AppState,
    sample_buf: &mut Frame,
    resized_buf: &mut Frame,
    out: &mut Vec<u8>,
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
        RenderMode::Ascii | RenderMode::Shade | RenderMode::Edge | RenderMode::Dither => {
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

    match state.mode {
        RenderMode::Blocks => render_blocks_into(resized_buf, state.color, out),
        RenderMode::Ascii => render_ascii_into(resized_buf, state.color, out),
        RenderMode::Braille => render_braille_into(resized_buf, state.color, out),
        RenderMode::Shade => render_shade_into(resized_buf, state.color, out),
        RenderMode::Edge => render_edge_into(resized_buf, state.color, out),
        RenderMode::Dither => render_dither_into(resized_buf, state.color, out),
        RenderMode::Quadrant => render_quadrant_into(resized_buf, state.color, out),
    }

    let paused = if state.paused { " paused" } else { "" };
    let status = format!(
        "\x1b[0m\x1b[2m[{}] {}x{} color:{} mirror:{} fps:{} grain:{}% q:{} bri:{} con:{} ac:{} g:{:.1}{}  (h help, q quit)\x1b[0m\x1b[K",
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
        paused,
    );
    out.extend_from_slice(status.as_bytes());

    if state.show_help {
        let help1 =
            "\r\n\x1b[2mkeys: q/esc quit  m mode  c color  f mirror  +/- grain  9/0 fps  p pause  d quality\x1b[0m\x1b[K";
        let help2 =
            "\r\n\x1b[2m      [ ] brightness  , . contrast  r reset  h hide help\x1b[0m\x1b[K";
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
    fn render_frame_returns_non_empty_status() {
        let frame = Frame::new(4, 4, vec![128; 4 * 4 * 3]);
        let state = AppState::from_config(&cfg());
        let out = render_frame(&frame, 40, 20, &state);
        assert!(out.contains("blocks"));
        assert!(out.contains("quit"));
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
}
