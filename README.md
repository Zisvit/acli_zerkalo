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
acli-zerkalo [--device /dev/video0] [--size 1280x720] [--fps 30] [--mode blocks|ascii|braille|shade|edge|dither|quadrant] [--list-devices] [--debug] [--no-color] [--no-mirror]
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
- `e` / `E` — edge sensitivity down/up (for `edge` mode)
- `t` — cycle presets (`natural` -> `night` -> `vivid` -> `art`)
- `s` — save the processed frame as a PPM screenshot in the current directory (filename shown in status)
- `r` — reset to the `natural` preset (mode/color/tuning)
- `h` — show/hide in-app help

`--debug` prints the negotiated camera format (size/stride/fourcc) to stderr once at startup.

## Test

```bash
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```
