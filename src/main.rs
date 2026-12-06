mod app;
mod capture;
mod config;
mod frame;
mod render;

use anyhow::Result;
use config::Config;

fn main() -> Result<()> {
    let cfg = Config::parse(std::env::args())?;
    if cfg.list_devices {
        list_devices();
        return Ok(());
    }
    app::run(cfg)
}

fn list_devices() {
    let mut found = false;
    for i in 0..16 {
        let path = format!("/dev/video{i}");
        if !std::path::Path::new(&path).exists() {
            continue;
        }
        found = true;
        match v4l::Device::with_path(&path) {
            Ok(dev) => match dev.query_caps() {
                Ok(caps) => println!("{path}: {} [{}]", caps.card, caps.driver),
                Err(e) => println!("{path}: <caps error: {e}>"),
            },
            Err(e) => println!("{path}: <cannot open: {e}>"),
        }
    }
    if !found {
        println!("no /dev/video* devices found");
    }
}
