use anyhow::{bail, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderMode {
    Blocks,
    Ascii,
    Braille,
    Shade,
    Edge,
    Dither,
    Quadrant,
    Sextant,
    Stipple,
    Neon,
}

impl RenderMode {
    #[allow(dead_code)]
    pub fn next(self) -> Self {
        match self {
            Self::Blocks => Self::Ascii,
            Self::Ascii => Self::Braille,
            Self::Braille => Self::Shade,
            Self::Shade => Self::Edge,
            Self::Edge => Self::Dither,
            Self::Dither => Self::Quadrant,
            Self::Quadrant => Self::Sextant,
            Self::Sextant => Self::Stipple,
            Self::Stipple => Self::Neon,
            Self::Neon => Self::Blocks,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Blocks => "blocks",
            Self::Ascii => "ascii",
            Self::Braille => "braille",
            Self::Shade => "shade",
            Self::Edge => "edge",
            Self::Dither => "dither",
            Self::Quadrant => "quadrant",
            Self::Sextant => "sextant",
            Self::Stipple => "stipple",
            Self::Neon => "neon",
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
            "shade" | "shades" => Ok(Self::Shade),
            "edge" | "edges" => Ok(Self::Edge),
            "dither" => Ok(Self::Dither),
            "quadrant" | "quad" => Ok(Self::Quadrant),
            "sextant" => Ok(Self::Sextant),
            "stipple" => Ok(Self::Stipple),
            "neon" => Ok(Self::Neon),
            _ => bail!(
                "unknown mode '{s}' (expected: blocks|ascii|braille|shade|edge|dither|quadrant|sextant|stipple|neon)"
            ),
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
    pub width: u32,
    pub height: u32,
    pub list_devices: bool,
    pub debug: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            device: "/dev/video0".to_string(),
            fps: 30,
            mode: RenderMode::Blocks,
            color: true,
            mirror: true,
            width: 1280,
            height: 720,
            list_devices: false,
            debug: false,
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
                    let value = it
                        .next()
                        .ok_or_else(|| anyhow::anyhow!("--device requires a value"))?;
                    cfg.device = value.as_ref().to_string();
                }
                "--fps" => {
                    let value = it
                        .next()
                        .ok_or_else(|| anyhow::anyhow!("--fps requires a value"))?;
                    let fps: u8 = value
                        .as_ref()
                        .parse()
                        .map_err(|_| anyhow::anyhow!("--fps must be a number 1..60"))?;
                    if !(1..=60).contains(&fps) {
                        bail!("--fps must be in range 1..60");
                    }
                    cfg.fps = fps;
                }
                "--mode" => {
                    let value = it
                        .next()
                        .ok_or_else(|| anyhow::anyhow!("--mode requires a value"))?;
                    cfg.mode = value.as_ref().parse()?;
                }
                "--no-color" => cfg.color = false,
                "--no-mirror" => cfg.mirror = false,
                "--list-devices" => cfg.list_devices = true,
                "--debug" => cfg.debug = true,
                "--size" => {
                    let value = it
                        .next()
                        .ok_or_else(|| anyhow::anyhow!("--size requires a value like 1280x720"))?;
                    let (w, h) = parse_size(value.as_ref())?;
                    cfg.width = w;
                    cfg.height = h;
                }
                other => bail!("unknown argument: {other}"),
            }
        }
        Ok(cfg)
    }
}

fn parse_size(s: &str) -> Result<(u32, u32)> {
    let lower = s.to_lowercase();
    let (w, h) = lower
        .split_once('x')
        .ok_or_else(|| anyhow::anyhow!("--size must be WxH, e.g. 1280x720"))?;
    let w: u32 = w
        .parse()
        .map_err(|_| anyhow::anyhow!("--size width must be a number"))?;
    let h: u32 = h
        .parse()
        .map_err(|_| anyhow::anyhow!("--size height must be a number"))?;
    if w == 0 || h == 0 || w > 7680 || h > 4320 {
        bail!("--size must be within 1x1..7680x4320");
    }
    Ok((w, h))
}

