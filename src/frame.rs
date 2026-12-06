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

pub fn adjust_brightness_contrast(frame: &mut Frame, brightness: i16, contrast_pct: i16) {
    if brightness == 0 && contrast_pct == 100 {
        return;
    }
    let b = brightness as i32;
    let c = contrast_pct as i32;
    for px in frame.rgb.chunks_exact_mut(3) {
        for ch in px.iter_mut() {
            let mut v = *ch as i32;
            // contrast around midpoint 128, then brightness
            v = ((v - 128) * c) / 100 + 128 + b;
            *ch = v.clamp(0, 255) as u8;
        }
    }
}

/// Stretch luminance range to full 0..255 using per-channel min/max.
pub fn auto_contrast(frame: &mut Frame) {
    if frame.rgb.is_empty() {
        return;
    }
    let mut lo = [255u8; 3];
    let mut hi = [0u8; 3];
    for px in frame.rgb.chunks_exact(3) {
        for c in 0..3 {
            lo[c] = lo[c].min(px[c]);
            hi[c] = hi[c].max(px[c]);
        }
    }
    let mut lut = [[0u8; 256]; 3];
    for c in 0..3 {
        let range = (hi[c] as i32 - lo[c] as i32).max(1);
        for v in 0..256usize {
            let scaled = ((v as i32 - lo[c] as i32) * 255) / range;
            lut[c][v] = scaled.clamp(0, 255) as u8;
        }
    }
    for px in frame.rgb.chunks_exact_mut(3) {
        for c in 0..3 {
            px[c] = lut[c][px[c] as usize];
        }
    }
}

/// Apply gamma correction. gamma < 1 brightens, > 1 darkens.
pub fn adjust_gamma(frame: &mut Frame, gamma: f32) {
    if (gamma - 1.0).abs() < 0.001 {
        return;
    }
    let g = gamma.clamp(0.1, 5.0);
    let mut lut = [0u8; 256];
    for (v, out) in lut.iter_mut().enumerate() {
        *out = (255.0 * (v as f32 / 255.0).powf(g))
            .round()
            .clamp(0.0, 255.0) as u8;
    }
    for ch in frame.rgb.iter_mut() {
        *ch = lut[*ch as usize];
    }
}

#[allow(dead_code)]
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
#[allow(dead_code)]
pub fn resize_nearest(frame: &Frame, target_w: u32, target_h: u32) -> Frame {
    let mut out = Frame::new(
        target_w,
        target_h,
        vec![0u8; (target_w * target_h * 3) as usize],
    );
    resize_nearest_into(frame, target_w, target_h, false, &mut out);
    out
}

/// Resize into an existing frame buffer, optionally mirroring horizontally.
/// Reuses allocation when size matches.
pub fn resize_nearest_into(
    frame: &Frame,
    target_w: u32,
    target_h: u32,
    mirror: bool,
    out: &mut Frame,
) {
    assert!(target_w > 0 && target_h > 0);
    assert!(frame.width > 0 && frame.height > 0);
    let needed = (target_w as usize) * (target_h as usize) * 3;
    if out.rgb.len() != needed {
        out.rgb.resize(needed, 0);
    }
    out.width = target_w;
    out.height = target_h;

    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .clamp(1, 8);
    if threads <= 1 || target_h < 64 {
        resize_rows(frame, target_w, target_h, mirror, out.rgb.as_mut_slice(), 0);
        return;
    }

    let row_bytes = (target_w as usize) * 3;
    let chunk_rows = (target_h as usize).div_ceil(threads);
    std::thread::scope(|scope| {
        for (chunk_idx, out_chunk) in out.rgb.chunks_mut(chunk_rows * row_bytes).enumerate() {
            let y_start = (chunk_idx * chunk_rows) as u32;
            scope.spawn(move || {
                resize_rows(frame, target_w, target_h, mirror, out_chunk, y_start);
            });
        }
    });
}

fn resize_rows(
    frame: &Frame,
    target_w: u32,
    target_h: u32,
    mirror: bool,
    out: &mut [u8],
    y_start: u32,
) {
    let sw = frame.width as u64;
    let sh = frame.height as u64;
    let tw = target_w as u64;
    let th = target_h as u64;
    let src_w = frame.width;
    let src_stride = (frame.width * 3) as usize;
    let dst_stride = (target_w * 3) as usize;
    let rows = (out.len() / dst_stride) as u32;
    for dy in 0..rows {
        let ty = y_start + dy;
        let sy = ((ty as u64 * sh) / th) as u32;
        let src_row = &frame.rgb[(sy as usize) * src_stride..(sy as usize + 1) * src_stride];
        let dst_row_start = (dy as usize) * dst_stride;
        for tx in 0..tw {
            let mut sx = ((tx * sw) / tw) as u32;
            if mirror {
                sx = src_w - 1 - sx;
            }
            let si = (sx as usize) * 3;
            let di = dst_row_start + (tx as usize) * 3;
            out[di] = src_row[si];
            out[di + 1] = src_row[si + 1];
            out[di + 2] = src_row[si + 2];
        }
    }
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
        Frame::new(2, 2, vec![255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255])
    }

    #[test]
    fn luma_basic() {
        assert_eq!(luma(0, 0, 0), 0);
        assert_eq!(luma(255, 255, 255), 255);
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
        assert!((1..=10).contains(&w));
        assert!((1..=5).contains(&h));
    }

    #[test]
    fn auto_contrast_stretches_range() {
        let mut f = Frame::new(2, 1, vec![50, 50, 50, 150, 150, 150]);
        auto_contrast(&mut f);
        assert_eq!(f.rgb[0], 0);
        assert_eq!(f.rgb[3], 255);
    }

    #[test]
    fn adjust_gamma_brightens_with_low_gamma() {
        let mut f = Frame::new(1, 1, vec![128, 128, 128]);
        adjust_gamma(&mut f, 0.5);
        assert!(f.rgb[0] > 128);
    }

    #[test]
    #[should_panic]
    fn resize_nearest_rejects_zero_source() {
        let f = Frame {
            width: 0,
            height: 2,
            rgb: vec![],
        };
        let _ = resize_nearest(&f, 2, 2);
    }
}
