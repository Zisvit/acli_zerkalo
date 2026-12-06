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
            out.push_str("\x1b[0m\n");
        } else {
            out.push('\n');
        }
    }
    if color {
        // ensure reset at end
        out.push_str("\x1b[0m");
    }
    out
}

/// Render using upper half-block '▀'.
/// Frame is interpreted as (cols, rows*2) pixels: top pixel -> foreground, bottom -> background.
/// Odd frame heights are accepted; a missing bottom pixel is treated as black.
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
            out.push_str("\x1b[0m\n");
        } else {
            out.push('\n');
        }
    }
    if color {
        out.push_str("\x1b[0m");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_ramp_maps_dark_to_space_and_bright_to_at() {
        let frame = Frame::new(2, 1, vec![0, 0, 0, 255, 255, 255]);
        let out = render_ascii(&frame, false);
        assert_eq!(out, " @\n");
    }

    #[test]
    fn ascii_render_preserves_dimensions_with_newlines() {
        let frame = Frame::new(3, 2, vec![0; 3 * 2 * 3]);
        let out = render_ascii(&frame, false);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].chars().count(), 3);
        assert_eq!(lines[1].chars().count(), 3);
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
        assert_eq!(out, "▀▀\n");
    }

    #[test]
    fn blocks_mono_full_and_empty() {
        let full = Frame::new(1, 2, vec![255, 255, 255, 255, 255, 255]);
        let empty = Frame::new(1, 2, vec![0, 0, 0, 0, 0, 0]);
        let bottom = Frame::new(1, 2, vec![0, 0, 0, 255, 255, 255]);
        assert_eq!(render_blocks(&full, false), "█\n");
        assert_eq!(render_blocks(&empty, false), " \n");
        assert_eq!(render_blocks(&bottom, false), "▄\n");
    }

    #[test]
    fn blocks_odd_height_treats_missing_bottom_as_black() {
        // 1x3 => 2 terminal rows; missing bottom pixel of last cell is black.
        let frame = Frame::new(1, 3, vec![255, 255, 255, 0, 0, 0, 255, 255, 255]);
        let out = render_blocks(&frame, false);
        assert_eq!(out, "▀\n▀\n");
    }
}
