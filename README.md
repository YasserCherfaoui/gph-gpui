# `gph-gpui` — Graphene Native Edition (GPUI)

Pure-Rust, **zero-WebView**, GPU-accelerated desktop app for **Graphene (`gph`)**, built on [`zed-industries/gpui`](https://github.com/zed-industries/gpui) (`0.3.0`) and wired to the exact same [`gph-core`](https://github.com/YasserCherfaoui/gph) engine used by `gph` and `gph-gui`.

You can open the exact same plain `.md` vault folder in `gph`, `gph-gui`, or `gph-gpui` with zero migration.

## Polyrepo Map

| Repository | Description |
| --- | --- |
| [`gph-docs`](https://github.com/YasserCherfaoui/gph-docs) | Specifications, ADRs (`001`–`004`), task breakdowns, and **user manuals** |
| [`gph`](https://github.com/YasserCherfaoui/gph) | Shared `gph-core` library crate + `gph` CLI & TUI binary |
| [`gph-gui`](https://github.com/YasserCherfaoui/gph-gui) | Tauri v2 + React/Vite + CodeMirror 6 desktop app |
| **`gph-gpui`** *(this repo)* | Pure-Rust, zero-WebView GPU-accelerated native desktop app (`gpui`) |

## Prerequisites

- **Rust** (stable, via `rustup`)
- Sibling checkout of `gph` at `../gph` (referenced by `Cargo.toml`)
- Note: `Cargo.toml` enables `gpui_platform` features **`["runtime_shaders", "font-kit"]`**:
  - `runtime_shaders` compiles Metal shaders at runtime on macOS (no separate Xcode `MetalToolchain` download required).
  - `font-kit` enables the native `AppleTextSystem` font renderer (without it, `gpui_platform_macos 0.3.0` uses a no-op text system and renders blank UI boxes).

## Build, Test & Run

```bash
# Build release binary
cargo build --release --locked

# Run unit tests (UTF-8 / Arabic / emoji editor buffer)
cargo test --locked

# Open an existing or new vault folder
./target/release/gph-gpui /path/to/your-vault

# Or run from inside a vault directory (auto-discovers .gph/)
./target/release/gph-gpui
```

> If no path is passed and no enclosing `.gph/` vault is found, `gph-gpui` initializes a default `./graphene-vault` folder in the current working directory.

## Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `Cmd/Ctrl+S` | Save active note and re-index `.gph/index.db` |
| `Cmd/Ctrl+K` | Focus instant FTS5 search input |
| `Cmd/Ctrl+D` | Open or create today's daily note |
| `Cmd/Ctrl+N` | Prompt to create a new note |
| `Arrow keys` / `Home` / `End` | Move cursor in editor |
| `Enter` / `Backspace` / `Delete` | Edit lines (UTF-8 char-safe) |
| `Esc` | Exit search or new-note input back to editor |

See the full user manual in [`gph-docs/manuals/gph-gpui.md`](https://github.com/YasserCherfaoui/gph-docs/blob/main/manuals/gph-gpui.md).

## License

MIT
