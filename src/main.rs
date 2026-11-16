use std::cell::RefCell;
use std::ffi::CString;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::Utc;
use gdk_pixbuf::Pixbuf;
use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;
use gtk_layer_shell::{Edge, Layer, LayerShell};
use serde::{Deserialize, Serialize};

const APP_ID: &str = "dev.clipman.ClipMan";
const MAX_HISTORY: usize = 50;
const CARD_WIDTH: i32 = 160;
const CARD_HEIGHT: i32 = 100;
const BAR_HEIGHT: i32 = 140;
const BAR_MARGIN: i32 = 8;
const POLL_INTERVAL_MS: u32 = 500;

// ─── Theme ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Theme {
    #[serde(default = "default_bar_bg")]
    bar_bg: String,
    #[serde(default = "default_card_bg")]
    card_bg: String,
    #[serde(default = "default_card_hover_bg")]
    card_hover_bg: String,
    #[serde(default = "default_text_primary")]
    text_primary: String,
    #[serde(default = "default_text_secondary")]
    text_secondary: String,
    #[serde(default = "default_close_bg")]
    close_bg: String,
    #[serde(default = "default_close_hover_bg")]
    close_hover_bg: String,
    #[serde(default = "default_border_color")]
    border_color: String,
    #[serde(default = "default_border_radius")]
    border_radius: i32,
    #[serde(default = "default_font_family")]
    font_family: String,
}

fn default_bar_bg() -> String { "rgba(240, 242, 245, 0.70)".into() }
fn default_card_bg() -> String { "rgba(255, 255, 255, 0.85)".into() }
fn default_card_hover_bg() -> String { "rgba(255, 255, 255, 1.0)".into() }
fn default_text_primary() -> String { "#1a1a2e".into() }
fn default_text_secondary() -> String { "#6b7280".into() }
fn default_close_bg() -> String { "rgba(0, 0, 0, 0.06)".into() }
fn default_close_hover_bg() -> String { "rgba(0, 0, 0, 0.12)".into() }
fn default_border_color() -> String { "rgba(0, 0, 0, 0.08)".into() }
fn default_border_radius() -> i32 { 14 }
fn default_font_family() -> String { "Inter, Cantarell, sans-serif".into() }

impl Default for Theme {
    fn default() -> Self {
        Self {
            bar_bg: default_bar_bg(),
            card_bg: default_card_bg(),
            card_hover_bg: default_card_hover_bg(),
            text_primary: default_text_primary(),
            text_secondary: default_text_secondary(),
            close_bg: default_close_bg(),
            close_hover_bg: default_close_hover_bg(),
            border_color: default_border_color(),
            border_radius: default_border_radius(),
            font_family: default_font_family(),
        }
    }
}

impl Theme {
    fn to_css(&self) -> String {
        format!(
            r#"
.clipman-bar {{
  background-color: {bar_bg};
  border-top-left-radius: {radius}px;
  border-top-right-radius: {radius}px;
  border-bottom-left-radius: 0;
  border-bottom-right-radius: 0;
  padding: 10px 14px;
  font-family: "{font}";
}}

.clipman-card {{
  background: {card_bg};
  border: 1px solid {border};
  border-radius: {card_radius}px;
  padding: 10px;
  min-width: {card_w}px;
  min-height: {card_h}px;
  transition: background 150ms ease;
}}

.clipman-card:hover {{
  background: {card_hover};
  box-shadow: 0 2px 8px rgba(0,0,0,0.10);
}}

.clipman-card-text {{
  color: {text_primary};
  font-size: 11px;
  font-family: "{font}";
}}

.clipman-card-type-icon {{
  color: {text_secondary};
  font-size: 18px;
}}

.clipman-card-time {{
  color: {text_secondary};
  font-size: 10px;
  font-family: "{font}";
}}

.clipman-close-btn {{
  background-color: {close_bg};
  border: none;
  border-radius: 50%;
  min-width: 28px;
  min-height: 28px;
  padding: 0;
  color: {text_primary};
}}

.clipman-close-btn:hover {{
  background-color: {close_hover};
}}

.clipman-clear-btn {{
  background-color: {close_bg};
  border: none;
  border-radius: 6px;
  padding: 2px 10px;
  color: {text_primary};
}}

.clipman-clear-btn:hover {{
  background-color: {close_hover};
}}

.clipman-title {{
  color: {text_primary};
  font-size: 13px;
  font-weight: 600;
  font-family: "{font}";
}}

.clipman-empty {{
  color: {text_secondary};
  font-size: 12px;
  font-family: "{font}";
}}

.clipman-delete-btn {{
  background-color: rgba(220, 53, 69, 0.85);
  border: none;
  border-radius: 50%;
  min-width: 20px;
  min-height: 20px;
  padding: 0;
  color: #ffffff;
  font-size: 11px;
  font-weight: bold;
}}

.clipman-delete-btn:hover {{
  background-color: rgba(185, 28, 28, 1.0);
}}
"#,
            bar_bg = self.bar_bg,
            card_bg = self.card_bg,
            card_hover = self.card_hover_bg,
            text_primary = self.text_primary,
            text_secondary = self.text_secondary,
            close_bg = self.close_bg,
            close_hover = self.close_hover_bg,
            border = self.border_color,
            radius = self.border_radius,
            card_radius = (self.border_radius - 2).max(4),
            card_w = CARD_WIDTH,
            card_h = CARD_HEIGHT,
            font = self.font_family,
        )
    }
}

// ─── Clipboard Entry ─────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
enum ClipContent {
    Text(String),
    Image { path: String, width: u32, height: u32 },
    Link(String),
    File(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ClipEntry {
    id: u64,
    content: ClipContent,
    timestamp: String,
    pinned: bool,
}

/// Byte-safe string truncation: cuts at `max_chars` Unicode characters, appends "…".
fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut indices = s.char_indices();
    match indices.nth(max_chars) {
        None => s.to_string(),
        Some((byte_pos, _)) => format!("{}…", &s[..byte_pos]),
    }
}

impl ClipEntry {
    fn preview_text(&self) -> String {
        let raw = match &self.content {
            ClipContent::Text(t) => {
                let trimmed = t.trim().replace('\0', "");
                truncate_chars(&trimmed, 80)
            }
            ClipContent::Link(url) => {
                truncate_chars(url, 40)
            }
            ClipContent::Image { width, height, .. } => {
                format!("Image {}×{}", width, height)
            }
            ClipContent::File(path) => {
                std::path::Path::new(path)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.clone())
            }
        };
        raw.replace('\0', "")
    }

    fn type_icon(&self) -> &str {
        match &self.content {
            ClipContent::Text(_) => "𝐀",
            ClipContent::Image { .. } => "🖼",
            ClipContent::Link(_) => "🔗",
            ClipContent::File(_) => "📄",
        }
    }

