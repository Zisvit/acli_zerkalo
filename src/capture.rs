use anyhow::{bail, Context, Result};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::frame::Frame;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PixelFormat {
    Mjpeg,
    Yuyv,
}

pub fn yuyv_to_rgb(yuyv: &[u8], width: u32, height: u32, stride: u32) -> Result<Frame> {
    let width = width as usize;
    let height = height as usize;
    let stride = if stride == 0 {
        width * 2
    } else {
        stride as usize
    };
    let min_row = width * 2;
    if stride < min_row {
        bail!("YUYV stride too small: stride {stride}, need at least {min_row}");
    }
    let expected = stride * height;
    if yuyv.len() < expected {
        bail!(
            "YUYV buffer too small: got {}, expected at least {}",
            yuyv.len(),
            expected
        );
    }
    if width % 2 != 0 {
        bail!("YUYV422 requires an even width, got {width}");
    }
    let mut rgb = vec![0u8; width * height * 3];
    for row in 0..height {
        let mut j = row * stride;
        let mut x = 0usize;
        while x + 1 < width && j + 3 < yuyv.len() {
            let y0 = yuyv[j] as f32;
            let u = yuyv[j + 1] as f32 - 128.0;
            let y1 = yuyv[j + 2] as f32;
            let v = yuyv[j + 3] as f32 - 128.0;

            let (r0, g0, b0) = yuv_to_rgb_pixel(y0, u, v);
            let (r1, g1, b1) = yuv_to_rgb_pixel(y1, u, v);

            let i = row * width + x;
            let o0 = i * 3;
            let o1 = (i + 1) * 3;
            rgb[o0] = r0;
            rgb[o0 + 1] = g0;
            rgb[o0 + 2] = b0;
            rgb[o1] = r1;
            rgb[o1 + 1] = g1;
            rgb[o1 + 2] = b1;

            x += 2;
            j += 4;
        }
    }
    Ok(Frame::new(width as u32, height as u32, rgb))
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

fn decode_frame(
    bytes: &[u8],
    width: u32,
    height: u32,
    stride: u32,
    fmt: PixelFormat,
) -> Result<Frame> {
    match fmt {
        PixelFormat::Mjpeg => decode_mjpeg(bytes),
        PixelFormat::Yuyv => yuyv_to_rgb(bytes, width, height, stride),
    }
}

/// Start capture thread. Publishes latest frame into `shared`.
/// Returns join handle (thread runs until process exit; on fatal error it stops updating).
pub fn spawn_capture_thread(
    device: String,
    width: u32,
    height: u32,
    shared: Arc<Mutex<Option<Arc<Frame>>>>,
    err_slot: Arc<Mutex<Option<String>>>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        if let Err(e) = capture_loop(&device, width, height, &shared) {
            let mut slot = err_slot.lock().unwrap_or_else(|p| p.into_inner());
            *slot = Some(format!("{e:#}"));
        }
    })
}

