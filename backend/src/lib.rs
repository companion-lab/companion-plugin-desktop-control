//! Desktop Control backend for companion.
//!
//! Cross-platform computer use: mouse, keyboard, screenshots, window
//! management, accessibility tree, OCR text finding, clipboard and waits.
//! Every mutating action passes the policy in [`safety`] (kill switch,
//! blocked apps, rate limit, native approval) and is written to the audit log.

mod audit;
mod clipboard;
mod geometry;
mod input;
mod ocr;
mod platform;
mod safety;
mod settings;
mod tools;

use base64::Engine as _;
use companion_plugin_sdk::{export_plugin, Plugin, PluginCtx, ToolDef};
use parking_lot::Mutex;
use serde_json::{json, Value};
use settings::{ApprovalMode, Settings};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use safety::RateLimiter;
use tools::screen;

// ─── Tool definitions ───────────────────────────────────────────────────────

fn schema(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required })
}

fn tool_defs() -> Vec<ToolDef> {
    let td = |name: &str, description: &str, input_schema: Value| ToolDef {
        name: name.into(),
        description: description.into(),
        input_schema,
    };
    vec![
        td(
            "mouse_move",
            "- Move the pointer to a screen position.
- Use for hovering; use mouse_click to click.
- Prefer nx/ny fractions (0..1 of the display) when estimating from a Live/video or any downscaled frame: they are resolution independent. Use integer x/y screen points with a grid-labeled screenshot.",
            schema(
                json!({
                    "nx": { "type": "number", "description": "Relative X as a fraction 0..1 of the display width from the left. Preferred for video/Live frames." },
                    "ny": { "type": "number", "description": "Relative Y as a fraction 0..1 of the display height from the top. Preferred for video/Live frames." },
                    "display_id": { "type": "integer", "description": "Optional target display for nx/ny; default primary" },
                    "x": { "type": "integer", "description": "Screen X in points (with a grid-labeled screenshot)" },
                    "y": { "type": "integer", "description": "Screen Y in points" },
                    "duration_ms": { "type": "integer", "description": "Optional smooth-move duration; omit for instant" },
                }),
                &[],
            ),
        ),
        td(
            "mouse_click",
            "- Click a mouse button, optionally moving to a position first.
- `clicks` supports double/triple click.
- Prefer nx/ny fractions (0..1) when estimating from a Live/video or downscaled frame; use integer x/y screen points with a grid-labeled screenshot. Omit both to click at the current cursor.",
            schema(
                json!({
                    "nx": { "type": "number", "description": "Relative X as a fraction 0..1 of the display width from the left. Preferred for video/Live frames." },
                    "ny": { "type": "number", "description": "Relative Y as a fraction 0..1 of the display height from the top. Preferred for video/Live frames." },
                    "display_id": { "type": "integer", "description": "Optional target display for nx/ny; default primary" },
                    "x": { "type": "integer", "description": "Optional screen X in points" },
                    "y": { "type": "integer", "description": "Optional screen Y in points" },
                    "button": { "type": "string", "enum": ["left", "right", "middle"], "description": "Button; default left" },
                    "clicks": { "type": "integer", "description": "Click count 1-3; default 1" },
                }),
                &[],
            ),
        ),
        td(
            "mouse_drag",
            "- Press the button at the start point, move to the end point, release.
- Use for selecting text, moving sliders or drag-and-drop.
- Prefer from_nx/from_ny/to_nx/to_ny fractions (0..1) for video/Live frames; otherwise use integer from_x/from_y/to_x/to_y screen points.",
            schema(
                json!({
                    "from_nx": { "type": "number", "description": "Start relative X fraction 0..1" },
                    "from_ny": { "type": "number", "description": "Start relative Y fraction 0..1" },
                    "to_nx": { "type": "number", "description": "End relative X fraction 0..1" },
                    "to_ny": { "type": "number", "description": "End relative Y fraction 0..1" },
                    "display_id": { "type": "integer", "description": "Optional target display for fraction coords; default primary" },
                    "from_x": { "type": "integer", "description": "Start X in points" },
                    "from_y": { "type": "integer", "description": "Start Y in points" },
                    "to_x": { "type": "integer", "description": "End X in points" },
                    "to_y": { "type": "integer", "description": "End Y in points" },
                    "button": { "type": "string", "enum": ["left", "right", "middle"], "description": "Button; default left" },
                    "duration_ms": { "type": "integer", "description": "Drag duration; default 300" },
                }),
                &[],
            ),
        ),
        td(
            "mouse_scroll",
            "- Scroll the wheel. Positive `dy` scrolls down, positive `dx` scrolls right.
- Optionally moves to (x, y) first.",
            schema(
                json!({
                    "dx": { "type": "integer", "description": "Horizontal scroll amount; default 0" },
                    "dy": { "type": "integer", "description": "Vertical scroll amount; positive scrolls down" },
                    "nx": { "type": "number", "description": "Optional relative X fraction 0..1 to move to first (video/Live frames)" },
                    "ny": { "type": "number", "description": "Optional relative Y fraction 0..1 to move to first" },
                    "x": { "type": "integer", "description": "Optional X in points to move to first" },
                    "y": { "type": "integer", "description": "Optional Y in points to move to first" },
                }),
                &[],
            ),
        ),
        td(
            "type_text",
            "- Type text into the focused control as if from the keyboard.
- Click or focus the target field first. Use press_key for shortcuts.",
            schema(
                json!({
                    "text": { "type": "string", "description": "Text to type" },
                    "interval_ms": { "type": "integer", "description": "Optional delay per character" },
                }),
                &["text"],
            ),
        ),
        td(
            "press_key",
            "- Press one key, optionally with modifiers held (e.g. key \"c\" + [\"meta\"] to copy).
- Modifier names: meta/cmd/command, ctrl/control, shift, alt/option.
- Key names: a single character, enter, tab, escape, space, backspace, delete, arrows, home, end, pageup, pagedown, f1-f12.",
            schema(
                json!({
                    "key": { "type": "string", "description": "Key name or single character" },
                    "modifiers": { "type": "array", "items": { "type": "string" }, "description": "Modifiers held during the key press" },
                }),
                &["key"],
            ),
        ),
        td(
            "screenshot",
            "- Capture a display or a region and return it as an image plus geometry text.
- The image is in screen-point space (1 image pixel = 1 point); mouse tools take the same coordinates.
- Vision-capable models should inspect the image directly and pass include_text=false to skip local OCR. Keep include_text=true only for text-only models that receive the image omitted.
- Use before clicking when you need to see the current screen.",
            schema(
                json!({
                    "display": { "type": "integer", "description": "Optional display id from list_displays; capture just that display" },
                    "all_displays": { "type": "boolean", "description": "Capture every display in one image (default true; ignored when display or region is given)" },
                    "region": {
                        "type": "object",
                        "description": "Optional region in absolute screen points",
                        "properties": {
                            "x": { "type": "integer" },
                            "y": { "type": "integer" },
                            "width": { "type": "integer" },
                            "height": { "type": "integer" },
                        },
                        "required": ["x", "y", "width", "height"],
                    },
                    "format": { "type": "string", "enum": ["jpeg", "png"], "description": "Image format; default jpeg" },
                    "grid": { "type": "boolean", "description": "Overlay a coordinate grid labeled in screen points (default true)" },
                    "include_text": { "type": "boolean", "description": "Append a local OCR text excerpt (default true). Vision models can set false; text-only models should leave true." },
                }),
                &[],
            ),
        ),
        td(
            "list_displays",
            "- List displays with their ids, logical bounds in points and scale factors.
- Use to pick a display for screenshot or to understand multi-monitor coordinates.",
            schema(json!({}), &[]),
        ),
        td(
            "list_windows",
            "- List visible windows with id, app, title, bounds in points, focus and minimized state.
- Use before focus_window or to find a window id for the accessibility tree.",
            schema(json!({}), &[]),
        ),
        td(
            "focus_window",
            "- Bring a window or app to the front. Give a window id, or an app name and/or title substring.",
            schema(
                json!({
                    "window_id": { "type": "integer", "description": "Window id from list_windows" },
                    "app": { "type": "string", "description": "Application name, e.g. Safari" },
                    "title": { "type": "string", "description": "Window title substring to raise" },
                }),
                &[],
            ),
        ),
        td(
            "get_accessibility_tree",
            "- Return the accessibility tree of the frontmost app (or a window) as indented text.
- Each line ends with an element reference like `ax:<pid>:<path>`. Pass it to click_element.
- Prefer this over pixel coordinates for buttons, fields and menus.",
            schema(
                json!({
                    "window_id": { "type": "integer", "description": "Optional window id; default frontmost app" },
                    "max_depth": { "type": "integer", "description": "Tree depth 1-12; default 6" },
                    "max_nodes": { "type": "integer", "description": "Node cap 1-800; default 300" },
                }),
                &[],
            ),
        ),
        td(
            "click_element",
            "- Press an accessibility element by its reference from get_accessibility_tree.
- More reliable than pixel clicks for standard UI controls.",
            schema(
                json!({
                    "element_ref": { "type": "string", "description": "Reference like ax:1234:0/2/1" },
                    "action": { "type": "string", "enum": ["press"], "description": "Action; only press is supported" },
                }),
                &["element_ref"],
            ),
        ),
        td(
            "find_text",
            "- Find text on screen. By default uses OCR over a screenshot; with use_ocr=false it searches the accessibility tree.
- `query` is the visible label or a short substring, not the user's full sentence. For \"Click Connect on Cloudflare\", query `Connect`.
- Returns matches with screen-point coordinates; exact label matches are sorted first. Set click=true to activate the best match; for OCR this clicks its center, and for use_ocr=false it presses the Accessibility element.
- For icon-only controls such as Play/Pause or media buttons, try use_ocr=false with click=true so Accessibility can press the named element. get_accessibility_tree + click_element is the manual fallback.
- Vision-capable models should prefer screenshot visual reasoning and direct mouse actions only for custom/canvas controls; use find_text/OCR/Accessibility for visible labels and standard app controls.",
            schema(
                json!({
                    "query": { "type": "string", "description": "Visible label or short substring to find (case-insensitive); not the full instruction" },
                    "window_id": { "type": "integer", "description": "Optional window id to search instead of the primary display" },
                    "use_ocr": { "type": "boolean", "description": "true (default) = OCR; false = accessibility tree text" },
                    "click": { "type": "boolean", "description": "Click the best/exact match; default false" },
                }),
                &["query"],
            ),
        ),
        td(
            "read_clipboard",
            "- Read the current clipboard text.",
            schema(json!({}), &[]),
        ),
        td(
            "write_clipboard",
            "- Replace the clipboard with the given text (use with press_key to paste).",
            schema(
                json!({ "text": { "type": "string", "description": "Text to place on the clipboard" } }),
                &["text"],
            ),
        ),
        td(
            "wait_for",
            "- Poll until a condition is true or the timeout (max 60 s) expires.
- condition: window (title/app contains value), text (accessibility tree contains value) or screen_change (pixels changed).
- Returns matched true/false plus what was seen. Use after opening an app or submitting a form.",
            schema(
                json!({
                    "condition": { "type": "string", "enum": ["window", "text", "screen_change"], "description": "What to wait for" },
                    "value": { "type": "string", "description": "Substring for window/text conditions" },
                    "timeout_ms": { "type": "integer", "description": "Timeout; default 10000, max 60000" },
                    "interval_ms": { "type": "integer", "description": "Poll interval; default 500" },
                }),
                &["condition"],
            ),
        ),
    ]
}

