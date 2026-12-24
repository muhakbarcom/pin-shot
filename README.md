# Pin Shot for Windows

**English** · [Bahasa Indonesia](README.id.md)

A free, open-source screenshot tool for Windows (CleanShot X / Snipaste style). Capture an area, window or full screen, annotate it, then pin it on top of your other windows, copy it or save it. One portable `.exe` of about **230 KB**, no installer, no Electron, built natively with Rust and Direct2D.

**[Download for Windows](https://github.com/muhakbarcom/pin-shot/releases/latest/download/pin-shot.exe)** · [Website](https://muhakbarcom.github.io/pin-shot/)

![Annotating a screenshot with Pin Shot: box, pixelate, highlight, arrow, text and a beautify background](docs/demo.png)

## Features

- **Three capture modes**: an area you drag (`Alt + S`), the active window (`Alt + Shift + W`) or the full screen (`Alt + Shift + F`). In area mode, a single click picks the window under the pointer.
- **Pin to screen**: keep a screenshot floating above other windows. Drag it to move, scroll to zoom, `Ctrl` + scroll to change opacity, or drag the bottom-right corner to resize.
- **Quick annotations**: arrow, box, text, highlight and pixelate, with five colors, adjustable size, undo and redo.
- **Pixelate for private details**: each block is replaced by its average color in the copied, saved or pinned picture. Cover the text fully, and prefer cropping for passwords.
- **One-click beautify**: rounded corners, soft shadow and four gradient backgrounds.
- **Copy or quick save**: copies as a standard bitmap and PNG, or saves a timestamped PNG to a folder you choose.
- **Local only**: no networking, no account. **Start with Windows** is optional and off by default.

## Install

1. Download `pin-shot.exe` from Releases and place it in its own folder (e.g. `C:\Tools\PinShot\`).
2. Run `pin-shot.exe`. Because the binary is not code-signed yet, Windows SmartScreen may ask: choose **More info** → **Run anyway**.
3. Press **`Alt + S`**, or click the tray icon.

If another app already uses a shortcut, Pin Shot uses `Ctrl + Alt + S` / `W` / `F` instead. The tray menu shows the ones in use.

## Shortcuts

**While capturing**

| Shortcut | Action |
| --- | --- |
| `V` `A` `R` `T` `H` `B` | Move, Arrow, Box (rectangle), Text, Highlight, Pixelate (blur) |
| `1` to `5` | Color |
| Mouse wheel | Line and text size |
| `G` | Beautify: next background, then off |
| Arrow keys | Move the selection by 1 px (`Shift`: 10 px) |
| `Ctrl + Z` / `Ctrl + Y` | Undo / redo |
| `P` | Pin to screen |
| `Enter`, `Ctrl + C` or double-click | Copy (double-click works with the Move tool) |
| `Ctrl + S` | Save |
| `Esc` | Cancel |

While typing text, `Enter` finishes and `Shift + Enter` adds a line.

**On a pin**

| Shortcut | Action |
| --- | --- |
| Drag | Move |
| Mouse wheel, `+` / `-` | Zoom (`0` for actual size) |
| `Ctrl` + mouse wheel | Opacity |
| `Ctrl + C` / `Ctrl + S` | Copy / save |
| `Esc` or double-click | Close |
| Right-click | Menu |

## Where files go

Screenshots are saved to `Pictures\Pin Shot`. To change that, right-click the tray icon and pick **Choose Save Folder...**; the choice is kept in `data/config.txt` next to `pin-shot.exe`.

## Build from source

Requires [Rust](https://rustup.rs) with the Windows MSVC toolchain.

```powershell
cargo test
cargo build --release
```

Output binary: `target/release/pin-shot.exe`.

## Project structure

- `src/main.rs`: global shortcuts, tray icon and menu, notifications, single-instance guard.
- `src/capture.rs`: screen grabbing, window and monitor bounds.
- `src/editor.rs`: the frozen overlay for selecting and annotating.
- `src/toolbar.rs`: toolbar layout and drawing.
- `src/annotate.rs`: annotation shapes and the final picture.
- `src/beautify.rs`: gradient, shadow and rounded corners.
- `src/pin.rs`: always-on-top pinned pictures.
- `src/output.rs`: PNG, clipboard and saving.
- `src/canvas.rs`, `src/image.rs`, `src/geometry.rs`: drawing, pixel and rectangle helpers.
- `src/startup.rs`: Start with Windows (`HKCU\...\Run`).

## License

[MIT](LICENSE)
