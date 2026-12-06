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
}