// ─── Plugin ─────────────────────────────────────────────────────────────────

pub struct DesktopControl {
    ctx: Option<PluginCtx>,
    data_dir: PathBuf,
    plugin_dir: PathBuf,
    settings: Mutex<Settings>,
    rate: Mutex<RateLimiter>,
    ocr: Mutex<Option<ocr::Ocr>>,
}

impl DesktopControl {
    pub fn new() -> Self {
        DesktopControl {
            ctx: None,
            data_dir: PathBuf::new(),
            plugin_dir: PathBuf::new(),
            settings: Mutex::new(Settings::default()),
            rate: Mutex::new(RateLimiter::default()),
            ocr: Mutex::new(None),
        }
    }

    fn settings(&self) -> Settings {
        self.settings.lock().clone()
    }

    fn save_settings(&self, settings: &Settings) -> Result<(), String> {
        settings.save(&self.data_dir)?;
        *self.settings.lock() = settings.clone();
        if let Some(ctx) = &self.ctx {
            ctx.emit("desktop-control-changed", &Value::Null);
        }
        Ok(())
    }

    /// Policy gate for mutating tools.
    fn guard(&self, tool: &str, args: &Value) -> Result<(), String> {
        let s = self.settings();

        if is_input_tool(tool) {
            let permissions = platform::permission_status();
            if permissions["accessibility"] == Value::Bool(false) {
                return Err(
                    "Accessibility permission is not granted. Enable Companion in System Settings → Privacy & Security → Accessibility, then retry."
                        .into(),
                );
            }
        }

        let app = platform::frontmost_app();
        let app_name = app.as_ref().map(|a| a.name.clone()).unwrap_or_default();
        let title = app
            .as_ref()
            .and_then(|a| a.title.clone())
            .unwrap_or_default();
        if let Some(blocked) = safety::is_blocked(&s.blocked_apps, &app_name, &title) {
            return Err(format!(
                "{app_name:?} is blocked by Desktop Control settings (matched {blocked:?})"
            ));
        }

        self.rate.lock().check(s.max_actions_per_minute)?;

        let dangerous = tool == "press_key"
            && safety::is_dangerous_shortcut(
                args["key"].as_str().unwrap_or(""),
                &args["modifiers"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(str::to_string))
                            .collect::<Vec<String>>()
                    })
                    .unwrap_or_default(),
            );

        // With approval_mode=never the user asked for no OS popups at all,
        // including the always-ask shortcut list.
        let needs_ask =
            s.approval_mode == ApprovalMode::Ask && (dangerous || is_mutating(tool));
        if needs_ask {
            let summary = safety::approval_summary(tool, args);
            if !platform::confirm(&summary) {
                return Err("action denied by the user".into());
            }
        }
        Ok(())
    }

    fn handle_tool(&self, payload: &Value) -> Result<Value, String> {
        let name = payload["name"].as_str().unwrap_or_default();
        let args = payload.get("args").cloned().unwrap_or(Value::Null);
        let s = self.settings();

        let result = if s.kill_switch {
            Err("Desktop Control kill switch is enabled".to_string())
        } else {
            self.dispatch(name, &args)
        };

        let mut audit_args = redact_args(name, &args, s.redact_typed_text);
        // Record where the pointer actually ended up for mouse actions: the
        // difference between requested and actual is what separates a bad
        // coordinate mapping from an event-posting bug.
        if result.is_ok() && matches!(name, "mouse_move" | "mouse_click" | "mouse_drag") {
            if let (Ok((x, y)), Some(obj)) = (input::cursor_position(), audit_args.as_object_mut()) {
                obj.insert("cursor_after".into(), json!([x, y]));
            }
        }
        match &result {
            Ok(_) => audit::append(&self.data_dir, s.audit_enabled, name, audit_args, "ok", None),
            Err(e) => audit::append(
                &self.data_dir,
                s.audit_enabled,
                name,
                audit_args,
                "error",
                Some(e),
            ),
        }
        result
    }

    fn dispatch(&self, name: &str, args: &Value) -> Result<Value, String> {
        match name {
            "mouse_move" => {
                self.guard(name, args)?;
                let (x, y) =
                    resolve_endpoint(args, "nx", "ny", "x", "y", true)?.expect("required");
                input::move_mouse(x, y, args["duration_ms"].as_u64())?;
                Ok(with_state(json!({ "moved_to": [x, y] })))
            }
            "mouse_click" => {
                self.guard(name, args)?;
                let (x, y) = match resolve_endpoint(args, "nx", "ny", "x", "y", false)? {
                    Some((x, y)) => (Some(x), Some(y)),
                    None => (None, None),
                };
                let button = args["button"].as_str().unwrap_or("left");
                let clicks = args["clicks"].as_u64().unwrap_or(1).clamp(1, 3) as u32;
                input::click(x, y, button, clicks)?;
                Ok(with_state(
                    json!({ "clicked": button, "clicks": clicks, "at": [x, y] }),
                ))
            }
            "mouse_drag" => {
                self.guard(name, args)?;
                let from = resolve_endpoint(
                    args,
                    "from_nx",
                    "from_ny",
                    "from_x",
                    "from_y",
                    true,
                )?
                .expect("required");
                let to = resolve_endpoint(
                    args,
                    "to_nx",
                    "to_ny",
                    "to_x",
                    "to_y",
                    true,
                )?
                .expect("required");
                input::drag(
                    from,
                    to,
                    args["button"].as_str().unwrap_or("left"),
                    args["duration_ms"].as_u64(),
                )?;
                Ok(with_state(json!({ "dragged": true, "from": from, "to": to })))
            }
            "mouse_scroll" => {
                self.guard(name, args)?;
                if let Some((x, y)) =
                    resolve_endpoint(args, "nx", "ny", "x", "y", false)?
                {
                    input::move_mouse(x, y, None)?;
                }
                let dx = args["dx"].as_i64().unwrap_or(0) as i32;
                let dy = args["dy"].as_i64().unwrap_or(0) as i32;
                input::scroll(dx, dy)?;
                Ok(json!({ "scrolled": [dx, dy] }))
            }
            "type_text" => {
                self.guard(name, args)?;
                let text = args["text"]
                    .as_str()
                    .ok_or("text is required")?;
                input::type_text(text, args["interval_ms"].as_u64())?;
                Ok(with_state(
                    json!({ "typed_chars": text.chars().count() }),
                ))
            }
            "press_key" => {
                self.guard(name, args)?;
                let key = args["key"].as_str().ok_or("key is required")?;
                let modifiers: Vec<String> = args["modifiers"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                input::press_key(key, &modifiers)?;
                Ok(with_state(
                    json!({ "pressed": key, "modifiers": modifiers }),
                ))
            }
            "screenshot" => self.screenshot(args),
            "list_displays" => Ok(json!({ "displays": geometry::list_displays()? })),
            "list_windows" => Ok(json!({ "windows": screen::list_windows()? })),
            "focus_window" => {
                self.guard(name, args)?;
                let message = platform::focus_window(
                    args["window_id"].as_u64().map(|v| v as u32),
                    args["app"].as_str(),
                    args["title"].as_str(),
                )?;
                Ok(Value::String(message))
            }
            "get_accessibility_tree" => {
                let tree = platform::accessibility_tree(
                    args["window_id"].as_u64().map(|v| v as u32),
                    args["max_depth"].as_u64().unwrap_or(6) as usize,
                    args["max_nodes"].as_u64().unwrap_or(300) as usize,
                )?;
                Ok(Value::String(tree))
            }
            "click_element" => {
                self.guard(name, args)?;
                let element_ref = args["element_ref"]
                    .as_str()
                    .ok_or("element_ref is required")?;
                Ok(Value::String(platform::press_element(element_ref)?))
            }
            "find_text" => self.find_text(args),
            "read_clipboard" => Ok(Value::String(clipboard::read()?)),
            "write_clipboard" => {
                self.guard(name, args)?;
                let text = args["text"].as_str().ok_or("text is required")?;
                clipboard::write(text)?;
                Ok(json!({ "written_chars": text.chars().count() }))
            }
            "wait_for" => self.wait_for(args),
            other => Err(format!("unknown tool: {other}")),
        }
    }

    /// Screenshot plus a short OCR excerpt in the text field, so text-only
    /// channels (Gemini Live function responses) still get screen feedback.
    fn screenshot(&self, args: &Value) -> Result<Value, String> {
        let capture = screen::capture(args)?;
        let mut shot =
            screen::encode_capture(&capture, args["format"].as_str().unwrap_or("jpeg"))?;
        if !args["include_text"].as_bool().unwrap_or(true) {
            return Ok(shot);
        }
        // OCR the native-resolution capture: the image handed to the model is
        // scaled to screen points and would lose small text. Missing models or
        // an OCR failure must never break a capture.
        let ocr_result = self.with_ocr(|engine| {
            let mut all = Vec::new();
            for image in &capture.ocr_images {
                all.extend(engine.find(image, "")?);
            }
            Ok(all)
        });
        let matches = match ocr_result {
            Ok(matches) => matches,
            Err(error) => {
                self.log_warn(&format!("screenshot OCR failed: {error}"));
                return Ok(shot);
            }
        };
        self.log_info(&format!(
            "screenshot OCR: {} line(s) from {} image(s)",
            matches.len(),
            capture.ocr_images.len()
        ));
        let mut excerpt = matches
            .iter()
            .map(|m| m.text.trim())
            .filter(|t| !t.is_empty())
            .take(20)
            .collect::<Vec<_>>()
            .join("\n");
        if excerpt.is_empty() {
            return Ok(shot);
        }
        const MAX_CHARS: usize = 1500;
        if excerpt.chars().count() > MAX_CHARS {
            excerpt = excerpt.chars().take(MAX_CHARS).collect::<String>() + "…";
        }
        self.log_info(&format!("screenshot OCR excerpt:\n{excerpt}"));
        let text = shot["companion_media"]["text"]
            .as_str()
            .unwrap_or("")
            .to_string();
        shot["companion_media"]["text"] =
            Value::String(format!("{text}\n\nVisible text (OCR):\n{excerpt}"));
        Ok(shot)
    }

    fn find_text(&self, args: &Value) -> Result<Value, String> {
        let query = args["query"].as_str().ok_or("query is required")?;
        let needle_text = query.trim();
        let needle = needle_text.to_lowercase();
        let window_id = args["window_id"].as_u64().map(|v| v as u32);
        let use_ocr = args["use_ocr"].as_bool().unwrap_or(true);
        let click = args["click"].as_bool().unwrap_or(false);

        if !use_ocr {
            let tree = platform::accessibility_tree(window_id, 10, 800)?;
            let matches: Vec<&str> = tree
                .lines()
                .filter(|line| line.to_lowercase().contains(&needle))
                .collect();

            let mut response = json!({
                "source": "accessibility",
                "query": needle_text,
                "matches": matches,
            });

            if click {
                let best = matches
                    .iter()
                    .min_by_key(|line| ax_match_rank(line, &needle))
                    .copied();
                let element_ref = best.and_then(extract_ax_ref);

                match (best, element_ref) {
                    (Some(line), Some(element_ref)) => {
                        self.log_info(&format!(
                            "find_text AX click: query={query:?} ref={element_ref} line={}",
                            line.trim()
                        ));
                        self.guard(
                            "click_element",
                            &json!({ "element_ref": element_ref }),
                        )?;
                        let pressed = platform::press_element(&element_ref)?;
                        response["clicked"] = json!(true);
                        response["element_ref"] = json!(element_ref);
                        response["matched_line"] = json!(line.trim());
                        response["result"] = json!(pressed);
                    }
                    _ => {
                        response["clicked"] = json!(false);
                        response["click_error"] = json!(
                            "No pressable Accessibility element reference matched; use get_accessibility_tree/click_element or OCR/coordinate fallback."
                        );
                    }
                }
            }

            return Ok(response);
        }

        self.log_info(&format!(
            "find_text OCR start: query={query:?} window_id={window_id:?} use_ocr={use_ocr} click={click}"
        ));

        let displays = geometry::list_displays()?;
        let (image, origin_x, origin_y, scale, display_id, display_name) = match window_id {
            Some(id) => {
                let window = screen::list_windows()?
                    .into_iter()
                    .find(|w| w.id == id)
                    .ok_or_else(|| format!("no window with id {id}"))?;
                let display = geometry::display_containing(&displays, window.x, window.y)
                    .unwrap_or_else(|| geometry::primary_display(&displays));
                (
                    screen::capture_window_pixels(id)?,
                    window.x,
                    window.y,
                    display.scale_factor.max(1.0),
                    display.id,
                    display.name.clone(),
                )
            }
            None => {
                let display = screen::frontmost_display(&displays)
                    .unwrap_or_else(|| geometry::primary_display(&displays));
                let monitor = xcap::Monitor::all()
                    .map_err(|e| format!("displays: {e}"))?
                    .into_iter()
                    .find(|m| m.id().ok() == Some(display.id))
                    .ok_or("primary display disappeared")?;
                (
                    monitor.capture_image().map_err(|e| format!("capture: {e}"))?,
                    display.x,
                    display.y,
                    display.scale_factor.max(1.0),
                    display.id,
                    display.name.clone(),
                )
            }
        };

        self.log_info(&format!(
            "find_text OCR capture: display={display_id} ({display_name:?}), {}x{} px, origin=({origin_x},{origin_y}), scale={scale:.2}",
            image.width(),
            image.height()
        ));

        let matches = self.with_ocr(|engine| engine.find(&image, needle_text))?;
        let mut results: Vec<Value> = matches
            .iter()
            .map(|m| {
                let cx = ((m.bbox.0 + m.bbox.2) as f64 / 2.0) / scale as f64 + origin_x as f64;
                let cy = ((m.bbox.1 + m.bbox.3) as f64 / 2.0) / scale as f64 + origin_y as f64;
                json!({
                    "text": m.text,
                    "x": cx.round() as i32,
                    "y": cy.round() as i32,
                })
            })
            .collect();

        results.sort_by(|a, b| {
            let rank = |value: &Value| {
                let text = value["text"]
                    .as_str()
                    .unwrap_or("")
                    .trim()
                    .to_lowercase();
                if text == needle {
                    0
                } else if text.starts_with(needle.as_str()) {
                    1
                } else {
                    2
                }
            };
            rank(a).cmp(&rank(b))
        });

        self.log_info(&format!(
            "find_text OCR results: {} match(es) for {query:?}",
            results.len()
        ));
        for (index, m) in results.iter().enumerate() {
            self.log_info(&format!(
                "find_text OCR match[{index}]: text={:?} x={} y={}",
                m["text"].as_str().unwrap_or(""),
                m["x"],
                m["y"]
            ));
        }

        if click {
            match results.first() {
                Some(first) => {
                    let x = first["x"].as_i64().unwrap_or(0) as i32;
                    let y = first["y"].as_i64().unwrap_or(0) as i32;
                    self.log_info(&format!("find_text OCR click: first match at ({x},{y})"));
                    self.guard("mouse_click", &json!({ "x": x, "y": y }))?;
                    input::click(Some(x), Some(y), "left", 1)?;
                }
                None => self.log_warn("find_text OCR click requested but no matches were found"),
            }
        }

        Ok(json!({ "source": "ocr", "matches": results }))
    }

    /// OCR an image uploaded from the settings UI.
    ///
    /// The returned `nx`/`ny` values are the match center as fractions of the
    /// uploaded image. For a full-display screenshot they can be passed
    /// directly to `mouse_move` with the selected `display_id`; cropped images
    /// need explicit origin/scale mapping.
    fn ocr_image(&self, payload: &Value) -> Result<Value, String> {
        let data_url = payload["image_base64"]
            .as_str()
            .ok_or("image_base64 is required")?;
        let query = payload["query"].as_str().unwrap_or("");
        let display_id = payload["display_id"].as_u64().map(|v| v as u32);

        let encoded = data_url.split(',').next_back().unwrap_or(data_url).trim();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|e| format!("decode image_base64: {e}"))?;
        let image = image::load_from_memory(&bytes)
            .map_err(|e| format!("load uploaded image: {e}"))?
            .to_rgba8();
        let (width, height) = image.dimensions();
        if width == 0 || height == 0 {
            return Err("uploaded image has empty dimensions".into());
        }

        self.log_info(&format!(
            "ocr_image request: {width}x{height}, {} image bytes, query={query:?}, display_id={display_id:?}",
            bytes.len()
        ));

        let matches = self.with_ocr(|engine| engine.find(&image, query))?;
        let results: Vec<Value> = matches
            .iter()
            .map(|m| {
                let center_x = (m.bbox.0 + m.bbox.2) as f64 / 2.0;
                let center_y = (m.bbox.1 + m.bbox.3) as f64 / 2.0;
                let nx = (center_x / width as f64).clamp(0.0, 1.0);
                let ny = (center_y / height as f64).clamp(0.0, 1.0);
                json!({
                    "text": m.text,
                    "bbox_px": [m.bbox.0, m.bbox.1, m.bbox.2, m.bbox.3],
                    "center_px": [center_x.round() as i64, center_y.round() as i64],
                    "nx": nx,
                    "ny": ny,
                })
            })
            .collect();

        self.log_info(&format!(
            "ocr_image results: {} match(es) for {query:?}",
            results.len()
        ));

        Ok(json!({
            "image_size": [width, height],
            "display_id": display_id,
            "matches": results,
        }))
    }

    fn with_ocr<T>(&self, f: impl FnOnce(&ocr::Ocr) -> Result<T, String>) -> Result<T, String> {
        let mut guard = self.ocr.lock();
        if guard.is_none() {
            let assets_dir = ocr::assets_dir(&self.plugin_dir);
            self.log_info(&format!("loading OCR models from {}", assets_dir.display()));
            let engine = ocr::Ocr::load(&assets_dir).map_err(|error| {
                self.log_warn(&format!("OCR engine load failed: {error}"));
                error
            })?;
            *guard = Some(engine);
            self.log_info("OCR engine ready");
        }
        f(guard.as_ref().expect("ocr initialized"))
    }

    fn log_info(&self, message: &str) {
        match &self.ctx {
            Some(ctx) => ctx.info(message),
            None => eprintln!("[desktop-control] {message}"),
        }
    }

    fn log_warn(&self, message: &str) {
        match &self.ctx {
            Some(ctx) => ctx.warn(message),
            None => eprintln!("[desktop-control] WARN: {message}"),
        }
    }

    fn wait_for(&self, args: &Value) -> Result<Value, String> {
        let condition = args["condition"].as_str().unwrap_or("");
        if !matches!(condition, "window" | "text" | "screen_change") {
            return Err("condition must be window, text or screen_change".into());
        }
        let value = args["value"].as_str().unwrap_or("").to_lowercase();
        let timeout = args["timeout_ms"].as_u64().unwrap_or(10_000).min(60_000);
        let interval = args["interval_ms"].as_u64().unwrap_or(500).clamp(100, 5_000);
        let started = Instant::now();
        let deadline = started + Duration::from_millis(timeout);
        let mut baseline: Option<u64> = None;

        loop {
            match condition {
                "window" => {
                    let windows = screen::list_windows()?;
                    if let Some(w) = windows.iter().find(|w| {
                        value.is_empty()
                            || w.title.to_lowercase().contains(&value)
                            || w.app.to_lowercase().contains(&value)
                    }) {
                        return Ok(json!({
                            "matched": true,
                            "window": w,
                            "elapsed_ms": started.elapsed().as_millis() as u64,
                        }));
                    }
                }
                "text" => {
                    let tree = platform::accessibility_tree(None, 10, 800).unwrap_or_default();
                    if tree.to_lowercase().contains(&value) {
                        return Ok(json!({
                            "matched": true,
                            "elapsed_ms": started.elapsed().as_millis() as u64,
                        }));
                    }
                }
                "screen_change" => {
                    let displays = geometry::list_displays()?;
                    let display = geometry::primary_display(&displays);
                    let monitor = xcap::Monitor::all()
                        .map_err(|e| format!("displays: {e}"))?
                        .into_iter()
                        .find(|m| m.id().ok() == Some(display.id))
                        .ok_or("primary display disappeared")?;
                    let image = monitor.capture_image().map_err(|e| format!("capture: {e}"))?;
                    let mut hasher = DefaultHasher::new();
                    image.as_raw().hash(&mut hasher);
                    let hash = hasher.finish();
                    match baseline {
                        None => baseline = Some(hash),
                        Some(previous) if previous != hash => {
                            return Ok(json!({
                                "matched": true,
                                "elapsed_ms": started.elapsed().as_millis() as u64,
                            }));
                        }
                        _ => {}
                    }
                }
                _ => unreachable!(),
            }
            if Instant::now() >= deadline {
                return Ok(json!({
                    "matched": false,
                    "elapsed_ms": started.elapsed().as_millis() as u64,
                }));
            }
            std::thread::sleep(Duration::from_millis(interval));
        }
    }

    fn handle_settings_method(&self, method: &str, payload: &Value) -> Result<Value, String> {
        match method {
            "desktop-control.ping" => Ok(json!({ "pong": true })),
            "desktop-control.get_settings" => Ok(serde_json::to_value(self.settings()).unwrap()),
            "desktop-control.set_settings" => {
                let mut current = serde_json::to_value(self.settings()).unwrap();
                if let (Some(current), Some(patch)) = (current.as_object_mut(), payload.as_object()) {
                    for (k, v) in patch {
                        current.insert(k.clone(), v.clone());
                    }
                }
                let updated: Settings = serde_json::from_value(current)
                    .map_err(|e| format!("invalid settings: {e}"))?;
                self.save_settings(&updated)?;
                Ok(serde_json::to_value(updated).unwrap())
            }
            "desktop-control.kill_switch" => {
                let enabled = payload["enabled"].as_bool().unwrap_or(true);
                let mut s = self.settings();
                s.kill_switch = enabled;
                self.save_settings(&s)?;
                Ok(json!({ "kill_switch": enabled }))
            }
            "desktop-control.audit_tail" => {
                let limit = payload["limit"].as_u64().unwrap_or(50).min(500) as usize;
                Ok(json!({ "entries": audit::tail(&self.data_dir, limit) }))
            }
            "desktop-control.audit_clear" => {
                audit::clear(&self.data_dir)?;
                Ok(json!({ "cleared": true }))
            }
            "desktop-control.permission_status" => Ok(platform::permission_status()),
            "desktop-control.request_screen" => Ok(platform::request_screen_permission()),
            "desktop-control.request_accessibility" => {
                Ok(platform::request_accessibility_permission())
            }
            "desktop-control.ocr_image" => self.ocr_image(&payload),
            other => Err(format!("unknown method: {other}")),
        }
    }
}