    fn time_ago(&self) -> String {
        if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&self.timestamp) {
            let now = Utc::now();
            let diff = now.signed_duration_since(dt);
            if diff.num_seconds() < 60 {
                "az önce".to_string()
            } else if diff.num_minutes() < 60 {
                format!("{} dk önce", diff.num_minutes())
            } else if diff.num_hours() < 24 {
                format!("{} sa önce", diff.num_hours())
            } else {
                format!("{} gün önce", diff.num_days())
            }
        } else {
            String::new()
        }
    }

    fn raw_text(&self) -> Option<String> {
        match &self.content {
            ClipContent::Text(t) => Some(t.clone()),
            ClipContent::Link(u) => Some(u.clone()),
            ClipContent::File(p) => Some(p.clone()),
            ClipContent::Image { .. } => None,
        }
    }
}

// ─── Config ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Config {
    #[serde(default)]
    theme: Theme,
    #[serde(default = "default_max_history")]
    max_history: usize,
    #[serde(default = "default_toggle_key")]
    toggle_key: String,
}

fn default_max_history() -> usize { MAX_HISTORY }
fn default_toggle_key() -> String { "Super+V".into() }

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            max_history: MAX_HISTORY,
            toggle_key: default_toggle_key(),
        }
    }
}

// ─── Paths ───────────────────────────────────────────────────────────────────

fn config_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("clipman"))
}

fn config_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("config.json"))
}

fn data_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("clipman"))
}

fn history_path() -> Option<PathBuf> {
    data_dir().map(|d| d.join("history.json"))
}

fn images_dir() -> Option<PathBuf> {
    data_dir().map(|d| d.join("images"))
}

fn load_config() -> Config {
    let Some(path) = config_path() else { return Config::default() };
    let Ok(text) = fs::read_to_string(&path) else { return Config::default() };
    serde_json::from_str::<Config>(&text).unwrap_or_default()
}

fn ensure_dirs() {
    if let Some(d) = config_dir() { let _ = fs::create_dir_all(&d); }
    if let Some(d) = data_dir() { let _ = fs::create_dir_all(&d); }
    if let Some(d) = images_dir() { let _ = fs::create_dir_all(&d); }
}

// ─── History Persistence ─────────────────────────────────────────────────────

fn load_history() -> Vec<ClipEntry> {
    let Some(path) = history_path() else { return Vec::new() };
    let Ok(text) = fs::read_to_string(&path) else { return Vec::new() };
    let entries: Vec<ClipEntry> = serde_json::from_str(&text).unwrap_or_default();
    // Drop any text entries that contain binary/NUL data (from prior bugs)
    entries
        .into_iter()
        .filter(|e| match &e.content {
            ClipContent::Text(t) | ClipContent::Link(t) | ClipContent::File(t) => !is_binary(t),
            ClipContent::Image { .. } => true,
        })
        .collect()
}

fn save_history(entries: &[ClipEntry]) {
    let Some(path) = history_path() else { return };
    if let Ok(json) = serde_json::to_string_pretty(entries) {
        let _ = fs::write(&path, json);
    }
}

// ─── Clipboard Reading ───────────────────────────────────────────────────────

fn is_binary(text: &str) -> bool {
    text.contains('\0') || text.bytes().filter(|b| *b < 9 || (*b > 13 && *b < 32)).count() > 4
}

fn read_clipboard_text() -> Option<String> {
    // Wayland first
    let output = Command::new("wl-paste")
        .arg("--no-newline")
        .output()
        .ok()?;
    if output.status.success() {
        let text = String::from_utf8_lossy(&output.stdout).to_string();
        if !text.trim().is_empty() && !is_binary(&text) {
            return Some(text);
        }
    }
    // X11 fallback
    let output = Command::new("xclip")
        .args(["-selection", "clipboard", "-o"])
        .output()
        .ok()?;
    if output.status.success() {
        let text = String::from_utf8_lossy(&output.stdout).to_string();
        if !text.trim().is_empty() && !is_binary(&text) {
            return Some(text);
        }
    }
    None
}

fn content_hash(data: &[u8]) -> u64 {
    data.iter()
        .enumerate()
        .fold(0xcbf29ce484222325u64, |acc, (i, &b)| {
            acc.wrapping_mul(0x100000001b3)
                .wrapping_add(b as u64)
                .wrapping_add(i as u64)
        })
}

fn read_clipboard_image() -> Option<(String, u32, u32)> {
    let img_dir = images_dir()?;

    // Try wl-paste (Wayland)
    let data = Command::new("wl-paste")
        .args(["--type", "image/png"])
        .output()
        .ok()
        .filter(|o| o.status.success() && !o.stdout.is_empty())
        .map(|o| o.stdout)
        .or_else(|| {
            // X11 fallback
            Command::new("xclip")
                .args(["-selection", "clipboard", "-t", "image/png", "-o"])
                .output()
                .ok()
                .filter(|o| o.status.success() && !o.stdout.is_empty())
                .map(|o| o.stdout)
        })?;

    // Use content hash as filename → same image always gets same path
    let hash = content_hash(&data);
    let filepath = img_dir.join(format!("clip_{:016x}.png", hash));

    if !filepath.exists() {
        fs::write(&filepath, &data).ok()?;
    }

    let pixbuf = Pixbuf::from_file(&filepath).ok()?;
    Some((
        filepath.to_string_lossy().to_string(),
        pixbuf.width() as u32,
        pixbuf.height() as u32,
    ))
}

fn write_to_clipboard(entry: &ClipEntry) {
    match &entry.content {
        ClipContent::Text(t) | ClipContent::Link(t) | ClipContent::File(t) => {
            // Try wl-copy first (Wayland)
            let mut child = Command::new("wl-copy")
                .stdin(std::process::Stdio::piped())
                .spawn()
                .ok();
            if let Some(ref mut c) = child {
                use std::io::Write;
                if let Some(ref mut stdin) = c.stdin {
                    let _ = stdin.write_all(t.as_bytes());
                }
                let _ = c.wait();
            } else {
                // Fallback to xclip
                let mut child = Command::new("xclip")
                    .args(["-selection", "clipboard"])
                    .stdin(std::process::Stdio::piped())
                    .spawn()
                    .ok();
                if let Some(ref mut c) = child {
                    use std::io::Write;
                    if let Some(ref mut stdin) = c.stdin {
                        let _ = stdin.write_all(t.as_bytes());
                    }
                    let _ = c.wait();
                }
            }
        }
        ClipContent::Image { path, .. } => {
            // Copy image back to clipboard
            let _ = Command::new("wl-copy")
                .args(["--type", "image/png"])
                .stdin(std::process::Stdio::from(
                    fs::File::open(path).ok().unwrap_or_else(|| {
                        fs::File::open("/dev/null").unwrap()
                    }),
                ))
                .status();
        }
    }
}

fn is_url(text: &str) -> bool {
    let t = text.trim();
    t.starts_with("http://") || t.starts_with("https://") || t.starts_with("ftp://")
}

// ─── App State ───────────────────────────────────────────────────────────────

struct AppState {
    entries: Vec<ClipEntry>,
    next_id: u64,
    last_clip_text: String,
    max_history: usize,
    visible: bool,
}

impl AppState {
    fn new(max_history: usize) -> Self {
        let entries = load_history();
        let next_id = entries.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        let last_clip_text = entries.first()
            .and_then(|e| e.raw_text())
            .unwrap_or_default();
        Self {
            entries,
            next_id,
            last_clip_text,
            max_history,
            visible: false,
        }
    }

