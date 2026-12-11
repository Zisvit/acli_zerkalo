use crate::frame::{luma, Frame};

const ASCII_RAMP: &[u8] =
    b" .'-:_,^=;><+!rc*/z?sLTv)J7(|Fi{C}fI31tlu[neoZ5Yxjya]2ESwqkP6h9d4VpOGbUAKXHm8RD#$Bg0MNWQ%&@";

#[inline(always)]
fn push_u8(buf: &mut Vec<u8>, n: u8) {
    if n >= 100 {
        buf.push(b'0' + (n / 100));
        let rem = n % 100;
        buf.push(b'0' + (rem / 10));
        buf.push(b'0' + (rem % 10));
    } else if n >= 10 {
        buf.push(b'0' + (n / 10));
        buf.push(b'0' + (n % 10));
    } else {
        buf.push(b'0' + n);
    }
}

#[inline(always)]
fn push_fg(buf: &mut Vec<u8>, r: u8, g: u8, b: u8) {
    buf.extend_from_slice(b"\x1b[38;2;");
    push_u8(buf, r);
    buf.push(b';');
    push_u8(buf, g);
    buf.push(b';');
    push_u8(buf, b);
    buf.push(b'm');
}

#[inline(always)]
fn push_fg_bg(buf: &mut Vec<u8>, tr: u8, tg: u8, tb: u8, br: u8, bg: u8, bb: u8) {
    buf.extend_from_slice(b"\x1b[38;2;");
    push_u8(buf, tr);
    buf.push(b';');
    push_u8(buf, tg);
    buf.push(b';');
    push_u8(buf, tb);
    buf.extend_from_slice(b"m\x1b[48;2;");
    push_u8(buf, br);
    buf.push(b';');
    push_u8(buf, bg);
    buf.push(b';');
    push_u8(buf, bb);
    buf.extend_from_slice(b"m");
}

#[inline(always)]
fn push_utf8(buf: &mut Vec<u8>, ch: char) {
    let mut tmp = [0u8; 4];
    buf.extend_from_slice(ch.encode_utf8(&mut tmp).as_bytes());
}

#[allow(dead_code)]
pub fn render_ascii(frame: &Frame, color: bool) -> String {
    let mut out = Vec::with_capacity((frame.width * frame.height * 20) as usize);
    render_ascii_into(frame, color, &mut out);
    String::from_utf8(out).expect("renderer output should be valid UTF-8")
}

