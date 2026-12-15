# Desktop Control

Cross-platform computer use for the Companion avatar: move and click the
mouse, type and press shortcuts, take screenshots, list/focus windows, read
the accessibility tree, find text with OCR, use the clipboard and wait for UI
changes.

This is a separate plugin from the bundled `computer-use` plugin; both can be
installed at the same time.

## Tools

| Group | Tool | What it does |
|---|---|---|
| Mouse | `mouse_move` | Move to an absolute screen point (optionally animated) |
| Mouse | `mouse_click` | Click left/right/middle, optional position and click count |
| Mouse | `mouse_drag` | Press, drag to a point, release |
| Mouse | `mouse_scroll` | Wheel scroll horizontally/vertically |
| Keyboard | `type_text` | Type text into the focused control |
| Keyboard | `press_key` | Press a key with modifiers (e.g. `c` + `meta`) |
| Screen | `screenshot` | Capture all displays (or one display/region) as an image |
| Screen | `list_displays` | Display ids, bounds in points, scale factors |
| Screen | `list_windows` | Window ids, apps, titles, bounds, focus state |
| Screen | `focus_window` | Bring a window/app to the front |
| Advanced | `get_accessibility_tree` | Indented AX tree with element references |
| Advanced | `click_element` | Press an element by reference |
| Advanced | `find_text` | OCR or AX text search, optional click |
| Advanced | `read_clipboard` / `write_clipboard` | Clipboard access |
| Advanced | `wait_for` | Wait for a window, text or screen change |

All coordinates are **screen points** (top-left origin across all displays).
Screenshots are returned in screen-point space (1 image pixel = 1 point) with
the capture origin in the text, so positions read from the image are directly
usable as mouse coordinates.

## Safety

- **Kill switch** rejects every action.
- **Ask before acting** (currently off by default; enable it in settings) shows
  a native confirmation dialog (AppleScript dialog on macOS, MessageBox on
  Windows, zenity/kdialog on Linux) for clicks, typing, shortcuts, drags and
  clipboard writes. When enabled, quit/force-quit style shortcuts always ask.
- **Blocked apps** are matched case-insensitively against the frontmost app and
  window title.
- **Rate limit** defaults to 60 actions per rolling minute.
- **Audit log** (`audit.jsonl` in the plugin data directory) records every tool
  call; typed text and clipboard writes are redacted by default.

Settings live in the plugin's data directory (`settings.json`) and are edited
from the Desktop Control settings tab.

## Permissions

- **macOS**: Screen Recording (screenshots/OCR) and Accessibility (input
  control + AX tree). The settings tab has Request buttons; macOS may require
  restarting the app after granting Accessibility.
- **Windows**: nothing special, except that elevated windows cannot be
  controlled unless the Companion app is elevated.
- **Linux**: X11 is supported. Wayland restricts synthetic input and window
  control; accessibility-tree tools are not implemented on Linux yet (use
  screenshots + OCR).

## Build

```sh
npm install                # editor types only; the build is self-contained
bash scripts/download-ocr-models.sh
companion-cli build . --out dist
```

This produces platform-specific zips in `dist/`. Import one through
**Settings → Plugins → Import plugin…**.

For local development, unpack the built package into the repo-root `plugins/`
directory (`app/plugins` symlinks to it) and restart the app.

## Layout

- `manifest.json` – plugin manifest
- `src/` – React settings tab, bundled to `frontend.js`
- `backend/` – Rust cdylib (`desktop_control_backend`)
  - `src/lib.rs` – plugin impl, tool definitions, dispatch
  - `src/tools/` – screen capture and window listing
  - `src/platform/` – per-OS accessibility, focus, permissions, approval
  - `src/{settings,safety,audit,geometry,input,ocr,clipboard}.rs`
- `scripts/download-ocr-models.sh` – fetches the `ocrs` models