fn is_input_tool(tool: &str) -> bool {
    matches!(
        tool,
        "mouse_move"
            | "mouse_click"
            | "mouse_drag"
            | "mouse_scroll"
            | "type_text"
            | "press_key"
            | "click_element"
    )
}

fn is_mutating(tool: &str) -> bool {
    matches!(
        tool,
        "mouse_move"
            | "mouse_click"
            | "mouse_drag"
            | "mouse_scroll"
            | "type_text"
            | "press_key"
            | "focus_window"
            | "click_element"
            | "write_clipboard"
    )
}

/// What the desktop looks like right after an action: the model needs this to
/// decide the next step when images are not delivered (e.g. Live voice).
fn after_state() -> Value {
    let app = platform::frontmost_app();
    let cursor = input::cursor_position().ok();
    json!({
        "frontmost_app": app.as_ref().map(|a| a.name.clone()).unwrap_or_default(),
        "frontmost_window": app.and_then(|a| a.title).unwrap_or_default(),
        "cursor_x": cursor.map(|c| c.0),
        "cursor_y": cursor.map(|c| c.1),
    })
}

fn with_state(mut value: Value) -> Value {
    if let (Some(obj), Value::Object(state)) = (value.as_object_mut(), after_state()) {
        for (k, v) in state {
            obj.insert(k, v);
        }
    }
    value
}

