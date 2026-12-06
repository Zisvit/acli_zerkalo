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
            Self::Quadrant => Self::Blocks,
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
            _ => bail!(
                "unknown mode '{s}' (expected: blocks|ascii|braille|shade|edge|dither|quadrant)"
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
}

impl Default for Config {
    fn default() -> Self {
        Self {
            device: "/dev/video0".to_string(),
            fps: 30,
            mode: RenderMode::Blocks,
            color: true,
            mirror: true,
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
                other => bail!("unknown argument: {other}"),
            }
        }
        Ok(cfg)
    }
}

pub fn print_help() {
    println!("acli-zerkalo - terminal camera mirror (ASCII/blocks/braille/shade/edge)");
    println!();
    println!("USAGE:");
    println!("  acli-zerkalo [--device /dev/video0] [--fps 30] [--mode blocks|ascii|braille|shade|edge|dither|quadrant] [--no-color] [--no-mirror]");
    println!();
    println!("OPTIONS:");
    println!("  --device <path>   Camera device (default: /dev/video0)");
    println!("  --fps <n>         FPS cap, 1..60 (default: 30)");
    println!("  --mode <mode>     blocks | ascii | braille | shade | edge (default: blocks)");
    println!("  --no-color        Disable truecolor output");
    println!("  --no-mirror       Disable horizontal mirror");
    println!("  -h, --help        Show this help");
    println!("  -V, --version     Show version");
    println!();
    println!("KEYS: q/Esc quit | m mode | c color | f flip | +/- grain | 9/0 fps | h help");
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
    fn mode_cycles() {
        assert_eq!(RenderMode::Blocks.next(), RenderMode::Ascii);
        assert_eq!(RenderMode::Ascii.next(), RenderMode::Braille);
        assert_eq!(RenderMode::Braille.next(), RenderMode::Shade);
        assert_eq!(RenderMode::Shade.next(), RenderMode::Edge);
        assert_eq!(RenderMode::Edge.next(), RenderMode::Dither);
        assert_eq!(RenderMode::Dither.next(), RenderMode::Quadrant);
        assert_eq!(RenderMode::Quadrant.next(), RenderMode::Blocks);
    }
}
