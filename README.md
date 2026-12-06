# acli-zerkalo

Terminal camera mirror (Linux, V4L2, Rust). Renders live camera feed as detailed terminal art.

## Requirements

- Linux with V4L2 camera (`/dev/video0`)
- Rust toolchain (`cargo`, `rustc`)
- System packages for v4l build (Debian/Ubuntu): `sudo apt install pkg-config libv4l-dev`

## Run

```bash
cargo run --release -- --device /dev/video0
```

Options:

```bash
acli-zerkalo [--device /dev/video0] [--size 1280x720] [--fps 30] [--mode blocks|ascii|braille|shade|edge|dither|quadrant] [--list-devices] [--no-color] [--no-mirror]
```

## Controls

- `q` / `Esc` — quit
- `m` — switch mode (`blocks` -> `ascii` -> `braille` -> `shade` -> `edge` -> `dither` -> `quadrant`)
- `c` — toggle color
- `f` — toggle horizontal mirror
- `+` / `-` — grain up/down (coarser/finer), independently
- `9` / `0` — FPS down/up
- `p` — pause/resume frame
- `d` — quality/detail preset (`full/high/balanced/fast`)
- `[` / `]` — brightness down/up
- `,` / `.` — contrast down/up
- `a` — toggle auto-contrast
- `g` / `G` — gamma down/up
- `s` — save a PPM screenshot to the current directory
- `r` — reset tuning (grain/quality/brightness/contrast/pause/auto-contrast/gamma)
- `h` — show/hide in-app help

## Test

```bash
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```