    fn add_text(&mut self, text: String) -> bool {
        if text.trim() == self.last_clip_text.trim() {
            return false;
        }
        self.last_clip_text = text.clone();

        let content = if is_url(&text) {
            ClipContent::Link(text)
        } else {
            ClipContent::Text(text)
        };

        let entry = ClipEntry {
            id: self.next_id,
            content,
            timestamp: Utc::now().to_rfc3339(),
            pinned: false,
        };
        self.next_id += 1;

        // Remove duplicate (same text content) if exists
        self.entries.retain(|e| {
            e.pinned || e.raw_text().map(|t| t.trim() != entry.raw_text().unwrap_or_default().trim()).unwrap_or(true)
        });

        self.entries.insert(0, entry);
        self.truncate();
        save_history(&self.entries);
        true
    }

    fn add_image(&mut self, path: String, width: u32, height: u32) -> bool {
        // Simple dedup by path
        if self.entries.first().map(|e| matches!(&e.content, ClipContent::Image { path: p, .. } if p == &path)).unwrap_or(false) {
            return false;
        }

        let entry = ClipEntry {
            id: self.next_id,
            content: ClipContent::Image { path, width, height },
            timestamp: Utc::now().to_rfc3339(),
            pinned: false,
        };
        self.next_id += 1;
        self.entries.insert(0, entry);
        self.truncate();
        save_history(&self.entries);
        true
    }

    fn remove(&mut self, id: u64) {
        self.entries.retain(|e| e.id != id);
        save_history(&self.entries);
    }

    fn clear(&mut self) {
        self.entries.retain(|e| e.pinned);
        save_history(&self.entries);
    }

    fn truncate(&mut self) {
        let pinned: Vec<_> = self.entries.iter().filter(|e| e.pinned).cloned().collect();
        let mut unpinned: Vec<_> = self.entries.iter().filter(|e| !e.pinned).cloned().collect();
        let max_unpinned = self.max_history.saturating_sub(pinned.len());
        unpinned.truncate(max_unpinned);
        self.entries = pinned.into_iter().chain(unpinned).collect();
        // Re-sort: pinned first, then by id desc
        self.entries.sort_by(|a, b| {
            b.pinned.cmp(&a.pinned).then_with(|| b.id.cmp(&a.id))
        });
    }
}

// ─── Tray ────────────────────────────────────────────────────────────────────

enum TrayAction {
    Toggle,
    Settings,
    Quit,
}

/// Rendered from `assets/clipman.svg`. Embedded so the tray icon never depends
/// on the icon theme being able to resolve a name.
const TRAY_ICON_PNGS: [&[u8]; 6] = [
    include_bytes!("../assets/clipman-22.png"),
    include_bytes!("../assets/clipman-24.png"),
    include_bytes!("../assets/clipman-32.png"),
    include_bytes!("../assets/clipman-48.png"),
    include_bytes!("../assets/clipman-64.png"),
    include_bytes!("../assets/clipman-128.png"),
];

const APP_ICON_PNG: &[u8] = include_bytes!("../assets/clipman-128.png");

fn decode_png(bytes: &'static [u8]) -> Option<Pixbuf> {
    Pixbuf::from_read(std::io::Cursor::new(bytes)).ok()
}

/// Pixbuf rows are RGBA and may carry row padding; SNI wants tightly packed
/// ARGB32 in network byte order.
fn pixbuf_to_tray_icon(pixbuf: &Pixbuf) -> Option<ksni::Icon> {
    if pixbuf.n_channels() != 4 {
        return None;
    }
    let (width, height) = (pixbuf.width(), pixbuf.height());
    let rowstride = pixbuf.rowstride() as usize;
    let row_bytes = width as usize * 4;
    let src = pixbuf.read_pixel_bytes();
    if src.len() < (height as usize - 1) * rowstride + row_bytes {
        return None;
    }

    let mut data = Vec::with_capacity(height as usize * row_bytes);
    for y in 0..height as usize {
        let row = &src[y * rowstride..y * rowstride + row_bytes];
        for px in row.chunks_exact(4) {
            data.extend_from_slice(&[px[3], px[0], px[1], px[2]]);
        }
    }

    Some(ksni::Icon { width, height, data })
}

fn tray_icons() -> Vec<ksni::Icon> {
    TRAY_ICON_PNGS
        .iter()
        .filter_map(|png| decode_png(png).as_ref().and_then(pixbuf_to_tray_icon))
        .collect()
}

struct ClipManTray {
    tx: std::sync::mpsc::SyncSender<TrayAction>,
    icons: Vec<ksni::Icon>,
}

impl ksni::Tray for ClipManTray {
    fn id(&self) -> String {
        "clipman".into()
    }

    /// Deliberately empty: an unresolvable icon name makes some tray hosts
    /// draw their generic placeholder instead of falling back, so we only
    /// advertise the pixmaps below.
    fn icon_name(&self) -> String {
        String::new()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.icons.clone()
    }