fn arg_i32(args: &Value, key: &str) -> Result<i32, String> {
    args[key]
        .as_i64()
        .map(|v| v as i32)
        .ok_or_else(|| format!("{key} is required (integer)"))
}

fn arg_display_id(args: &Value) -> Option<u32> {
    args.get("display_id")
        .and_then(|v| v.as_u64())
        .map(|v| v as u32)
}

/// Resolve one (x, y) endpoint.
///
/// Relative fraction keys (`fx`, `fy`, e.g. `nx`/`ny` or `from_nx`/`from_ny`)
/// take precedence and are mapped to absolute screen points on the target
/// display. Otherwise integer keys (`ix`, `iy`) are used.
///
/// `required = false` yields `None` when no position was supplied (a click at
/// the current cursor). `required = true` errors with the standard messages.
fn resolve_endpoint(
    args: &Value,
    fx: &str,
    fy: &str,
    ix: &str,
    iy: &str,
    required: bool,
) -> Result<Option<(i32, i32)>, String> {
    let nx = args.get(fx).and_then(|v| v.as_f64());
    let ny = args.get(fy).and_then(|v| v.as_f64());
    if let (Some(nx), Some(ny)) = (nx, ny) {
        let displays = geometry::list_displays()?;
        let display =
            geometry::display_by_id_or_primary(&displays, arg_display_id(args));
        return Ok(Some(geometry::fraction_to_point(display, nx, ny)));
    }

    let x = args.get(ix).and_then(|v| v.as_f64());
    let y = args.get(iy).and_then(|v| v.as_f64());
    match (x, y) {
        (Some(x), Some(y)) => {
            let x = x.round() as i32;
            let y = y.round() as i32;
            // Best-effort bounds check: display enumeration is unavailable in
            // some headless test environments, where coordinate resolution must
            // remain pure. On real desktops this catches pixel/normalized mixups.
            if let Ok(displays) = geometry::list_displays() {
                if !displays.is_empty() {
                    let in_bounds = displays.iter().any(|d| {
                        let right = d.x + d.width as i32;
                        let bottom = d.y + d.height as i32;
                        x >= d.x && x <= right && y >= d.y && y <= bottom
                    });
                    if !in_bounds {
                        let bounds = displays
                            .iter()
                            .map(|d| {
                                let right = d.x + d.width as i32;
                                let bottom = d.y + d.height as i32;
                                format!(
                                    "display {}: x {}..{}, y {}..{}",
                                    d.id, d.x, right, d.y, bottom
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("; ");
                        return Err(format!(
                            "point ({x}, {y}) is outside every display bounds [{bounds}]. \
Use nx/ny fractions 0..1 from the screenshot, or read the labeled grid for absolute screen points."
                        ));
                    }
                }
            }
            Ok(Some((x, y)))
        }
        _ if required => {
            // Reuse the canonical integer-required errors.
            let _x = arg_i32(args, ix)?;
            let _y = arg_i32(args, iy)?;
            unreachable!("arg_i32 errors when the integer keys are missing")
        }
        _ => Ok(None),
    }
}

fn redact_args(tool: &str, args: &Value, redact: bool) -> Value {
    let mut out = args.clone();
    if redact && matches!(tool, "type_text" | "write_clipboard") {
        if out.get("text").is_some() {
            out["text"] = Value::String("[redacted]".into());
        }
    }
    out
}

/// Extract an `ax:<pid>:<path>` reference from an accessibility-tree line.
fn extract_ax_ref(line: &str) -> Option<String> {
    let start = line.rfind("ax:")?;
    let reference = line[start..]
        .trim()
        .trim_end_matches(']')
        .trim_end_matches(')')
        .trim_end_matches('"')
        .trim();
    if reference.is_empty() {
        None
    } else {
        Some(reference.to_string())
    }
}

/// Rank Accessibility matches so exact names win over broad substrings such as
/// `Playback` when the user asked for `Play`.
fn ax_match_rank(line: &str, needle: &str) -> u8 {
    let lower = line.to_lowercase();
    if let Some(start) = lower.find("name=\"") {
        let rest = &lower[start + 6..];
        if let Some(end) = rest.find('"') {
            let name = rest[..end].trim();
            if name == needle {
                return 0;
            }
            if name.starts_with(needle) {
                return 1;
            }
            if name.split_whitespace().any(|word| word == needle) {
                return 2;
            }
        }
    }

    if lower.contains(&format!("\"{needle}\"")) {
        0
    } else if lower.trim_start().starts_with(needle) {
        1
    } else {
        3
    }
}

impl Default for DesktopControl {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for DesktopControl {
    fn init(&mut self, ctx: PluginCtx) -> Result<(), String> {
        let data_dir = ctx.data_dir().ok_or("desktop-control: no data dir")?;
        self.plugin_dir = ctx.plugin_dir().unwrap_or_default();
        let settings = Settings::load(&data_dir);
        if let Err(e) = settings.save(&data_dir) {
            ctx.warn(&format!("desktop-control: could not persist settings: {e}"));
        }
        self.settings = Mutex::new(settings);
        self.data_dir = data_dir;
        ctx.info(&format!(
            "desktop-control ready on {}",
            platform::platform_name()
        ));
        self.ctx = Some(ctx);
        Ok(())
    }

    fn handle(&mut self, method: &str, payload: Value) -> Result<Value, String> {
        match method {
            "tool" => self.handle_tool(&payload),
            other => self.handle_settings_method(other, &payload),
        }
    }

    fn tools(&mut self) -> Vec<ToolDef> {
        tool_defs()
    }

    fn shutdown(&mut self) {}
}

export_plugin!(DesktopControl::new());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_resolves_integer_points_and_optional_missing() {
        let args = json!({ "x": 100, "y": 200 });
        let p = resolve_endpoint(&args, "nx", "ny", "x", "y", true)
            .unwrap()
            .expect("present");
        assert_eq!(p, (100, 200));

        // No position and not required -> click at current cursor.
        let args = json!({});
        assert_eq!(
            resolve_endpoint(&args, "nx", "ny", "x", "y", false).unwrap(),
            None
        );
        // Required and missing -> error.
        assert!(resolve_endpoint(&args, "nx", "ny", "x", "y", true).is_err());
    }

    #[test]
    fn tool_defs_have_unique_names_and_object_schemas() {
        let defs = tool_defs();
        let mut names = std::collections::HashSet::new();
        for def in &defs {
            assert!(names.insert(def.name.clone()), "duplicate {}", def.name);
            assert_eq!(def.input_schema["type"], "object");
        }
        assert!(names.contains("mouse_click"));
        assert!(names.contains("screenshot"));
        assert!(names.contains("wait_for"));
    }

    #[test]
    fn redacts_sensitive_arguments() {
        let args = json!({ "text": "secret" });
        assert_eq!(redact_args("type_text", &args, true)["text"], "[redacted]");
        assert_eq!(redact_args("type_text", &args, false)["text"], "secret");
        assert_eq!(redact_args("mouse_click", &args, true)["text"], "secret");
    }

    #[test]
    fn mutating_tool_classification() {
        assert!(is_mutating("mouse_click"));
        assert!(is_mutating("type_text"));
        assert!(!is_mutating("screenshot"));
        assert!(!is_mutating("read_clipboard"));
    }

    /// Real-desktop smoke test. It never clicks or types; it only reads.
    /// Run: cargo test live_smoke -- --ignored --nocapture
    #[test]
    #[ignore = "touches the real desktop; run with --ignored"]
    fn live_smoke() {
        eprintln!("platform: {}", platform::platform_name());
        eprintln!("permissions: {}", platform::permission_status());

        let displays = geometry::list_displays().expect("list displays");
        eprintln!("displays: {} ({})", displays.len(), displays[0].name);

        match screen::capture(&json!({}))
            .and_then(|capture| screen::encode_capture(&capture, "jpeg"))
        {
            Ok(shot) => {
                let media = &shot["companion_media"];
                eprintln!(
                    "screenshot ok: {}x{} {:.2} scale",
                    media["image"]["width"],
                    media["image"]["height"],
                    media["image"]["scale_factor"].as_f64().unwrap_or(1.0)
                );
            }
            Err(e) => println!("screenshot failed: {e}"),
        }

        let windows = screen::list_windows().expect("list windows");
        eprintln!("windows: {}", windows.len());
        if let Some(w) = windows.first() {
            eprintln!("frontmost window app: {}", w.app);
        }

        match clipboard::read() {
            Ok(text) => println!("clipboard text chars: {}", text.chars().count()),
            Err(e) => println!("clipboard read failed: {e}"),
        }

        match input::cursor_position() {
            Ok((x, y)) => println!("cursor: {x},{y}"),
            Err(e) => println!("cursor position failed: {e}"),
        }

        match platform::accessibility_tree(None, 6, 200) {
            Ok(tree) => println!("accessibility tree lines: {}", tree.lines().count()),
            Err(e) => println!("accessibility tree unavailable: {e}"),
        }

        // OCR the primary display and count recognized lines (text is not printed).
        let display = geometry::primary_display(&displays);
        if let Ok(monitor) = xcap::Monitor::all()
            .and_then(|all| {
                all.into_iter()
                    .find(|m| m.id().ok() == Some(display.id))
                    .ok_or(xcap::XCapError::new("primary display disappeared"))
            })
            .and_then(|m| m.capture_image())
        {
            let assets = ocr::assets_dir(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".."));
            match ocr::Ocr::load(&assets).and_then(|engine| engine.find(&monitor, "")) {
                Ok(matches) => println!("ocr recognized lines: {}", matches.len()),
                Err(e) => println!("ocr failed: {e}"),
            }
        }
    }

    /// Exercises the full screenshot tool: capture, encode, decode and OCR
    /// excerpt. Run: cargo test --release live_screenshot_tool -- --ignored
    #[test]
    #[ignore = "captures the real screen"]
    fn live_screenshot_tool() {
        let dir = tempfile::tempdir().unwrap();
        let mut plugin = DesktopControl::new();
        plugin.data_dir = dir.path().to_path_buf();
        plugin.plugin_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        *plugin.settings.lock() = Settings::default();

        let out = plugin
            .handle_tool(&json!({"name":"screenshot","args":{}}))
            .expect("screenshot");
        let text = out["companion_media"]["text"].as_str().unwrap_or("");
        eprintln!("{}", text.chars().take(400).collect::<String>());
        assert!(out["companion_media"]["image"]["data_base64"].as_str().is_some());
        if ocr::assets_dir(&plugin.plugin_dir)
            .join(ocr::DETECTION_MODEL)
            .exists()
        {
            assert!(
                text.contains("Visible text (OCR)"),
                "OCR excerpt missing from screenshot text"
            );
        }
    }

    /// Print every window xcap can see (useful when a target window is not listed).
    /// Run: cargo test live_windows -- --ignored --nocapture
    #[test]
    #[ignore = "reads the real desktop window list"]
    fn live_windows() {
        for w in screen::list_windows().expect("list windows") {
            println!(
                "id={} focused={} minimized={} app={:?} title={:?} bounds={}x{}+{}+{}",
                w.id, w.focused, w.minimized, w.app, w.title, w.width, w.height, w.x, w.y
            );
        }
    }

    /// Exercises real event injection without changing anything: moves the
    /// pointer to where it already is and checks that the position reads back
    /// unchanged. Run:
    /// cargo test live_mouse_noop -- --ignored --nocapture
    #[test]
    #[ignore = "posts a real (no-op) mouse event"]
    fn live_mouse_noop() {
        let (x, y) = input::cursor_position().expect("cursor position");
        input::move_mouse(x, y, None).expect("post mouse move");
        let (nx, ny) = input::cursor_position().expect("cursor position");
        assert!(
            (nx - x).abs() <= 1 && (ny - y).abs() <= 1,
            "cursor read-back drifted from ({x}, {y}) to ({nx}, {ny})"
        );
        eprintln!("posted a no-op mouse move at {x},{y}");
    }

    /// End-to-end keyboard control test on macOS: opens a temp file in
    /// TextEdit, verifies the right window is frontmost, then types, presses
    /// Return and types again through the real tool pipeline (policy, input,
    /// audit), reading the result back from TextEdit's accessibility value.
    /// Run: cargo test live_e2e_textedit -- --ignored --nocapture
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "controls the real desktop (drives TextEdit on a temp file)"]
    fn live_e2e_textedit() {
        use std::process::Command;

        fn osa(script: &str) -> String {
            Command::new("osascript")
                .arg("-e")
                .arg(script)
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_default()
        }
        fn frontmost() -> String {
            osa(r#"tell application "System Events" to get name of first application process whose frontmost is true"#)
        }
        fn front_window_name() -> String {
            osa(r#"tell application "System Events" to tell process "TextEdit" to get name of window 1"#)
        }
        fn document_value() -> String {
            osa(r#"tell application "System Events" to tell process "TextEdit" to get value of text area 1 of scroll area 1 of window 1"#)
        }
        fn close_front_window() {
            let _ = osa(
                r#"tell application "System Events" to tell process "TextEdit" to tell window 1 to perform action "AXPress" of button 1"#,
            );
        }

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(format!("dc_e2e_{}.txt", std::process::id()));
        std::fs::write(&file, "start\n").unwrap();
        let file_name = file.file_name().unwrap().to_string_lossy().to_string();

        Command::new("open")
            .args(["-a", "TextEdit"])
            .arg(&file)
            .status()
            .expect("open TextEdit");

        let deadline = Instant::now() + Duration::from_secs(10);
        let window = loop {
            if let Ok(windows) = screen::list_windows() {
                if let Some(w) = windows
                    .into_iter()
                    .find(|w| w.app.contains("TextEdit") && w.title.contains(&file_name))
                {
                    break w;
                }
            }
            if Instant::now() >= deadline {
                panic!("TextEdit window for {file_name} did not appear");
            }
            std::thread::sleep(Duration::from_millis(250));
        };

        platform::focus_window(Some(window.id), Some("TextEdit"), Some(&file_name))
            .expect("focus TextEdit");
        std::thread::sleep(Duration::from_millis(800));

        let front = frontmost();
        if !front.contains("TextEdit") {
            panic!("refusing to type: frontmost is {front:?}");
        }
        let title = front_window_name();
        if !title.contains(&file_name) {
            panic!("refusing to type: front TextEdit window is {title:?}, expected {file_name:?}");
        }

        // A plugin instance wired to a temp data dir, with no approval prompt.
        let data = tempfile::tempdir().unwrap();
        let mut plugin = DesktopControl::new();
        plugin.data_dir = data.path().to_path_buf();
        plugin.plugin_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut s = Settings::default();
        s.approval_mode = ApprovalMode::Never;
        s.save(data.path()).unwrap();
        *plugin.settings.lock() = s;

        // nb. A physical click can't be aimed at another app from this
        // session: the agent's own window is always-on-top, so the click
        // would land on ZCode. Keyboard control is verified instead.
        plugin
            .handle_tool(&json!({"name":"type_text","args":{"text":"desktop control e2e","interval_ms":20}}))
            .expect("type first line");
        plugin
            .handle_tool(&json!({"name":"press_key","args":{"key":"Return"}}))
            .expect("press Return");
        plugin
            .handle_tool(&json!({"name":"type_text","args":{"text":"second line","interval_ms":20}}))
            .expect("type second line");

        std::thread::sleep(Duration::from_millis(400));
        let value = document_value();
        eprintln!("TextEdit value after typing: {value:?}");
        close_front_window();

        // TextEdit auto-capitalizes sentences, so compare case-insensitively.
        let lower = value.to_lowercase();
        assert!(
            lower.contains("desktop control e2e") && lower.contains("second line"),
            "typed text did not reach TextEdit: {value:?}"
        );
        assert!(
            lower.contains("desktop control e2e\nsecond line")
                || lower.contains("desktop control e2e\rsecond line"),
            "Return did not insert a line break: {value:?}"
        );

        let entries = audit::tail(data.path(), 20);
        assert!(entries
            .iter()
            .any(|e| e["tool"] == "type_text" && e["outcome"] == "ok"));
        assert!(entries
            .iter()
            .any(|e| e["tool"] == "press_key" && e["outcome"] == "ok"));
        eprintln!("e2e ok: typed two lines and pressed Return in TextEdit");
    }
}
