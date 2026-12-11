# acli-zerkalo

`acli-zerkalo` — терминальное "зеркало" для Linux/V4L2: берёт живой поток с камеры и рисует его прямо в терминале разными режимами рендера.

Без веб-UI, без Electron, без внешнего видеостека — чистый Rust + V4L2 + `crossterm`.

## Что умеет

- **Живой capture** с V4L2-устройства (`/dev/video0` по умолчанию).
- **7 режимов рендера:** `blocks`, `ascii`, `braille`, `shade`, `edge`, `dither`, `quadrant`.
- **Управление на лету:** цвет, зеркало, зерно, FPS, пауза, пресеты, яркость/контраст/гамма, чувствительность границ.
- **Пресеты вида:** `natural`, `night`, `vivid`, `art`.
- **Скриншот кадра** в PPM (`s`) и встроенная справка (`h`).
- **Debug-режим** для проверки negotiated-формата камеры (size/stride/fourcc).

## Требования

- Linux с V4L2-камерой (`/dev/video0`)
- Rust toolchain (`cargo`, `rustc`)
- Debian/Ubuntu пакеты для сборки v4l:

```bash
sudo apt install pkg-config libv4l-dev
```

## Быстрый старт

```bash
cargo run --release -- --device /dev/video0
```

Полезные опции:

```bash
acli-zerkalo [--device /dev/video0] [--size 1280x720] [--fps 30] [--mode blocks|ascii|braille|shade|edge|dither|quadrant] [--list-devices] [--debug] [--no-color] [--no-mirror]
```

## Управление

| Клавиша | Действие |
|---|---|
| `q` / `Esc` | выход |
| `m` | переключить режим рендера |
| `c` | цвет вкл/выкл |
| `f` | горизонтальное зеркало |
| `+` / `-` | зерно грубее/мельче |
| `9` / `0` | FPS вниз/вверх |
| `p` | пауза/продолжить |
| `d` | пресет качества (`full/high/balanced/fast`) |
| `[` / `]` | яркость вниз/вверх |
| `,` / `.` | контраст вниз/вверх |
| `a` | авто-контраст |
| `g` / `G` | гамма вниз/вверх |
| `e` / `E` | чувствительность границ (`edge`) |
| `t` | пресет (`natural/night/vivid/art`) |
| `s` | сохранить кадр в PPM |
| `r` | сброс к `natural` |
| `h` | показать/скрыть help |

## Структура

```text
src/
  app.rs      # состояние приложения и обработка клавиш
  capture.rs  # захват кадров через V4L2
  frame.rs    # обработка кадра
  render.rs   # терминальный рендеринг режимов
  config.rs   # CLI/конфигурация
  main.rs     # точка входа
```

## Проверка

```bash
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```