    fn title(&self) -> String {
        "ClipMan".into()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        let _ = self.tx.send(TrayAction::Toggle);
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::StandardItem;
        vec![
            StandardItem {
                label: "Show History".into(),
                activate: Box::new(|this: &mut ClipManTray| {
                    let _ = this.tx.send(TrayAction::Toggle);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Settings".into(),
                activate: Box::new(|this: &mut ClipManTray| {
                    let _ = this.tx.send(TrayAction::Settings);
                }),
                ..Default::default()
            }
            .into(),
            ksni::MenuItem::Separator,
            StandardItem {
                label: "Exit".into(),
                activate: Box::new(|this: &mut ClipManTray| {
                    let _ = this.tx.send(TrayAction::Quit);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

// ─── Global Hotkey ───────────────────────────────────────────────────────────

/// Parse "Super+Ctrl+V" → (modifier_mask, "v")
fn parse_key_parts(key_str: &str) -> (u32, String) {
    let parts: Vec<&str> = key_str.split('+').collect();
    let key_name = parts.last().copied().unwrap_or("").to_lowercase();
    let mut mods = 0u32;
    for part in &parts[..parts.len().saturating_sub(1)] {
        mods |= match *part {
            "Super"             => 0x0008_0000u32, // Mod4Mask
            "Ctrl" | "Control"  => 0x0000_0004u32, // ControlMask
            "Alt"               => 0x0000_0008u32, // Mod1Mask
            "Shift"             => 0x0000_0001u32, // ShiftMask
            _ => 0,
        };
    }
    (mods, key_name)
}

/// Grab a key on the X11 root window (ignores CapsLock / NumLock).
unsafe fn hotkey_grab(
    display: *mut x11::xlib::Display,
    root: x11::xlib::Window,
    key_name: &str,
    mods: u32,
) {
    use x11::xlib::*;
    let Ok(c) = CString::new(key_name) else { return };
    let sym = XStringToKeysym(c.as_ptr());
    if sym == 0 { return; }
    let code = XKeysymToKeycode(display, sym) as i32;
    if code == 0 { return; }
    // Grab ignoring CapsLock (Mod2=2), NumLock (Mod2=16), both
    for extra in [0u32, 2, 16, 18] {
        XGrabKey(display, code, mods | extra, root, 1, GrabModeAsync, GrabModeAsync);
    }
}

/// Background thread: registers global hotkey via XGrabKey, sends () on match.
fn start_hotkey_listener(
    initial_key: String,
    key_update_rx: std::sync::mpsc::Receiver<String>,
    toggle_tx: glib::Sender<()>,
) {
    thread::spawn(move || {
        use x11::xlib::*;

        let display = unsafe { XOpenDisplay(std::ptr::null()) };
        if display.is_null() {
            eprintln!("clipman: X11 display açılamadı — global kısayol çalışmayacak");
            return;
        }
        let root = unsafe { XDefaultRootWindow(display) };
        unsafe { XSelectInput(display, root, KeyPressMask); }

        let (mut mods, mut key_name) = parse_key_parts(&initial_key);
        unsafe { hotkey_grab(display, root, &key_name, mods); }
        unsafe { XFlush(display); }

        'main: loop {
            // Apply any key update from the settings dialog
            loop {
                match key_update_rx.try_recv() {
                    Ok(new_key) => {
                        unsafe { XUngrabKey(display, 0, 1 << 15, root); } // AnyKey, AnyModifier
                        let (m, k) = parse_key_parts(&new_key);
                        mods = m; key_name = k;
                        unsafe {
                            hotkey_grab(display, root, &key_name, mods);
                            XFlush(display);
                        }
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => break 'main,
                    Err(_) => break,
                }
            }

            // Drain pending X11 events
            while unsafe { XPending(display) } > 0 {
                let mut ev: XEvent = unsafe { std::mem::zeroed() };
                unsafe { XNextEvent(display, &mut ev); }
                if unsafe { ev.get_type() } == KeyPress {
                    let _ = toggle_tx.send(());
                }
            }

            thread::sleep(Duration::from_millis(50));
        }

        unsafe { XCloseDisplay(display); }
    });
}

// ─── Main ────────────────────────────────────────────────────────────────────

fn main() -> Result<()> {
    ensure_dirs();

    let app = gtk::Application::new(Some(APP_ID), Default::default());

    app.connect_activate(|app| {
        let config = load_config();
        if let Err(err) = build_ui(app, &config) {
            eprintln!("clipman: ui başlatılamadı: {err:#}");
        }
    });

    app.run();
    Ok(())
}

// ─── UI ──────────────────────────────────────────────────────────────────────

fn build_ui(app: &gtk::Application, config: &Config) -> Result<()> {
    let screen = gdk::Screen::default().context("Ekran bulunamadı")?;

    if let Some(icon) = decode_png(APP_ICON_PNG) {
        gtk::Window::set_default_icon(&icon);
    }

    let provider = Rc::new(gtk::CssProvider::new());
    let _ = provider.load_from_data(config.theme.to_css().as_bytes());
    gtk::StyleContext::add_provider_for_screen(
        &screen,
        &*provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );

    let config = Rc::new(RefCell::new(config.clone()));
    let state = Rc::new(RefCell::new(AppState::new(config.borrow().max_history)));

    // ── Floating bar window (initially hidden) ──
    let bar_window = gtk::ApplicationWindow::new(app);
    bar_window.set_title("ClipMan");
    bar_window.set_decorated(false);
    bar_window.set_resizable(false);

    bar_window.init_layer_shell();
    bar_window.set_layer(Layer::Overlay);
    bar_window.set_anchor(Edge::Bottom, true);
    bar_window.set_anchor(Edge::Left, true);
    bar_window.set_anchor(Edge::Right, true);
    bar_window.set_layer_shell_margin(Edge::Bottom, BAR_MARGIN);
    bar_window.set_layer_shell_margin(Edge::Left, BAR_MARGIN * 4);
    bar_window.set_layer_shell_margin(Edge::Right, BAR_MARGIN * 4);
    bar_window.set_keyboard_mode(gtk_layer_shell::KeyboardMode::OnDemand);

    bar_window.set_default_size(-1, BAR_HEIGHT);

    // ── Main bar container ──
    let bar_root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    bar_root.style_context().add_class("clipman-bar");

    // ── Header row: title + close ──
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    header.set_margin_bottom(8);

    let title_label = gtk::Label::new(Some("Pano Geçmişi"));
    title_label.style_context().add_class("clipman-title");
    header.pack_start(&title_label, false, false, 0);

    let header_spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    header.pack_start(&header_spacer, true, true, 0);

    let clear_btn = gtk::Button::with_label("Temizle");
    clear_btn.style_context().add_class("clipman-clear-btn");
    clear_btn.set_relief(gtk::ReliefStyle::None);
    header.pack_start(&clear_btn, false, false, 0);

    let close_btn = gtk::Button::with_label("✕");
    close_btn.style_context().add_class("clipman-close-btn");
    close_btn.set_relief(gtk::ReliefStyle::None);
    header.pack_start(&close_btn, false, false, 0);

    bar_root.pack_start(&header, false, false, 0);

    // ── Scrollable horizontal list ──
    let scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    scroll.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Never);
    scroll.set_kinetic_scrolling(true);

    let cards_box = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    cards_box.set_margin_start(4);
    cards_box.set_margin_end(4);
    scroll.add(&cards_box);

    bar_root.pack_start(&scroll, true, true, 0);

    bar_window.add(&bar_root);

    // Store references
    let cards_box = Rc::new(cards_box);
    let bar_window = Rc::new(bar_window);

    // ── Wire up close button ──
    {
        let bar_window = bar_window.clone();
        let state = state.clone();
        close_btn.connect_clicked(move |_| {
            bar_window.hide();
            state.borrow_mut().visible = false;
        });
    }

    // ── Wire up clear button ──
    {
        let state = state.clone();
        let cards_box = cards_box.clone();
        clear_btn.connect_clicked(move |_| {
            state.borrow_mut().clear();
            rebuild_cards(&cards_box, &state);
        });
    }

    // ── ESC key to close ──
    {
        let bar_window_ref = bar_window.clone();
        let state = state.clone();
        bar_window.connect_key_press_event(move |_, event| {
            if event.keyval() == gdk::keys::constants::Escape {
                bar_window_ref.hide();
                state.borrow_mut().visible = false;
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }

    // Build initial cards
    rebuild_cards(&cards_box, &state);

    // ── Clipboard polling ──
    {
        let state = state.clone();
        let cards_box = cards_box.clone();
        glib::timeout_add_local(Duration::from_millis(POLL_INTERVAL_MS as u64), move || {
            poll_clipboard(&state, &cards_box);
            glib::ControlFlow::Continue
        });
    }

    // ── Global hotkey (XGrabKey) + SIGUSR1 fallback ──
    {
        let bar_window_hk = bar_window.clone();
        let state_hk = state.clone();
        let cards_box_hk = cards_box.clone();
        let (toggle_tx, toggle_rx) = glib::MainContext::channel::<()>(glib::Priority::DEFAULT);

        // SIGUSR1 fallback (pkill -USR1 clipman)
        {
            let sig_tx = toggle_tx.clone();
            thread::spawn(move || {
                use std::sync::atomic::{AtomicBool, Ordering};
                static SIGNALED: AtomicBool = AtomicBool::new(false);
                unsafe { libc::signal(libc::SIGUSR1, handle_sigusr1 as usize); }
                extern "C" fn handle_sigusr1(_: libc::c_int) {
                    SIGNALED.store(true, std::sync::atomic::Ordering::SeqCst);
                }
                loop {
                    thread::sleep(Duration::from_millis(100));
                    if SIGNALED.swap(false, Ordering::SeqCst) { let _ = sig_tx.send(()); }
                }
            });
        }

        // X11 global hotkey listener
        let (hotkey_update_tx, hotkey_update_rx) = std::sync::mpsc::channel::<String>();
        start_hotkey_listener(
            config.borrow().toggle_key.clone(),
            hotkey_update_rx,
            toggle_tx,
        );

        toggle_rx.attach(None, move |_| {
            toggle_bar(&bar_window_hk, &state_hk, &cards_box_hk);
            glib::ControlFlow::Continue
        });

        // ── Tray icon ──
        {
            use std::sync::mpsc::sync_channel;
            let (tray_tx, tray_rx) = sync_channel::<TrayAction>(4);

            ksni::TrayService::new(ClipManTray {
                tx: tray_tx,
                icons: tray_icons(),
            })
            .spawn();

            let bar_window = bar_window.clone();
            let state = state.clone();
            let cards_box = cards_box.clone();
            let app = app.clone();
            let config = config.clone();
            let provider = provider.clone();
            glib::timeout_add_local(Duration::from_millis(100), move || {
                loop {
                    match tray_rx.try_recv() {
                        Ok(TrayAction::Toggle) => toggle_bar(&bar_window, &state, &cards_box),
                        Ok(TrayAction::Settings) => {
                            open_settings_dialog(&config, &provider, &state, hotkey_update_tx.clone());
                        }
                        Ok(TrayAction::Quit) => {
                            app.quit();
                            break;
                        }
                        Err(_) => break,
                    }
                }
                glib::ControlFlow::Continue
            });
        }
    }

    // Don't show bar on startup, just keep the tray
    // We need at least one visible window for GTK to keep running,
    // so we create a tiny hidden window
    let hidden_window = gtk::ApplicationWindow::new(app);
    hidden_window.set_default_size(0, 0);
    hidden_window.set_decorated(false);
    hidden_window.init_layer_shell();
    hidden_window.set_layer(Layer::Background);
    hidden_window.set_exclusive_zone(-1);
    hidden_window.set_opacity(0.0);
    hidden_window.show();

    Ok(())
}

fn save_config(config: &Config) {
    let Some(path) = config_path() else { return };
    if let Ok(json) = serde_json::to_string_pretty(config) {
        let _ = fs::write(path, json);
    }
}

fn preset_themes() -> Vec<(&'static str, Theme)> {
    vec![
        ("Default Light", Theme {
            bar_bg: "rgba(240, 242, 245, 0.70)".into(),
            card_bg: "rgba(255, 255, 255, 0.85)".into(),
            card_hover_bg: "rgba(255, 255, 255, 1.0)".into(),
            text_primary: "#1a1a2e".into(),
            text_secondary: "#6b7280".into(),
            close_bg: "rgba(0, 0, 0, 0.06)".into(),
            close_hover_bg: "rgba(0, 0, 0, 0.12)".into(),
            border_color: "rgba(0, 0, 0, 0.08)".into(),
            border_radius: 14,
            font_family: "Inter, Cantarell, sans-serif".into(),
        }),
        ("Default Dark", Theme {
            bar_bg: "rgba(30, 30, 30, 0.70)".into(),
            card_bg: "rgba(45, 45, 45, 0.9)".into(),
            card_hover_bg: "rgba(60, 60, 60, 1.0)".into(),
            text_primary: "#e0e0e0".into(),
            text_secondary: "#9e9e9e".into(),
            close_bg: "rgba(255, 255, 255, 0.06)".into(),
            close_hover_bg: "rgba(255, 255, 255, 0.12)".into(),
            border_color: "rgba(255, 255, 255, 0.08)".into(),
            border_radius: 14,
            font_family: "Inter, Cantarell, sans-serif".into(),
        }),
        ("Dracula", Theme {
            bar_bg: "rgba(40, 42, 54, 0.70)".into(),
            card_bg: "rgba(68, 71, 90, 0.9)".into(),
            card_hover_bg: "rgba(80, 84, 105, 1.0)".into(),
            text_primary: "#f8f8f2".into(),
            text_secondary: "#6272a4".into(),
            close_bg: "rgba(255, 121, 198, 0.2)".into(),
            close_hover_bg: "rgba(255, 121, 198, 0.4)".into(),
            border_color: "rgba(98, 114, 164, 0.3)".into(),
            border_radius: 12,
            font_family: "JetBrains Mono, Fira Code, monospace".into(),
        }),
        ("Nord", Theme {
            bar_bg: "rgba(46, 52, 64, 0.70)".into(),
            card_bg: "rgba(59, 66, 82, 0.9)".into(),
            card_hover_bg: "rgba(67, 76, 94, 1.0)".into(),
            text_primary: "#eceff4".into(),
            text_secondary: "#81a1c1".into(),
            close_bg: "rgba(136, 192, 208, 0.2)".into(),
            close_hover_bg: "rgba(136, 192, 208, 0.4)".into(),
            border_color: "rgba(136, 192, 208, 0.2)".into(),
            border_radius: 10,
            font_family: "Inter, Cantarell, sans-serif".into(),
        }),
        ("Solarized Dark", Theme {
            bar_bg: "rgba(0, 43, 54, 0.70)".into(),
            card_bg: "rgba(7, 54, 66, 0.9)".into(),
            card_hover_bg: "rgba(0, 43, 54, 1.0)".into(),
            text_primary: "#839496".into(),
            text_secondary: "#586e75".into(),
            close_bg: "rgba(38, 139, 210, 0.2)".into(),
            close_hover_bg: "rgba(38, 139, 210, 0.4)".into(),
            border_color: "rgba(38, 139, 210, 0.2)".into(),
            border_radius: 8,
            font_family: "Inter, Cantarell, sans-serif".into(),
        }),
        ("Solarized Light", Theme {
            bar_bg: "rgba(253, 246, 227, 0.70)".into(),
            card_bg: "rgba(238, 232, 213, 0.9)".into(),
            card_hover_bg: "rgba(238, 232, 213, 1.0)".into(),
            text_primary: "#657b83".into(),
            text_secondary: "#93a1a1".into(),
            close_bg: "rgba(38, 139, 210, 0.15)".into(),
            close_hover_bg: "rgba(38, 139, 210, 0.3)".into(),
            border_color: "rgba(38, 139, 210, 0.15)".into(),
            border_radius: 8,
            font_family: "Inter, Cantarell, sans-serif".into(),
        }),
        ("Monokai", Theme {
            bar_bg: "rgba(39, 40, 34, 0.70)".into(),
            card_bg: "rgba(62, 61, 50, 0.9)".into(),
            card_hover_bg: "rgba(75, 70, 60, 1.0)".into(),
            text_primary: "#f8f8f2".into(),
            text_secondary: "#75715e".into(),
            close_bg: "rgba(249, 38, 114, 0.2)".into(),
            close_hover_bg: "rgba(249, 38, 114, 0.4)".into(),
            border_color: "rgba(249, 38, 114, 0.2)".into(),
            border_radius: 8,
            font_family: "JetBrains Mono, Fira Code, monospace".into(),
        }),
        ("Gruvbox Dark", Theme {
            bar_bg: "rgba(40, 40, 40, 0.70)".into(),
            card_bg: "rgba(60, 56, 54, 0.9)".into(),
            card_hover_bg: "rgba(80, 73, 69, 1.0)".into(),
            text_primary: "#ebdbb2".into(),
            text_secondary: "#a89984".into(),
            close_bg: "rgba(204, 36, 29, 0.2)".into(),
            close_hover_bg: "rgba(204, 36, 29, 0.4)".into(),
            border_color: "rgba(168, 153, 132, 0.2)".into(),
            border_radius: 6,
            font_family: "Inter, Cantarell, sans-serif".into(),
        }),
        ("One Dark", Theme {
            bar_bg: "rgba(40, 44, 52, 0.70)".into(),
            card_bg: "rgba(33, 37, 43, 0.9)".into(),
            card_hover_bg: "rgba(44, 49, 58, 1.0)".into(),
            text_primary: "#abb2bf".into(),
            text_secondary: "#5c6370".into(),
            close_bg: "rgba(224, 108, 117, 0.2)".into(),
            close_hover_bg: "rgba(224, 108, 117, 0.4)".into(),
            border_color: "rgba(97, 175, 239, 0.2)".into(),
            border_radius: 10,
            font_family: "Inter, Cantarell, sans-serif".into(),
        }),
        ("Tokyo Night", Theme {
            bar_bg: "rgba(26, 27, 38, 0.70)".into(),
            card_bg: "rgba(36, 40, 59, 0.9)".into(),
            card_hover_bg: "rgba(41, 46, 66, 1.0)".into(),
            text_primary: "#c0caf5".into(),
            text_secondary: "#565f89".into(),
            close_bg: "rgba(122, 162, 247, 0.2)".into(),
            close_hover_bg: "rgba(122, 162, 247, 0.4)".into(),
            border_color: "rgba(122, 162, 247, 0.2)".into(),
            border_radius: 12,
            font_family: "Inter, Cantarell, sans-serif".into(),
        }),
    ]
}

fn open_settings_dialog(
    config: &Rc<RefCell<Config>>,
    provider: &Rc<gtk::CssProvider>,
    state: &Rc<RefCell<AppState>>,
    hotkey_tx: std::sync::mpsc::Sender<String>,
) {
    let dialog = gtk::Window::new(gtk::WindowType::Toplevel);
    dialog.set_title("ClipMan — Settings");
    dialog.set_default_size(460, 420);
    dialog.set_resizable(false);
    dialog.set_position(gtk::WindowPosition::Center);

    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 0);
    vbox.set_margin_start(24);
    vbox.set_margin_end(24);
    vbox.set_margin_top(20);
    vbox.set_margin_bottom(20);
    dialog.add(&vbox);

    // ── Helpers ──
    let section_label = |text: &str| {
        let lbl = gtk::Label::new(Some(text));
        lbl.set_xalign(0.0);
        let attrs = pango::AttrList::new();
        attrs.insert(pango::AttrInt::new_weight(pango::Weight::Bold));
        lbl.set_attributes(Some(&attrs));
        lbl
    };

    let make_row = |label: &str, widget: &gtk::Widget| -> gtk::Box {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row.set_margin_top(6);
        row.set_margin_bottom(6);
        let lbl = gtk::Label::new(Some(label));
        lbl.set_xalign(0.0);
        lbl.set_width_chars(20);
        row.pack_start(&lbl, false, false, 0);
        row.pack_start(widget, true, true, 0);
        row
    };

    // ── General ──
    vbox.pack_start(&section_label("General"), false, false, 0);
    let sep1 = gtk::Separator::new(gtk::Orientation::Horizontal);
    sep1.set_margin_top(4); sep1.set_margin_bottom(8);
    vbox.pack_start(&sep1, false, false, 0);

    let max_history_spin = gtk::SpinButton::with_range(1.0, 500.0, 1.0);
    max_history_spin.set_value(config.borrow().max_history as f64);
    vbox.pack_start(&make_row("Max History", max_history_spin.upcast_ref()), false, false, 0);

    let toggle_key_entry = gtk::Entry::new();
    toggle_key_entry.set_text(&config.borrow().toggle_key);
    toggle_key_entry.set_tooltip_text(Some("Format: Super+V, Ctrl+Alt+H, …"));
    vbox.pack_start(&make_row("Toggle Key", toggle_key_entry.upcast_ref()), false, false, 0);

    // ── Theme ──
    let sep2 = gtk::Separator::new(gtk::Orientation::Horizontal);
    sep2.set_margin_top(12); sep2.set_margin_bottom(8);
    vbox.pack_start(&sep2, false, false, 0);
    vbox.pack_start(&section_label("Theme"), false, false, 0);
    let sep3 = gtk::Separator::new(gtk::Orientation::Horizontal);
    sep3.set_margin_top(4); sep3.set_margin_bottom(8);
    vbox.pack_start(&sep3, false, false, 0);

    // Preset ComboBox
    let preset_combo = gtk::ComboBoxText::new();
    preset_combo.append_text("Custom");
    let presets = preset_themes();
    for (name, _) in &presets {
        preset_combo.append_text(name);
    }

    // Detect current preset
    let current_theme = config.borrow().theme.clone();
    let matched = presets.iter().position(|(_, t)| {
        t.bar_bg == current_theme.bar_bg && t.text_primary == current_theme.text_primary
    });
    preset_combo.set_active(Some(matched.map(|i| i + 1).unwrap_or(0) as u32));

    vbox.pack_start(&make_row("Preset", preset_combo.upcast_ref()), false, false, 0);

    // Font & radius (fine-tune fields)
    let font_entry = gtk::Entry::new();
    font_entry.set_text(&config.borrow().theme.font_family);
    vbox.pack_start(&make_row("Font Family", font_entry.upcast_ref()), false, false, 0);

    let radius_spin = gtk::SpinButton::with_range(0.0, 50.0, 1.0);
    radius_spin.set_value(config.borrow().theme.border_radius as f64);
    vbox.pack_start(&make_row("Border Radius", radius_spin.upcast_ref()), false, false, 0);

    // Selected full theme (updated when preset changes)
    let selected_theme: Rc<RefCell<Theme>> = Rc::new(RefCell::new(config.borrow().theme.clone()));

    // Preset change → update fields + selected_theme
    {
        let font_entry = font_entry.clone();
        let radius_spin = radius_spin.clone();
        let selected_theme = selected_theme.clone();
        preset_combo.connect_changed(move |combo| {
            let idx = combo.active().unwrap_or(0) as usize;
            if idx == 0 { return; } // Custom — keep fields as-is
            if let Some((_, theme)) = presets.get(idx - 1) {
                font_entry.set_text(&theme.font_family);
                radius_spin.set_value(theme.border_radius as f64);
                *selected_theme.borrow_mut() = theme.clone();
            }
        });
    }

    // ── Buttons ──
    let btn_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    btn_row.set_halign(gtk::Align::End);
    btn_row.set_margin_top(20);
    let cancel_btn = gtk::Button::with_label("Cancel");
    let save_btn = gtk::Button::with_label("Save");
    save_btn.style_context().add_class("suggested-action");
    btn_row.pack_start(&cancel_btn, false, false, 0);
    btn_row.pack_start(&save_btn, false, false, 0);
    vbox.pack_start(&btn_row, false, false, 0);

    dialog.show_all();

    { let d = dialog.clone(); cancel_btn.connect_clicked(move |_| d.close()); }

    {
        let dialog = dialog.clone();
        let config = config.clone();
        let provider = provider.clone();
        let state = state.clone();
        save_btn.connect_clicked(move |_| {
            let mut cfg = config.borrow_mut();
            cfg.max_history = max_history_spin.value() as usize;
            cfg.toggle_key = toggle_key_entry.text().to_string();

            // Apply selected preset colors, then override font/radius
            cfg.theme = selected_theme.borrow().clone();
            cfg.theme.font_family = font_entry.text().to_string();
            cfg.theme.border_radius = radius_spin.value() as i32;

            let _ = provider.load_from_data(cfg.theme.to_css().as_bytes());
            state.borrow_mut().max_history = cfg.max_history;

            // Update live hotkey listener with new key
            let _ = hotkey_tx.send(cfg.toggle_key.clone());

            save_config(&cfg);
            dialog.close();
        });
    }
}

fn toggle_bar(
    bar_window: &Rc<gtk::ApplicationWindow>,
    state: &Rc<RefCell<AppState>>,
    cards_box: &Rc<gtk::Box>,
) {
    let visible = state.borrow().visible;
    if visible {
        bar_window.hide();
        state.borrow_mut().visible = false;
    } else {
        rebuild_cards(cards_box, state);
        bar_window.show_all();
        bar_window.present();
        state.borrow_mut().visible = true;
    }
}

fn poll_clipboard(state: &Rc<RefCell<AppState>>, cards_box: &Rc<gtk::Box>) {
    let mut changed = false;

    // Try image first (prevents binary image data being misread as text)
    if let Some((path, w, h)) = read_clipboard_image() {
        if state.borrow_mut().add_image(path, w, h) {
            changed = true;
        }
    }

    // Try text only if no image was found
    if !changed {
        if let Some(text) = read_clipboard_text() {
            if state.borrow_mut().add_text(text) {
                changed = true;
            }
        }
    }

    if changed && state.borrow().visible {
        rebuild_cards(cards_box, state);
    }
}

fn rebuild_cards(cards_box: &gtk::Box, state: &Rc<RefCell<AppState>>) {
    // Clear existing cards
    for child in cards_box.children() {
        cards_box.remove(&child);
    }

    let entries = state.borrow().entries.clone();

    if entries.is_empty() {
        let empty_label = gtk::Label::new(Some("Pano geçmişi boş"));
        empty_label.style_context().add_class("clipman-empty");
        empty_label.set_hexpand(true);
        cards_box.pack_start(&empty_label, true, true, 20);
        cards_box.show_all();
        return;
    }

    for entry in &entries {
        let card = build_card(entry, state, cards_box);
        cards_box.pack_start(&card, false, false, 0);
    }

    cards_box.show_all();
}

fn build_card(
    entry: &ClipEntry,
    state: &Rc<RefCell<AppState>>,
    cards_box_ref: &gtk::Box,
) -> gtk::Widget {
    let card_inner = gtk::Box::new(gtk::Orientation::Vertical, 4);
    card_inner.set_size_request(CARD_WIDTH, CARD_HEIGHT);

    // ── Type icon row ──
    let icon_row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    let type_icon = gtk::Label::new(Some(entry.type_icon()));
    type_icon.style_context().add_class("clipman-card-type-icon");
    icon_row.pack_start(&type_icon, false, false, 0);

    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    icon_row.pack_start(&spacer, true, true, 0);

    if entry.pinned {
        let pin_label = gtk::Label::new(Some("📌"));
        icon_row.pack_start(&pin_label, false, false, 0);
    }

    card_inner.pack_start(&icon_row, false, false, 0);

    // ── Content preview ──
    match &entry.content {
        ClipContent::Image { path, .. } => {
            if let Ok(pixbuf) = Pixbuf::from_file_at_scale(path, CARD_WIDTH - 20, CARD_HEIGHT - 40, true) {
                let image = gtk::Image::from_pixbuf(Some(&pixbuf));
                card_inner.pack_start(&image, true, true, 0);
            } else {
                let fallback = gtk::Label::new(Some(&entry.preview_text()));
                fallback.style_context().add_class("clipman-card-text");
                fallback.set_line_wrap(true);
                fallback.set_max_width_chars(20);
                card_inner.pack_start(&fallback, true, true, 0);
            }
        }
        _ => {
            let text_label = gtk::Label::new(Some(&entry.preview_text()));
            text_label.style_context().add_class("clipman-card-text");
            text_label.set_line_wrap(true);
            text_label.set_max_width_chars(20);
            text_label.set_xalign(0.0);
            text_label.set_yalign(0.0);
            text_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            text_label.set_lines(4);
            card_inner.pack_start(&text_label, true, true, 0);
        }
    }

    // ── Time label ──
    let time_label = gtk::Label::new(Some(&entry.time_ago()));
    time_label.style_context().add_class("clipman-card-time");
    time_label.set_xalign(0.0);
    card_inner.pack_end(&time_label, false, false, 0);

    // ── Clickable card button ──
    let button = gtk::Button::new();
    button.set_relief(gtk::ReliefStyle::None);
    button.set_focus_on_click(false);
    button.style_context().add_class("clipman-card");
    button.add(&card_inner);

    let entry_clone = entry.clone();
    let state_clone = state.clone();

    // Find the bar window to hide it
    button.connect_clicked(move |btn| {
        write_to_clipboard(&entry_clone);

        // Hide the bar window
        if let Some(toplevel) = btn.toplevel() {
            if let Ok(window) = toplevel.downcast::<gtk::Window>() {
                window.hide();
            }
        }
        state_clone.borrow_mut().visible = false;
    });

    // Tooltip with full content
    button.set_tooltip_text(Some(&entry.preview_text()));

    // ── Drag & Drop ──
    {
        let is_image = matches!(&entry.content, ClipContent::Image { .. });
        let is_file = matches!(&entry.content, ClipContent::File(_));

        if is_image {
            let targets = vec![
                gtk::TargetEntry::new("text/uri-list", gtk::TargetFlags::OTHER_APP, 1),
                gtk::TargetEntry::new("image/png", gtk::TargetFlags::OTHER_APP, 2),
            ];
            button.drag_source_set(gdk::ModifierType::BUTTON1_MASK, &targets, gdk::DragAction::COPY);
        } else if is_file {
            let targets = vec![
                gtk::TargetEntry::new("text/uri-list", gtk::TargetFlags::OTHER_APP, 1),
                gtk::TargetEntry::new("text/plain", gtk::TargetFlags::OTHER_APP, 0),
                gtk::TargetEntry::new("UTF8_STRING", gtk::TargetFlags::OTHER_APP, 0),
                gtk::TargetEntry::new("STRING", gtk::TargetFlags::OTHER_APP, 0),
            ];
            button.drag_source_set(gdk::ModifierType::BUTTON1_MASK, &targets, gdk::DragAction::COPY);
        } else {
            // Use GTK's built-in text target set — handles atom negotiation across X11/Wayland
            button.drag_source_set(gdk::ModifierType::BUTTON1_MASK, &[], gdk::DragAction::COPY);
            button.drag_source_add_text_targets();
        }

        button.drag_source_set_icon_name("edit-paste-symbolic");

        let entry_drag = entry.clone();
        button.connect_drag_data_get(move |_, _, selection_data, info, _| {
            match (&entry_drag.content, info) {
                // Image → file URI (Chrome, browsers)
                (ClipContent::Image { path, .. }, 1) => {
                    let uri = format!("file://{}\r\n", path);
                    selection_data.set_uris(&[uri.trim()]);
                }
                // Image → raw pixbuf (GIMP, GTK apps)
                (ClipContent::Image { path, .. }, 2) => {
                    if let Ok(pixbuf) = Pixbuf::from_file(path) {
                        selection_data.set_pixbuf(&pixbuf);
                    }
                }
                // File → URI list
                (ClipContent::File(path), 1) => {
                    let uri = format!("file://{}", path);
                    selection_data.set_uris(&[uri.as_str()]);
                }
                // Text — use set_text() so GTK handles STRING/COMPOUND_TEXT encoding
                _ => {
                    if let Some(text) = entry_drag.raw_text() {
                        selection_data.set_text(&text);
                    }
                }
            }
        });

        // On drag start: make panel invisible (keeps widget realized so drag_data_get fires)
        button.connect_drag_begin(move |btn, _| {
            if let Some(toplevel) = btn.toplevel() {
                if let Ok(window) = toplevel.downcast::<gtk::Window>() {
                    window.set_opacity(0.0);
                }
            }
        });

        // On drag end: actually hide and reset opacity
        let state_drag = state.clone();
        button.connect_drag_end(move |btn, _| {
            if let Some(toplevel) = btn.toplevel() {
                if let Ok(window) = toplevel.downcast::<gtk::Window>() {
                    window.hide();
                    window.set_opacity(1.0);
                }
            }
            state_drag.borrow_mut().visible = false;
        });
    }

    // ── Delete button (shown on hover, top-right corner) ──
    let delete_btn = gtk::Button::with_label("×");
    delete_btn.set_relief(gtk::ReliefStyle::None);
    delete_btn.style_context().add_class("clipman-delete-btn");
    delete_btn.set_halign(gtk::Align::End);
    delete_btn.set_valign(gtk::Align::Start);
    delete_btn.set_margin_top(5);
    delete_btn.set_margin_end(5);
    delete_btn.set_no_show_all(true);
    delete_btn.hide();

    // Hover: show delete button when card is hovered
    let hovered = Rc::new(RefCell::new(false));

    let del = delete_btn.clone();
    let h = hovered.clone();
    button.connect_enter_notify_event(move |_, _| {
        *h.borrow_mut() = true;
        del.show();
        glib::Propagation::Proceed
    });

    let del = delete_btn.clone();
    let h = hovered.clone();
    button.connect_leave_notify_event(move |_, _| {
        *h.borrow_mut() = false;
        let del2 = del.clone();
        let h2 = h.clone();
        glib::timeout_add_local(Duration::from_millis(120), move || {
            if !*h2.borrow() { del2.hide(); }
            glib::ControlFlow::Break
        });
        glib::Propagation::Proceed
    });

    let h = hovered.clone();
    delete_btn.connect_enter_notify_event(move |_, _| {
        *h.borrow_mut() = true;
        glib::Propagation::Proceed
    });

    let del = delete_btn.clone();
    let h = hovered.clone();
    delete_btn.connect_leave_notify_event(move |_, _| {
        *h.borrow_mut() = false;
        let del2 = del.clone();
        let h2 = h.clone();
        glib::timeout_add_local(Duration::from_millis(120), move || {
            if !*h2.borrow() { del2.hide(); }
            glib::ControlFlow::Break
        });
        glib::Propagation::Proceed
    });

    // Delete: if this entry is currently in clipboard, clear clipboard first
    let entry_id = entry.id;
    let entry_for_del = entry.clone();
    let state_del = state.clone();
    let cards_box_del = cards_box_ref.clone();
    delete_btn.connect_clicked(move |_| {
        let is_top = state_del.borrow()
            .entries.first()
            .map(|e| e.id == entry_id)
            .unwrap_or(false);

        if is_top {
            // Clear clipboard so the deleted entry won't re-appear on next poll
            match &entry_for_del.content {
                ClipContent::Image { .. } => {
                    let _ = Command::new("wl-copy").arg("--clear").status();
                }
                _ => {
                    // Write empty string; wl-copy --clear clears all types
                    let _ = Command::new("wl-copy").arg("--clear").status();
                }
            }
        }

        state_del.borrow_mut().remove(entry_id);
        rebuild_cards(&cards_box_del, &state_del);
    });

    // Middle click on the card deletes it (same path as the × button)
    let del = delete_btn.clone();
    button.connect_button_press_event(move |_, ev| {
        if ev.event_type() == gdk::EventType::ButtonPress && ev.button() == 2 {
            del.clicked();
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });

    // Wrap in overlay so delete button floats over the card
    let overlay = gtk::Overlay::new();
    overlay.add(&button);
    overlay.add_overlay(&delete_btn);
    overlay.show_all();
    delete_btn.hide(); // re-hide after show_all
    overlay.upcast::<gtk::Widget>()
}

// libc for signal handling
mod libc {
    extern "C" {
        pub fn signal(signum: i32, handler: usize) -> usize;
    }
    pub const SIGUSR1: i32 = 10;
    pub type c_int = i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_icon_is_packed_argb32() {
        let pixbuf = decode_png(TRAY_ICON_PNGS[0]).expect("22px icon decodes");
        let icon = pixbuf_to_tray_icon(&pixbuf).expect("icon converts");

        assert_eq!((icon.width, icon.height), (22, 22));
        assert_eq!(icon.data.len(), 22 * 22 * 4);

        let px = |x: usize, y: usize| {
            let i = (y * 22 + x) * 4;
            [icon.data[i], icon.data[i + 1], icon.data[i + 2], icon.data[i + 3]]
        };
        // Transparent corner, then two opaque pixels as A,R,G,B.
        assert_eq!(px(0, 0), [0, 0, 0, 0]);
        assert_eq!(px(11, 11), [255, 173, 161, 250]);
        assert_eq!(px(11, 2), [253, 224, 231, 255]);
    }

    #[test]
    fn every_embedded_size_converts() {
        assert_eq!(tray_icons().len(), TRAY_ICON_PNGS.len());
        assert!(decode_png(APP_ICON_PNG).is_some());
    }
}