pub fn render_ascii_into(frame: &Frame, color: bool, out: &mut Vec<u8>) {
    out.clear();
    out.reserve((frame.width * frame.height * 8) as usize);
    let mut last_rgb: u32 = u32::MAX;
    for y in 0..frame.height {
        for x in 0..frame.width {
            let (r, g, b) = frame.get_pixel(x, y);
            let lum = luma(r, g, b) as usize;
            let idx = (lum * (ASCII_RAMP.len() - 1)) / 255;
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

/// Render using upper half-block '▀'.
/// Frame is interpreted as (cols, rows*2) pixels: top pixel -> foreground, bottom -> background.
/// Odd frame heights are accepted; a missing bottom pixel is treated as black.
#[allow(dead_code)]
pub fn render_blocks(frame: &Frame, color: bool) -> String {
    let mut out = Vec::with_capacity((frame.width * ((frame.height + 1) / 2) * 40) as usize);
    render_blocks_into(frame, color, &mut out);
    String::from_utf8(out).expect("renderer output should be valid UTF-8")
}

pub fn render_blocks_into(frame: &Frame, color: bool, out: &mut Vec<u8>) {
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
                push_fg_bg(out, tr, tg, tb, br, bg, bb);
                // '▀' UTF-8: E2 96 80
                out.extend_from_slice("▀".as_bytes());
            } else {
                let top_l = luma(tr, tg, tb);
                let bot_l = luma(br, bg, bb);
                let ch = match (top_l >= 128, bot_l >= 128) {
                    (true, true) => "█",
                    (true, false) => "▀",
                    (false, true) => "▄",
                    (false, false) => " ",
                };
                out.extend_from_slice(ch.as_bytes());
            }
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
#[allow(dead_code)]
pub fn render_braille(frame: &Frame, color: bool) -> String {
    let mut out = Vec::with_capacity(((frame.width / 2) * (frame.height / 4) * 20) as usize);
    render_braille_into(frame, color, &mut out);
    String::from_utf8(out).expect("renderer output should be valid UTF-8")
}

pub fn render_braille_into(frame: &Frame, color: bool, out: &mut Vec<u8>) {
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
                push_fg(out, r, g, b);
                push_utf8(out, ch);
            } else {
                push_utf8(out, ch);
            }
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
#[allow(dead_code)]
pub fn render_shade(frame: &Frame, color: bool) -> String {
    let mut out = Vec::with_capacity(frame.width as usize * frame.height as usize * 12);
    render_shade_into(frame, color, &mut out);
    String::from_utf8(out).expect("shade output should be valid UTF-8")
}

pub fn render_shade_into(frame: &Frame, color: bool, out: &mut Vec<u8>) {
    const SHADES: [char; 5] = [' ', '░', '▒', '▓', '█'];
    out.clear();
    out.reserve(frame.width as usize * frame.height as usize * 8);
    let mut last_rgb: u32 = u32::MAX;
    for y in 0..frame.height {
        for x in 0..frame.width {
            let (r, g, b) = frame.get_pixel(x, y);
            let l = luma(r, g, b) as usize;
            let ch = SHADES[(l * 4) / 255];
            if color {
                let rgb = ((r as u32) << 16) | ((g as u32) << 8) | b as u32;
                if rgb != last_rgb {
                    push_fg(out, r, g, b);
                    last_rgb = rgb;
                }
            }
            push_utf8(out, ch);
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

fn luma_at(frame: &Frame, x: i32, y: i32) -> i32 {
    let x = x.clamp(0, frame.width as i32 - 1) as u32;
    let y = y.clamp(0, frame.height as i32 - 1) as u32;
    let (r, g, b) = frame.get_pixel(x, y);
    luma(r, g, b) as i32
}

#[allow(dead_code)]
pub fn render_edge(frame: &Frame, color: bool) -> String {
    let mut out = Vec::with_capacity(frame.width as usize * frame.height as usize * 12);
    render_edge_into(frame, color, 1.0, &mut out);
    String::from_utf8(out).expect("edge output should be valid UTF-8")
}

pub fn render_edge_into(frame: &Frame, color: bool, sensitivity: f32, out: &mut Vec<u8>) {
    out.clear();
    out.reserve(frame.width as usize * frame.height as usize * 8);
    let mut last_rgb: u32 = u32::MAX;
    for y in 0..frame.height as i32 {
        for x in 0..frame.width as i32 {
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
            let mag = (((gx.abs() + gy.abs()) as f32 * sensitivity).max(0.0) as u32).min(255) as u8;
            let (r, g, b) = frame.get_pixel(x as u32, y as u32);
            if color {
                // tint by edge magnitude while keeping original hue a bit
                let er = ((r as u16 * mag as u16) / 255) as u8;
                let eg = ((g as u16 * mag as u16) / 255) as u8;
                let eb = ((b as u16 * mag as u16) / 255) as u8;
                let rgb = ((er as u32) << 16) | ((eg as u32) << 8) | eb as u32;
                if rgb != last_rgb {
                    push_fg(out, er, eg, eb);
                    last_rgb = rgb;
                }
            }
            let idx = ((mag as usize) * (ASCII_RAMP.len() - 1)) / 255;
            out.push(ASCII_RAMP[idx]);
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

pub fn render_dither_into(frame: &Frame, color: bool, out: &mut Vec<u8>) {
    out.clear();
    let w = frame.width as usize;
    let h = frame.height as usize;
    out.reserve(w * h * 8);
    // luminance buffer for Floyd-Steinberg error diffusion
    let mut lum = vec![0i16; w * h];
    for y in 0..h {
        for x in 0..w {
            let (r, g, b) = frame.get_pixel(x as u32, y as u32);
            lum[y * w + x] = luma(r, g, b) as i16;
        }
    }
    let levels = (ASCII_RAMP.len() - 1) as i16;
    let mut last_rgb: u32 = u32::MAX;
    for y in 0..h {
        for x in 0..w {
            let idx_l = y * w + x;
            let old = lum[idx_l].clamp(0, 255);
            let level = ((old as i32 * levels as i32 + 127) / 255) as i16;
            let new_val = (level as i32 * 255 / levels as i32) as i16;
            let err = old - new_val;
            lum[idx_l] = new_val;
            // distribute error
            if x + 1 < w {
                lum[idx_l + 1] = (lum[idx_l + 1] + err * 7 / 16).clamp(0, 255);
            }
            if y + 1 < h {
                if x > 0 {
                    lum[(y + 1) * w + (x - 1)] =
                        (lum[(y + 1) * w + (x - 1)] + err * 3 / 16).clamp(0, 255);
                }
                lum[(y + 1) * w + x] = (lum[(y + 1) * w + x] + err * 5 / 16).clamp(0, 255);
                if x + 1 < w {
                    lum[(y + 1) * w + (x + 1)] =
                        (lum[(y + 1) * w + (x + 1)] + err / 16).clamp(0, 255);
                }
            }
            let ch = ASCII_RAMP[level.clamp(0, levels) as usize];
            if color {
                let (r, g, b) = frame.get_pixel(x as u32, y as u32);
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

#[allow(dead_code)]
pub fn render_dither(frame: &Frame, color: bool) -> String {
    let mut out = Vec::with_capacity(frame.width as usize * frame.height as usize * 12);
    render_dither_into(frame, color, &mut out);
    String::from_utf8(out).expect("dither output should be valid UTF-8")
}

fn quadrant_char(mask: u8) -> char {
    // mask bits: TL=1, TR=2, BL=4, BR=8
    match mask {
        0b0000 => ' ',
        0b0001 => '▘',
        0b0010 => '▝',
        0b0011 => '▀',
        0b0100 => '▖',
        0b0101 => '▌',
        0b0110 => '▞',
        0b0111 => '▛',
        0b1000 => '▗',
        0b1001 => '▚',
        0b1010 => '▐',
        0b1011 => '▜',
        0b1100 => '▄',
        0b1101 => '▙',
        0b1110 => '▟',
        0b1111 => '█',
        _ => ' ',
    }
}

pub fn render_quadrant_into(frame: &Frame, color: bool, out: &mut Vec<u8>) {
    out.clear();
    let cols = frame.width.div_ceil(2);
    let rows = frame.height.div_ceil(2);
    out.reserve((cols as usize) * (rows as usize) * 20);
    for cy in 0..rows {
        for cx in 0..cols {
            // sample 2x2 pixels
            let mut mask = 0u8;
            let mut r_sum = 0u32;
            let mut g_sum = 0u32;
            let mut b_sum = 0u32;
            let mut count = 0u32;
            let mut fg_r = 0u32;
            let mut fg_g = 0u32;
            let mut fg_b = 0u32;
            let mut fg_n = 0u32;
            let mut bg_r = 0u32;
            let mut bg_g = 0u32;
            let mut bg_b = 0u32;
            let mut bg_n = 0u32;
            let coords = [(0u32, 0u32, 1u8), (1, 0, 2u8), (0, 1, 4u8), (1, 1, 8u8)];
            // first pass compute average luminance threshold
            let mut avg_l = 0u32;
            for (dx, dy, _) in coords {
                let x = cx * 2 + dx;
                let y = cy * 2 + dy;
                if x < frame.width && y < frame.height {
                    let (r, g, b) = frame.get_pixel(x, y);
                    avg_l += luma(r, g, b) as u32;
                    r_sum += r as u32;
                    g_sum += g as u32;
                    b_sum += b as u32;
                    count += 1;
                }
            }
            let threshold = if count > 0 {
                (avg_l / count) as u8
            } else {
                128
            };
            // use a fixed threshold biased by local avg for contrast
            let t = threshold.clamp(64, 220);
            for (dx, dy, bit) in coords {
                let x = cx * 2 + dx;
                let y = cy * 2 + dy;
                let (r, g, b) = if x < frame.width && y < frame.height {
                    frame.get_pixel(x, y)
                } else {
                    (0, 0, 0)
                };
                let lum = luma(r, g, b);
                if lum >= t {
                    mask |= bit;
                    fg_r += r as u32;
                    fg_g += g as u32;
                    fg_b += b as u32;
                    fg_n += 1;
                } else {
                    bg_r += r as u32;
                    bg_g += g as u32;
                    bg_b += b as u32;
                    bg_n += 1;
                }
            }
            let ch = quadrant_char(mask);
            if color {
                let (fr, fg, fb) = if fg_n > 0 {
                    (
                        (fg_r / fg_n) as u8,
                        (fg_g / fg_n) as u8,
                        (fg_b / fg_n) as u8,
                    )
                } else {
                    (
                        (r_sum.max(1) / count.max(1)) as u8,
                        (g_sum.max(1) / count.max(1)) as u8,
                        (b_sum.max(1) / count.max(1)) as u8,
                    )
                };
                let (br, bg, bb) = if bg_n > 0 {
                    (
                        (bg_r / bg_n) as u8,
                        (bg_g / bg_n) as u8,
                        (bg_b / bg_n) as u8,
                    )
                } else {
                    (0, 0, 0)
                };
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

#[allow(dead_code)]
pub fn render_quadrant(frame: &Frame, color: bool) -> String {
    let mut out = Vec::with_capacity(frame.width as usize * frame.height as usize * 10);
    render_quadrant_into(frame, color, &mut out);
    String::from_utf8(out).expect("quadrant output should be valid UTF-8")
}

fn sextant_char(mask: u8) -> char {
    // 2 cols x 3 rows, bits: TL=1, TR=2, ML=4, MR=8, BL=16, BR=32
    const SEXTANTS: [char; 64] = [
        ' ',
        '\u{1FB00}', '\u{1FB01}', '\u{1FB02}', '\u{1FB03}', '\u{1FB04}', '\u{1FB05}', '\u{1FB06}',
        '\u{1FB07}', '\u{1FB08}', '\u{1FB09}', '\u{1FB0A}', '\u{1FB0B}', '\u{1FB0C}', '\u{1FB0D}', '\u{1FB0E}',
        '\u{1FB0F}', '\u{1FB10}', '\u{1FB11}', '\u{1FB12}', '\u{1FB13}', '\u{258C}',  '\u{1FB14}', '\u{1FB15}',
        '\u{1FB16}', '\u{1FB17}', '\u{1FB18}', '\u{1FB19}', '\u{1FB1A}', '\u{1FB1B}', '\u{1FB1C}', '\u{1FB1D}',
        '\u{1FB1E}', '\u{1FB1F}', '\u{1FB20}', '\u{1FB21}', '\u{1FB22}', '\u{1FB23}', '\u{1FB24}', '\u{1FB25}',
        '\u{1FB26}', '\u{1FB27}', '\u{2590}',  '\u{1FB28}', '\u{1FB29}', '\u{1FB2A}', '\u{1FB2B}', '\u{1FB2C}',
        '\u{1FB2D}', '\u{1FB2E}', '\u{1FB2F}', '\u{1FB30}', '\u{1FB31}', '\u{1FB32}', '\u{1FB33}', '\u{1FB34}',
        '\u{1FB35}', '\u{1FB36}', '\u{1FB37}', '\u{1FB38}', '\u{1FB39}', '\u{1FB3A}', '\u{1FB3B}', '\u{2588}',
    ];
    SEXTANTS[(mask & 0x3F) as usize]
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
            let mut fg_r = 0u32;
            let mut fg_g = 0u32;
            let mut fg_b = 0u32;
            let mut fg_n = 0u32;
            let mut bg_r = 0u32;
            let mut bg_g = 0u32;
            let mut bg_b = 0u32;
            let mut bg_n = 0u32;
            let coords = [
                (0u32, 0u32, 1u8),
                (1, 0, 2u8),
                (0, 1, 4u8),
                (1, 1, 8u8),
                (0, 2, 16u8),
                (1, 2, 32u8),
            ];
            let mut avg_l = 0u32;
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
            let threshold = if count > 0 { (avg_l / count) as u8 } else { 128 };
            let t = threshold.clamp(64, 220);
            for (dx, dy, bit) in coords {
                let x = cx * 2 + dx;
                let y = cy * 3 + dy;
                let (r, g, b) = if x < frame.width && y < frame.height {
                    frame.get_pixel(x, y)
                } else {
                    (0, 0, 0)
                };
                let lum = luma(r, g, b);
                if lum >= t {
                    mask |= bit;
                    fg_r += r as u32;
                    fg_g += g as u32;
                    fg_b += b as u32;
                    fg_n += 1;
                } else {
                    bg_r += r as u32;
                    bg_g += g as u32;
                    bg_b += b as u32;
                    bg_n += 1;
                }
            }
            let ch = sextant_char(mask);
            if color {
                let (fr, fg, fb) = if fg_n > 0 {
                    ((fg_r / fg_n) as u8, (fg_g / fg_n) as u8, (fg_b / fg_n) as u8)
                } else {
                    (
                        (r_sum.max(1) / count.max(1)) as u8,
                        (g_sum.max(1) / count.max(1)) as u8,
                        (b_sum.max(1) / count.max(1)) as u8,
                    )
                };
                let (br, bg, bb) = if bg_n > 0 {
                    ((bg_r / bg_n) as u8, (bg_g / bg_n) as u8, (bg_b / bg_n) as u8)
                } else {
                    (0, 0, 0)
                };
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

#[allow(dead_code)]
pub fn render_sextant(frame: &Frame, color: bool) -> String {
    let mut out = Vec::with_capacity(frame.width as usize * frame.height as usize * 10);
    render_sextant_into(frame, color, &mut out);
    String::from_utf8(out).expect("sextant output should be valid UTF-8")
}

const STIPPLE_RAMP: &[u8] = b" .,:;i1tfLCG08@";

pub fn render_stipple_into(frame: &Frame, color: bool, out: &mut Vec<u8>) {
    out.clear();
    out.reserve((frame.width as usize + 16) * (frame.height as usize));
    let max_idx = (STIPPLE_RAMP.len() - 1) as f32;
    for y in 0..frame.height {
        for x in 0..frame.width {
            let (r, g, b) = frame.get_pixel(x, y);
            let lum = luma(r, g, b);
            let idx = ((lum as f32 / 255.0) * max_idx).round() as usize;
            let ch = STIPPLE_RAMP[idx.min(STIPPLE_RAMP.len() - 1)] as char;
            if color {
                push_fg(out, r, g, b);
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

#[allow(dead_code)]
pub fn render_stipple(frame: &Frame, color: bool) -> String {
    let mut out = Vec::with_capacity(frame.width as usize * frame.height as usize * 12);
    render_stipple_into(frame, color, &mut out);
    String::from_utf8(out).expect("stipple output should be valid UTF-8")
}

pub fn render_neon_into(frame: &Frame, _color: bool, sensitivity: f32, out: &mut Vec<u8>) {
    out.clear();
    out.reserve((frame.width as usize + 24) * (frame.height as usize));
    let threshold = (sensitivity.clamp(0.0, 2.0) * 255.0) as i16;
    for y in 0..frame.height {
        for x in 0..frame.width {
            let (r, g, b) = frame.get_pixel(x, y);
            let lum = luma(r, g, b) as i16;
            let xi = x as i32;
            let yi = y as i32;
            let left = if x > 0 { luma_at(frame, xi - 1, yi) as i16 } else { lum };
            let right = if x + 1 < frame.width { luma_at(frame, xi + 1, yi) as i16 } else { lum };
            let up = if y > 0 { luma_at(frame, xi, yi - 1) as i16 } else { lum };
            let down = if y + 1 < frame.height { luma_at(frame, xi, yi + 1) as i16 } else { lum };
            let gx = right - left;
            let gy = down - up;
            let mag = (gx.abs() + gy.abs()).min(255) as u8;
            let (ch, nr, ng, nb) = if mag < (threshold as u8).max(20) {
                (' ', 0u8, 0u8, 0u8)
            } else if gx.abs() > gy.abs() * 2 {
                ('-', 0, 255, 255)
            } else if gy.abs() > gx.abs() * 2 {
                ('|', 255, 0, 255)
            } else if (gx >= 0) == (gy >= 0) {
                ('\\', 0, 255, 128)
            } else {
                ('/', 255, 128, 0)
            };
            // Neon look: always colored when edge is present.
            if ch != ' ' {
                push_fg(out, nr, ng, nb);
            }
            push_utf8(out, ch);
            if ch != ' ' {
                out.extend_from_slice(b"\x1b[0m");
            }
        }
        out.extend_from_slice(b"\x1b[K\r\n");
    }
    out.extend_from_slice(b"\x1b[0m");
}

#[allow(dead_code)]
pub fn render_neon(frame: &Frame, color: bool, sensitivity: f32) -> String {
    let mut out = Vec::with_capacity(frame.width as usize * frame.height as usize * 16);
    render_neon_into(frame, color, sensitivity, &mut out);
    String::from_utf8(out).expect("neon output should be valid UTF-8")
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

    #[test]
    fn shade_renders_density_levels() {
        let frame = Frame::new(2, 1, vec![0, 0, 0, 255, 255, 255]);
        let out = render_shade(&frame, false);
        assert!(out.contains(' '));
        assert!(out.contains('█'));
        assert!(out.ends_with("\x1b[K\r\n"));
    }

    #[test]
    fn edge_renders_uniform_frame_as_blankish() {
        let frame = Frame::new(3, 3, vec![128; 3 * 3 * 3]);
        let out = render_edge(&frame, false);
        // uniform frame => zero gradient => spaces (line may contain clear escape suffix)
        let first = out.split("\x1b[K").next().unwrap();
        assert!(first.chars().all(|c| c == ' '));
        assert_eq!(first.chars().count(), 3);
    }

    #[test]
    fn dither_renders_expected_dimensions() {
        let frame = Frame::new(4, 2, vec![128; 4 * 2 * 3]);
        let out = render_dither(&frame, false);
        let lines: Vec<&str> = out.split("\x1b[K\r\n").filter(|l| !l.is_empty()).collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].chars().count(), 4);
    }

    #[test]
    fn quadrant_renders_one_cell_per_2x2() {
        let frame = Frame::new(2, 2, vec![255; 2 * 2 * 3]);
        let out = render_quadrant(&frame, false);
        let first = out.split("\x1b[K").next().unwrap();
        assert_eq!(first.chars().count(), 1);
        assert_eq!(first, "█");
    }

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

    #[test]
    fn stipple_renders_expected_dimensions() {
        let frame = Frame::new(4, 2, vec![128; 4 * 2 * 3]);
        let out = render_stipple(&frame, false);
        let lines: Vec<&str> = out.split("\x1b[K\r\n").filter(|l| !l.is_empty()).collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].chars().count(), 4);
    }

    #[test]
    fn neon_renders_blank_for_uniform_frame() {
        let frame = Frame::new(4, 2, vec![80; 4 * 2 * 3]);
        let out = render_neon(&frame, false, 1.0);
        let first = out.split("\x1b[K").next().unwrap();
        assert!(first.chars().all(|c| c == ' '));
    }
}