pub fn print_help() {
    println!("acli-zerkalo - terminal camera mirror (ASCII/blocks/braille/shade/edge)");
    println!();
    println!("USAGE:");
    println!("  acli-zerkalo [--device /dev/video0] [--size 1280x720] [--fps 30] [--mode blocks|ascii|braille|shade|edge|dither|quadrant|sextant|stipple|neon] [--list-devices] [--debug] [--no-color] [--no-mirror]");
    println!();
    println!("OPTIONS:");
    println!("  --device <path>     Camera device (default: /dev/video0)");
    println!("  --size <WxH>        Requested camera size (default: 1280x720)");
    println!("  --fps <n>           FPS cap, 1..60 (default: 30)");
    println!(
        "  --mode <mode>       blocks|ascii|braille|shade|edge|dither|quadrant|sextant|stipple|neon (default: blocks)"
    );
    println!("  --list-devices      List /dev/video* devices and exit");
    println!("  --debug             Print negotiated camera format once to stderr");
    println!("  --no-color          Disable truecolor output");
    println!("  --no-mirror         Disable horizontal mirror");
    println!("  -h, --help          Show this help");
    println!("  -V, --version       Show version");
    println!();
    println!("KEYS: q/Esc quit | m mode | c color | f flip | +/- grain | 9/0 fps | [ ] brightness | , . contrast | a auto-contrast | g/G gamma | e/E edge sens | t preset | s screenshot | p pause | d quality | r reset | h help");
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
        let cfg = Config::parse([
            "acli-zerkalo",
            "--device",
            "/dev/video2",
            "--fps",
            "15",
            "--mode",
            "ascii",
            "--no-color",
            "--no-mirror",
        ])
        .unwrap();
        assert_eq!(cfg.device, "/dev/video2");
        assert_eq!(cfg.fps, 15);
        assert_eq!(cfg.mode, RenderMode::Ascii);
        assert!(!cfg.color);
        assert!(!cfg.mirror);
    }

    #[test]
    fn parse_rejects_bad_fps() {
        let err = Config::parse(["acli-zerkalo", "--fps", "0"])
            .unwrap_err()
            .to_string();
        assert!(err.contains("1..60"));
    }

    #[test]
    fn parse_rejects_unknown_mode() {
        let err = Config::parse(["acli-zerkalo", "--mode", "nope"])
            .unwrap_err()
            .to_string();
        assert!(err.contains("unknown mode"));
    }

    #[test]
    fn parse_size_option() {
        let cfg = Config::parse(["acli-zerkalo", "--size", "640x480"]).unwrap();
        assert_eq!(cfg.width, 640);
        assert_eq!(cfg.height, 480);
    }

    #[test]
    fn parse_rejects_bad_size() {
        let err = Config::parse(["acli-zerkalo", "--size", "nope"])
            .unwrap_err()
            .to_string();
        assert!(err.contains("WxH"));
    }

    #[test]
    fn parse_debug_flag() {
        let cfg = Config::parse(["acli-zerkalo", "--debug"]).unwrap();
        assert!(cfg.debug);
    }

    #[test]
    fn mode_cycles() {
        assert_eq!(RenderMode::Blocks.next(), RenderMode::Ascii);
        assert_eq!(RenderMode::Ascii.next(), RenderMode::Braille);
        assert_eq!(RenderMode::Braille.next(), RenderMode::Shade);
        assert_eq!(RenderMode::Shade.next(), RenderMode::Edge);
        assert_eq!(RenderMode::Edge.next(), RenderMode::Dither);
        assert_eq!(RenderMode::Dither.next(), RenderMode::Quadrant);
        assert_eq!(RenderMode::Quadrant.next(), RenderMode::Sextant);
        assert_eq!(RenderMode::Sextant.next(), RenderMode::Stipple);
        assert_eq!(RenderMode::Stipple.next(), RenderMode::Neon);
        assert_eq!(RenderMode::Neon.next(), RenderMode::Blocks);
    }

    #[test]
    fn parse_new_modes() {
        assert_eq!(
            Config::parse(["acli-zerkalo", "--mode", "sextant"])
                .unwrap()
                .mode,
            RenderMode::Sextant
        );
        assert_eq!(
            Config::parse(["acli-zerkalo", "--mode", "stipple"])
                .unwrap()
                .mode,
            RenderMode::Stipple
        );
        assert_eq!(
            Config::parse(["acli-zerkalo", "--mode", "neon"])
                .unwrap()
                .mode,
            RenderMode::Neon
        );
    }
}
