#[allow(dead_code)]
mod capture;
mod config;
#[allow(dead_code)]
mod frame;
#[allow(dead_code)]
mod render;

use anyhow::Result;
use config::Config;

fn main() -> Result<()> {
    let cfg = Config::parse(std::env::args())?;
    println!(
        "acli-zerkalo starting with: device={} fps={} mode={} color={} mirror={}",
        cfg.device,
        cfg.fps,
        cfg.mode.as_str(),
        cfg.color,
        cfg.mirror
    );
    Ok(())
}
