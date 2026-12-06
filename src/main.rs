mod app;
mod capture;
mod config;
mod frame;
mod render;

use anyhow::Result;
use config::Config;

fn main() -> Result<()> {
    let cfg = Config::parse(std::env::args())?;
    app::run(cfg)
}
