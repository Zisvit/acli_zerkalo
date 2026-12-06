use std::fmt::Write as _;

use crate::frame::{luma, Frame};

const ASCII_RAMP: &[u8] = b" .:-=+*#%@";

pub fn render_ascii(frame: &Frame, color: bool) -> String {
    let mut out = String::with_capacity((frame.width * frame.height * 20) as usize);
    render_ascii_into(frame, color, &mut out);
    out
}

pub fn render_ascii_into(frame: &Frame, color: bool, out: &mut String) {
    // frame is already resized to target cols x rows
    out.clear();
    out.reserve((frame.width * frame.height * 20) as usize);
    for y in 0..frame.height {
        for x in 0..frame.width {
            let (r, g, b) = frame.get_pixel(x, y);
            let lum = luma(r, g, b) as usize;
            let idx = (lum * (ASCII_RAMP.len() - 1)) / 255;
            let ch = ASCII_RAMP[idx] as char;
            if color {
                let _ = write!(out, "\x1b[38;2;{r};{g};{b}m{ch}");
            } else {
                out.push(ch);
            }
        }
        if color {
            out.push_str("\x1b[0m\x1b[K\r\n");
        } else {
            out.push_str("\x1b[K\r\n");
        }
    }
    if color {
        // ensure reset at end
        out.push_str("\x1b[0m");
    }
}

/// Render using upper half-block '▀'.
/// Frame is interpreted as (cols, rows*2) pixels: top pixel -> foreground, bottom -> background.
/// Odd frame heights are accepted; a missing bottom pixel is treated as black.
pub fn render_blocks(frame: &Frame, color: bool) -> String {
    let mut out = String::with_capacity((frame.width * ((frame.height + 1) / 2) * 40) as usize);
    render_blocks_into(frame, color, &mut out);
    out
}

pub fn render_blocks_into(frame: &Frame, color: bool, out: &mut String) {
    let cols = frame.width;
    let rows = (frame.height + 1) / 2;
    out.clear();
    out.reserve((cols * rows * 40) as usize);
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
                let _ = write!(out, "\x1b[38;2;{tr};{tg};{tb}m\x1b[48;2;{br};{bg};{bb}m▀");
            } else {
                // monochrome: pick char by per-pixel luma threshold (>= 128)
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
            out.push_str("\x1b[0m\x1b[K\r\n");
        } else {
            out.push_str("\x1b[K\r\n");
        }
    }
    if color {
        out.push_str("\x1b[0m");
    }
}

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
    let mut out = String::with_capacity(((frame.width / 2) * (frame.height / 4) * 20) as usize);
    render_braille_into(frame, color, &mut out);
    out
}

pub fn render_braille_into(frame: &Frame, color: bool, out: &mut String) {
    let cols = frame.width / 2;
    let rows = frame.height / 4;
    out.clear();
    out.reserve((cols * rows * 20) as usize);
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
                    (
                        (r_sum / count) as u8,
                        (g_sum / count) as u8,
                        (b_sum / count) as u8,
                    )
                } else {
                    (255, 255, 255)
                };
                let _ = write!(out, "\x1b[38;2;{r};{g};{b}m{ch}");
            } else {
                out.push(ch);
            }
        }
        if color {
            out.push_str("\x1b[0m\x1b[K\r\n");
        } else {
            out.push_str("\x1b[K\r\n");
        }
    }
    if color {
        out.push_str("\x1b[0m");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_ramp_maps_dark_to_space_and_bright_to_at() {
        let frame = Frame::new(2, 1, vec![0, 0, 0, 255, 255, 255]);
        let out = render_ascii(&frame, false);
        assert_eq!(out, " @\x1b[K\r\n");
    }

    #[test]
    fn ascii_render_preserves_dimensions_with_newlines() {
        let frame = Frame::new(3, 2, vec![0; 3 * 2 * 3]);
        let out = render_ascii(&frame, false);
        let lines: Vec<&str> = out.split("\r\n").filter(|l| !l.is_empty()).collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].replace("\x1b[K", "").chars().count(), 3);
        assert_eq!(lines[1].replace("\x1b[K", "").chars().count(), 3);
    }

    #[test]
    fn ascii_color_contains_ansi_prefix() {
        let frame = Frame::new(1, 1, vec![10, 20, 30]);
        let out = render_ascii(&frame, true);
        assert!(out.contains("\x1b[38;2;10;20;30m"));
        assert!(out.ends_with("\x1b[0m"));
    }

    #[test]
    fn blocks_two_pixels_become_one_cell() {
        // 1 col x 2 rows pixels -> 1 cell
        let frame = Frame::new(1, 2, vec![255, 0, 0, 0, 0, 255]);
        let out = render_blocks(&frame, true);
        assert!(out.contains("\x1b[38;2;255;0;0m"));
        assert!(out.contains("\x1b[48;2;0;0;255m"));
        assert!(out.contains('▀'));
        // 1 row of content (+ final reset line per Task 3 convention)
        let content_lines: Vec<&str> = out.lines().filter(|l| l.contains('▀')).collect();
        assert_eq!(content_lines.len(), 1);
    }

    #[test]
    fn blocks_mono_uses_half_blocks() {
        // top row bright, bottom row dark -> '▀' per column
        let frame = Frame::new(2, 2, vec![255, 255, 255, 255, 255, 255, 0, 0, 0, 0, 0, 0]);
        let out = render_blocks(&frame, false);
        assert_eq!(out, "▀▀\x1b[K\r\n");
    }

    #[test]
    fn blocks_mono_full_and_empty() {
        let full = Frame::new(1, 2, vec![255, 255, 255, 255, 255, 255]);
        let empty = Frame::new(1, 2, vec![0, 0, 0, 0, 0, 0]);
        let bottom = Frame::new(1, 2, vec![0, 0, 0, 255, 255, 255]);
        assert_eq!(render_blocks(&full, false), "█\x1b[K\r\n");
        assert_eq!(render_blocks(&empty, false), " \x1b[K\r\n");
        assert_eq!(render_blocks(&bottom, false), "▄\x1b[K\r\n");
    }

    #[test]
    fn blocks_odd_height_treats_missing_bottom_as_black() {
        // 1x3 => 2 terminal rows; missing bottom pixel of last cell is black.
        let frame = Frame::new(1, 3, vec![255, 255, 255, 0, 0, 0, 255, 255, 255]);
        let out = render_blocks(&frame, false);
        assert_eq!(out, "▀\x1b[K\r\n▀\x1b[K\r\n");
    }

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
        assert_eq!(out, "\u{2800}\x1b[K\r\n");
    }

    #[test]
    fn braille_full_for_white() {
        let frame = Frame::new(2, 4, vec![255; 2 * 4 * 3]);
        let out = render_braille(&frame, false);
        assert_eq!(out, "\u{28FF}\x1b[K\r\n");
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
        assert_eq!(out, "\u{2801}\x1b[K\r\n"); // dot 1 only
    }

    #[test]
    fn braille_color_uses_average_fg_and_reset() {
        // 2x4 solid bright frame => one full braille cell colored by average RGB.
        let frame = Frame::new(2, 4, [255, 100, 100].repeat(2 * 4));
        let out = render_braille(&frame, true);
        assert!(out.contains("\x1b[38;2;255;100;100m"));
        assert!(out.contains('\u{28FF}'));
        assert!(out.ends_with("\x1b[0m"));
    }
}
