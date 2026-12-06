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
use crate::frame::{fit_to_terminal, resize_nearest_into, Frame};
use crate::render::{render_ascii_into, render_blocks_into, render_braille_into};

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
    let shared: Arc<Mutex<Option<Arc<Frame>>>> = Arc::new(Mutex::new(None));
    let err_slot: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let _capture = spawn_capture_thread(
        cfg.device.clone(),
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
    let mut resized_buf: Frame = Frame::new(1, 1, vec![0, 0, 0]);
    let mut dirty = true;
    let mut last_frame_ptr: usize = 0;
    let mut last_cols: u16 = 0;
    let mut last_rows: u16 = 0;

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
            let frame = {
                let slot = shared.lock().unwrap_or_else(|p| p.into_inner());
                slot.clone()
            };
            let (cols, rows) = terminal::size().context("failed to read terminal size")?;
            let size_changed = cols != last_cols || rows != last_rows;
            let frame_ptr = frame.as_ref().map(|f| Arc::as_ptr(f) as usize).unwrap_or(0);
            let frame_changed = frame_ptr != last_frame_ptr;

            if !dirty && !size_changed && !frame_changed {
                last_draw = Instant::now();
                continue;
            }

            if let Some(frame) = frame.as_ref() {
                render_frame_into(frame, cols, rows, &state, &mut resized_buf, &mut render_buf);
                if dirty || size_changed || frame_changed || render_buf != prev_render_buf {
                    buf.clear();
                    buf.extend_from_slice(b"\x1b[?2026h\x1b[H");
                    buf.extend_from_slice(&render_buf);
                    buf.extend_from_slice(b"\x1b[J\x1b[?2026l");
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
                    buf.extend_from_slice(b"\x1b[?2026h\x1b[H");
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
            let next = (state.fps.saturating_add(1)).min(60);
            let changed = next != state.fps;
            state.fps = next;
            changed
        }
        KeyCode::Char('-') => {
            let next = (state.fps.saturating_sub(1)).max(1);
            let changed = next != state.fps;
            state.fps = next;
            changed
        }
        _ => false,
    }
}

#[allow(dead_code)]
fn render_frame(frame: &Frame, cols: u16, rows: u16, state: &AppState) -> String {
    let mut out = Vec::new();
    let mut resized_buf = Frame::new(1, 1, vec![0, 0, 0]);
    render_frame_into(frame, cols, rows, state, &mut resized_buf, &mut out);
    String::from_utf8(out).expect("frame output should be valid UTF-8")
}

fn render_frame_into(
    frame: &Frame,
    cols: u16,
    rows: u16,
    state: &AppState,
    resized_buf: &mut Frame,
    out: &mut Vec<u8>,
) {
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

    resize_nearest_into(
        frame,
        pixel_w.max(1),
        pixel_h.max(1),
        state.mirror,
        resized_buf,
    );

    match state.mode {
        RenderMode::Blocks => render_blocks_into(resized_buf, state.color, out),
        RenderMode::Ascii => render_ascii_into(resized_buf, state.color, out),
        RenderMode::Braille => render_braille_into(resized_buf, state.color, out),
    }

    // status line (no leading \r\n: renderers already end with a newline/reset)
    let status = format!(
        "\x1b[0m\x1b[2m[{}] {}x{} color:{} mirror:{} fps:{}  (q quit, m mode, c color, f flip, +/- fps)\x1b[0m\x1b[K",
        state.mode.as_str(),
        grid_w,
        grid_h,
        if state.color { "on" } else { "off" },
        if state.mirror { "on" } else { "off" },
        state.fps,
    );
    out.extend_from_slice(status.as_bytes());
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
    fn handle_key_quit_and_fps() {
        let mut state = AppState::from_config(&cfg());
        handle_key(
            KeyEvent::new(KeyCode::Char('+'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.fps, 31);
        handle_key(
            KeyEvent::new(KeyCode::Char('-'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.fps, 30);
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
            KeyEvent::new(KeyCode::Char('-'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.fps, 1);
        state.fps = 60;
        handle_key(
            KeyEvent::new(KeyCode::Char('+'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.fps, 60);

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
}