fn capture_loop(
    device: &str,
    req_width: u32,
    req_height: u32,
    shared: &Arc<Mutex<Option<Arc<Frame>>>>,
) -> Result<()> {
    use v4l::buffer::Type;
    use v4l::io::mmap::Stream;
    use v4l::io::traits::CaptureStream;
    use v4l::video::Capture;
    use v4l::Device;

    let dev = Device::with_path(device).with_context(|| {
        format!("cannot open camera device {device}. Check path and permissions (group 'video').")
    })?;

    let formats = dev
        .enum_formats()
        .context("failed to enumerate camera formats")?;
    let chosen = choose_format(&formats)?;

    let mut fmt = dev.format().context("failed to read current format")?;
    if req_width > 0 && req_height > 0 {
        fmt.width = req_width;
        fmt.height = req_height;
    } else {
        fmt.width = if fmt.width == 0 { 640 } else { fmt.width };
        fmt.height = if fmt.height == 0 { 480 } else { fmt.height };
    }
    fmt.fourcc = chosen_fourcc(chosen);
    let fmt = dev
        .set_format(&fmt)
        .context("failed to set camera format")?;
    let width = fmt.width;
    let height = fmt.height;
    let stride = if fmt.stride == 0 {
        width.saturating_mul(2)
    } else {
        fmt.stride
    };
    if width == 0 || height == 0 {
        bail!("camera returned invalid frame size {width}x{height}");
    }
    let actual = match fourcc_to_pixel_format(fmt.fourcc) {
        Some(p) => p,
        None => bail!("camera returned unsupported pixel format {}", fmt.fourcc),
    };

    let _ = std::fs::write(
        "/tmp/acli-zerkalo.debug",
        format!(
            "device={device}\nwidth={width}\nheight={height}\nstride={}\nsize={}\nfourcc={}\nactual={:?}\n",
            fmt.stride, fmt.size, fmt.fourcc, actual
        ),
    );

    let mut stream = Stream::with_buffers(&dev, Type::VideoCapture, 4)
        .context("failed to create capture stream")?;

    loop {
        let (buf, meta) = stream.next().context("camera read failed")?;
        let used = meta.bytesused as usize;
        let bytes = if used > 0 && used <= buf.len() {
            &buf[..used]
        } else {
            buf
        };
        match decode_frame(bytes, width, height, stride, actual) {
            Ok(frame) => {
                let mut slot = shared.lock().unwrap_or_else(|p| p.into_inner());
                *slot = Some(Arc::new(frame));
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

fn choose_format(formats: &[v4l::format::Description]) -> Result<PixelFormat> {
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
        if available.is_empty() {
            "<none>".to_string()
        } else {
            available.join(", ")
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yuyv_to_rgb_converts_black_and_white() {
        // full-range values: 0,128,128 -> black; 255,128,128 -> white
        let yuyv = vec![0u8, 128, 255, 128];
        let frame = yuyv_to_rgb(&yuyv, 2, 1, 4).unwrap();
        let (r0, g0, b0) = frame.get_pixel(0, 0);
        let (r1, g1, b1) = frame.get_pixel(1, 0);
        assert!(r0 < 5 && g0 < 5 && b0 < 5, "black pixel got {r0},{g0},{b0}");
        assert!(
            r1 > 250 && g1 > 250 && b1 > 250,
            "white pixel got {r1},{g1},{b1}"
        );
    }

    #[test]
    fn yuyv_to_rgb_rejects_small_buffer() {
        let err = yuyv_to_rgb(&[0u8; 3], 2, 1, 4).unwrap_err().to_string();
        assert!(err.contains("too small"));
    }

    #[test]
    fn yuyv_to_rgb_respects_stride_padding() {
        // width=2 => row bytes 4, but stride is 8 (4 bytes padding)
        // row0: black,white + padding
        // row1: white,black + padding
        let mut yuyv = vec![0u8; 16];
        // row 0
        yuyv[0] = 0;
        yuyv[1] = 128;
        yuyv[2] = 255;
        yuyv[3] = 128;
        // row 1
        yuyv[8] = 255;
        yuyv[9] = 128;
        yuyv[10] = 0;
        yuyv[11] = 128;
        let frame = yuyv_to_rgb(&yuyv, 2, 2, 8).unwrap();
        assert_eq!(frame.width, 2);
        assert_eq!(frame.height, 2);
        let (r00, g00, b00) = frame.get_pixel(0, 0);
        let (r10, g10, b10) = frame.get_pixel(1, 0);
        let (r01, g01, b01) = frame.get_pixel(0, 1);
        let (r11, g11, b11) = frame.get_pixel(1, 1);
        assert!(r00 < 5 && g00 < 5 && b00 < 5);
        assert!(r10 > 250 && g10 > 250 && b10 > 250);
        assert!(r01 > 250 && g01 > 250 && b01 > 250);
        assert!(r11 < 5 && g11 < 5 && b11 < 5);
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
        let err = choose_format_from_fourccs(&formats)
            .unwrap_err()
            .to_string();
        assert!(err.contains("no supported camera format"));
        assert!(err.contains("RGB3"));
    }
}
