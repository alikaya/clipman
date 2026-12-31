use std::cell::{Cell, RefCell};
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
/// Cards never change height; their width fills the panel.
const CARD_HEIGHT: i32 = 240;
const CARD_MIN_WIDTH: i32 = 300;
const CARD_GAP: i32 = 12;
/// Share of the monitor's width the panel covers, in percent.
const WIDTH_PERCENT: i32 = 90;
/// Horizontal padding and border of `.clipman-bar`, both sides.
const BAR_INSET: i32 = 38;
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
    /// Selected card, active filter, status dot
    #[serde(default = "default_accent")]
    accent: String,
    /// Card tint and icon per kind of content
    #[serde(default = "default_text_color")]
    text_color: String,
    #[serde(default = "default_link_color")]
    link_color: String,
    #[serde(default = "default_code_color")]
    code_color: String,
    #[serde(default = "default_file_color")]
    file_color: String,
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
fn default_accent() -> String { "#3beed3".into() }
fn default_text_color() -> String { "#afb9d8".into() }
fn default_link_color() -> String { "#4a90f0".into() }
fn default_code_color() -> String { "#8b6cf0".into() }
fn default_file_color() -> String { "#e0a060".into() }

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
            accent: default_accent(),
            text_color: default_text_color(),
            link_color: default_link_color(),
            code_color: default_code_color(),
            file_color: default_file_color(),
        }
    }
}

impl Theme {
    fn is_light(&self) -> bool {
        gdk::RGBA::parse(&self.text_primary).is_ok_and(|c| luminance(&c) < 0.5)
    }

    /// Glass look shared by every theme. Blur is the compositor's job; GTK3
    /// cannot do it itself.
    fn to_css(&self) -> String {
        let mut css = format!(
            r#"
window.clipman-window {{
  background: transparent;
  color: {text_primary};
  font-family: "{font}";
}}

.clipman-bar {{
  background-color: {bar_bg};
  background-image: linear-gradient(to bottom, rgba(255,255,255,0.05), rgba(255,255,255,0.0) 40%);
  border: 1px solid {border};
  border-radius: {radius}px;
  box-shadow: inset 0 1px 0 rgba(255,255,255,0.18);
  padding: 14px 18px 12px 18px;
}}

.clipman-bar button {{
  background: none;
  border: 1px solid transparent;
  box-shadow: none;
  text-shadow: none;
  min-width: 0;
  min-height: 0;
  padding: 0;
  color: {text_primary};
  transition: background-color 160ms ease, border-color 160ms ease;
}}

.clipman-bar button:focus {{
  border-color: {accent};
}}

.clipman-logo {{
  color: {accent};
}}

.clipman-title {{
  font-size: 21px;
  font-weight: 600;
}}

.clipman-divider {{
  background-color: alpha({text_primary}, 0.16);
  min-width: 1px;
  min-height: 1px;
}}

.clipman-bar button.clipman-filter {{
  border-radius: 10px;
  padding: 7px 11px;
  font-size: 13px;
}}

.clipman-bar button.clipman-filter:hover, .clipman-bar button.clipman-tool:hover {{
  background: {close_hover};
}}

.clipman-bar button.clipman-filter.active {{
  background: alpha({accent}, 0.18);
  border-color: alpha({accent}, 0.25);
}}

.clipman-bar button.clipman-tool {{
  border-radius: 10px;
  padding: 7px;
}}

.clipman-search {{
  background-color: {close_bg};
  border: 1px solid {border};
  border-radius: 10px;
  padding: 3px 6px 3px 11px;
}}

.clipman-search.focused {{
  border-color: {accent};
}}

.clipman-search entry {{
  background: none;
  border: none;
  box-shadow: none;
  min-height: 26px;
  padding: 0;
  color: {text_primary};
  font-size: 13px;
}}

.clipman-key {{
  background-color: {close_bg};
  border: 1px solid {border};
  border-radius: 6px;
  min-width: 20px;
  min-height: 20px;
  padding: 0 4px;
  font-size: 11px;
}}

.clipman-muted {{
  color: mix({text_secondary}, {text_primary}, 0.4);
  font-size: 13px;
}}

.clipman-status {{
  background-color: {accent};
  border-radius: 4px;
  min-width: 8px;
  min-height: 8px;
}}

.clipman-bar button.clipman-page {{
  background: alpha({text_primary}, 0.28);
  border: none;
  border-radius: 3px;
  min-width: 11px;
  min-height: 5px;
}}

.clipman-bar button.clipman-page:hover {{
  background: alpha({text_primary}, 0.5);
}}

.clipman-bar button.clipman-page.active {{
  background: {accent};
  min-width: 18px;
}}

.clipman-card {{
  background-color: {card_bg};
  border: 1px solid {border};
  border-radius: {card_radius}px;
  box-shadow: inset 0 1px 0 rgba(255,255,255,0.10);
  padding: 12px 14px;
  transition: background-color 160ms ease, border-color 160ms ease, box-shadow 160ms ease;
}}

.clipman-card.hover {{
  background-color: {card_hover};
}}

.clipman-card.selected {{
  border-color: {accent};
  box-shadow: inset 0 0 0 1px {accent};
}}

.clipman-card-kind {{
  font-size: 14px;
  font-weight: 500;
}}

.clipman-card-text {{
  font-size: 13px;
}}

.clipman-card-text.short {{
  font-size: 19px;
  font-weight: 600;
}}

.clipman-card-text.code {{
  font-family: "Adwaita Mono, JetBrains Mono, monospace";
  font-size: 13px;
}}

.clipman-link-host {{
  background-color: alpha({text_primary}, 0.16);
  border-radius: 18px;
  min-width: 36px;
  min-height: 36px;
  font-size: 17px;
  font-weight: 600;
}}

.clipman-bar button.clipman-action {{
  border-radius: 7px;
  padding: 4px;
  opacity: 0;
}}

.clipman-bar button.clipman-action.flush {{
  padding-left: 0;
}}

.clipman-bar button.clipman-action.always,
.clipman-card.hover button.clipman-action,
.clipman-card.selected button.clipman-action {{
  opacity: 1;
}}

.clipman-bar button.clipman-action:hover {{
  background: alpha({text_primary}, 0.18);
}}

.clipman-bar button.clipman-action.pinned {{
  color: {accent};
}}

.clipman-bar button.clipman-copy {{
  border-color: alpha({accent}, 0.55);
  color: {accent};
  padding: 4px 8px;
}}

.kind-image, .kind-image .clipman-muted, .kind-image button.clipman-action,
.ink-light, .ink-light .clipman-muted, .ink-light button.clipman-action {{
  color: #ffffff;
}}

.ink-dark, .ink-dark .clipman-muted, .ink-dark button.clipman-action {{
  color: #0b1a20;
}}

.kind-image, .kind-image.hover, .kind-color, .kind-color.hover {{
  background-color: transparent;
}}

.kind-color .clipman-meta {{
  font-size: 18px;
  font-weight: 600;
}}

window.clipman-settings {{
  background-color: {bar_bg};
  background-image: linear-gradient(to bottom, rgba(255,255,255,0.05), rgba(255,255,255,0.0) 40%);
  color: {text_primary};
  font-family: "{font}";
}}

.clipman-settings separator {{
  background: {border};
}}

.clipman-settings entry, .clipman-settings spinbutton, .clipman-settings button {{
  background: {close_bg};
  border: 1px solid {border};
  border-radius: 10px;
  box-shadow: none;
  color: {text_primary};
  text-shadow: none;
}}

.clipman-settings spinbutton entry, .clipman-settings spinbutton button {{
  background: none;
  border: none;
}}

.clipman-settings button:hover {{
  background: {close_hover};
}}

.clipman-settings entry:focus, .clipman-settings spinbutton:focus, .clipman-settings button:focus {{
  border-color: {accent};
}}

.clipman-settings button.suggested-action {{
  background: alpha({accent}, 0.26);
  border-color: alpha({accent}, 0.60);
}}

.clipman-settings button.suggested-action:hover {{
  background: alpha({accent}, 0.42);
}}

/* Popups are separate surfaces without blur: stack the tint until it is solid. */
.clipman-settings menu {{
  background: linear-gradient({bar_bg}, {bar_bg}), linear-gradient({bar_bg}, {bar_bg}), linear-gradient({bar_bg}, {bar_bg});
  border: 1px solid {border};
  color: {text_primary};
}}

.clipman-settings menu menuitem:hover {{
  background: alpha({accent}, 0.30);
  color: {text_primary};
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
            font = self.font_family,
            accent = self.accent,
        );

        for (class, tint) in [
            ("kind-text", &self.text_color),
            ("kind-link", &self.link_color),
            ("kind-code", &self.code_color),
            ("kind-file", &self.file_color),
        ] {
            css.push_str(&format!(
                r#"
.{class} {{
  background-image: linear-gradient(to bottom, alpha({tint}, 0.10), alpha({tint}, 0.20));
}}

.{class} .clipman-card-icon {{
  color: mix({tint}, {text_primary}, 0.15);
}}
"#,
                text_primary = self.text_primary,
            ));
        }
        css.push_str(&format!(
            r#"
.kind-text.selected {{
  background-image: linear-gradient(to bottom, alpha({accent}, 0.20), alpha({accent}, 0.10));
}}

.kind-text.selected .clipman-card-icon, .kind-text.selected .clipman-card-kind,
.clipman-bar button.clipman-copy {{
  color: {accent_ink};
}}
"#,
            accent = self.accent,
            accent_ink = if self.is_light() { ink(&self.accent, true) } else { self.accent.clone() },
        ));
        css
    }
}

// ─── Icons ───────────────────────────────────────────────────────────────────

/// Line icons on a 24×24 grid. Only their alpha is used: `icon()` paints them in
/// the widget's CSS `color`.
fn icon_path(name: &str) -> &'static str {
    match name {
        "logo" => r#"<g fill="white" stroke="none"><path d="M12 2 23 7.5 12 13 1 7.5Z"/><path opacity=".8" d="M1 12 4.5 10.2 12 14 19.5 10.2 23 12 12 17.5Z"/><path opacity=".6" d="M1 16.5 4.5 14.7 12 18.5 19.5 14.7 23 16.5 12 22Z"/></g>"#,
        "all" => r#"<rect x="3.5" y="3.5" width="7" height="7" rx="2"/><rect x="13.5" y="3.5" width="7" height="7" rx="2"/><rect x="3.5" y="13.5" width="7" height="7" rx="2"/><rect x="13.5" y="13.5" width="7" height="7" rx="2"/>"#,
        "pin" => r#"<g transform="rotate(45 12 12)"><path d="M9 3h6M10 3v7l-3.5 4.5h11L14 10V3M12 14.5V22"/></g>"#,
        "text" => r#"<path d="M4.5 7.5V4.5h15v3M12 4.5v15M8.5 19.5h7"/>"#,
        "image" => r#"<rect x="3" y="4" width="18" height="16" rx="2.5"/><path d="m3.5 17 5-5.5 4 4 3-3 5 4.5"/><circle cx="15.5" cy="8.5" r="1"/>"#,
        "link" => r#"<path d="M10 14a4.5 4.5 0 0 0 6.4 0l3.3-3.3a4.5 4.5 0 0 0-6.4-6.4L12 5.6M14 10a4.5 4.5 0 0 0-6.4 0l-3.3 3.3a4.5 4.5 0 0 0 6.4 6.4l1.3-1.3"/>"#,
        "code" => r#"<path d="m8 6-6 6 6 6M16 6l6 6-6 6"/>"#,
        "color" => r#"<path d="M12 2.5S5 10 5 14.5a7 7 0 0 0 14 0C19 10 12 2.5 12 2.5Z"/>"#,
        "file" => r#"<path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8ZM14 3v5h5"/>"#,
        "search" => r#"<circle cx="10.5" cy="10.5" r="7"/><path d="m16 16 5 5"/>"#,
        "trash" => r#"<path d="M3.5 6.5h17M9 6.5v-3h6v3M5.5 6.5l1 14h11l1-14M10 10.5v6M14 10.5v6"/>"#,
        "close" => r#"<path d="M5 5l14 14M19 5 5 19"/>"#,
        "enter" => r#"<path d="M20 5v6a3 3 0 0 1-3 3H4M8.5 9.5 4 14l4.5 4.5"/>"#,
        "left" => r#"<path d="M20 12H4M10 6l-6 6 6 6"/>"#,
        "right" => r#"<path d="M4 12h16M14 6l6 6-6 6"/>"#,
        "open" => r#"<path d="M6 18 18 6M8 6h10v10"/>"#,
        _ => "",
    }
}

fn icon(name: &str, size: i32) -> gtk::DrawingArea {
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{0}" height="{0}" viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">{1}</svg>"#,
        size * 2,
        icon_path(name),
    );
    let loader = gdk_pixbuf::PixbufLoader::new();
    let loaded = loader.write(svg.as_bytes()).is_ok();
    let pixbuf = if loader.close().is_ok() && loaded { loader.pixbuf() } else { None };

    let area = gtk::DrawingArea::new();
    area.set_size_request(size, size);
    area.set_halign(gtk::Align::Center);
    area.set_valign(gtk::Align::Center);
    area.connect_draw(move |w, cr| {
        if let Some(pixbuf) = &pixbuf {
            let ctx = w.style_context();
            let c = ctx.color(ctx.state());
            cr.scale(0.5, 0.5);
            cr.push_group();
            cr.set_source_pixbuf(pixbuf, 0.0, 0.0);
            let _ = cr.paint();
            if let Ok(mask) = cr.pop_group() {
                cr.set_source_rgba(c.red(), c.green(), c.blue(), c.alpha());
                let _ = cr.mask(&mask);
            }
        }
        glib::Propagation::Proceed
    });
    area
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
                truncate_chars(&trimmed, 340)
            }
            ClipContent::Link(url) => {
                truncate_chars(url, 40)
            }
            ClipContent::Image { width, height, .. } => {
                format!("{} × {}", width, height)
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

    fn kind(&self) -> Kind {
        match &self.content {
            ClipContent::Image { .. } => Kind::Image,
            ClipContent::Link(_) => Kind::Link,
            ClipContent::File(_) => Kind::File,
            ClipContent::Text(t) => {
                if let Some(rgba) = parse_color(t) {
                    Kind::Color(rgba)
                } else if let Some(lang) = detect_code(t) {
                    Kind::Code(lang)
                } else {
                    Kind::Text
                }
            }
        }
    }

    fn matches(&self, filter: Filter, query: &str) -> bool {
        let in_filter = match filter {
            Filter::All => true,
            Filter::Pinned => self.pinned,
            Filter::Text => matches!(self.kind(), Kind::Text | Kind::Color(_) | Kind::File),
            Filter::Image => matches!(self.kind(), Kind::Image),
            Filter::Link => matches!(self.kind(), Kind::Link),
            Filter::Code => matches!(self.kind(), Kind::Code(_)),
        };
        in_filter
            && (query.is_empty()
                || fold(&self.raw_text().unwrap_or_else(|| self.preview_text())).contains(&fold(query)))
    }

    fn time_ago(&self) -> String {
        if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&self.timestamp) {
            let now = Utc::now();
            let diff = now.signed_duration_since(dt);
            if diff.num_seconds() < 60 {
                "Şimdi".to_string()
            } else if diff.num_minutes() < 60 {
                format!("{} dk", diff.num_minutes())
            } else if diff.num_hours() < 24 {
                format!("{} sa", diff.num_hours())
            } else {
                format!("{} gün", diff.num_days())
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

/// What a card shows. Code and colours are recognised when drawing; the history
/// file still stores them as plain text.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Text,
    Image,
    Link,
    File,
    Code(&'static str),
    Color(gdk::RGBA),
}

impl Kind {
    /// (CSS class, icon, label)
    fn look(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Kind::Text => ("kind-text", "text", "Metin"),
            Kind::Image => ("kind-image", "image", "Görsel"),
            Kind::Link => ("kind-link", "link", "Bağlantı"),
            Kind::File => ("kind-file", "file", "Dosya"),
            Kind::Code(_) => ("kind-code", "code", "Kod"),
            Kind::Color(_) => ("kind-color", "color", "Renk"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Filter {
    All,
    Pinned,
    Text,
    Image,
    Link,
    Code,
}

const FILTERS: [(Filter, &str, &str); 6] = [
    (Filter::All, "all", "Tümü"),
    (Filter::Pinned, "pin", "Sabitler"),
    (Filter::Text, "text", "Metin"),
    (Filter::Image, "image", "Görsel"),
    (Filter::Link, "link", "Bağlantı"),
    (Filter::Code, "code", "Kod"),
];

/// Case folding for search that treats I, İ, ı and i as the same letter.
fn fold(s: &str) -> String {
    s.replace(['I', 'İ', 'ı'], "i").to_lowercase()
}

fn parse_color(text: &str) -> Option<gdk::RGBA> {
    let t = text.trim();
    let hex = t.strip_prefix('#').is_some_and(|h| {
        h.chars().all(|c| c.is_ascii_hexdigit())
            // "#123" is more likely an issue number than a colour
            && (h.len() == 6 || (h.len() == 3 && h.chars().any(|c| c.is_ascii_alphabetic())))
    });
    let func = t.len() < 40 && (t.starts_with("rgb(") || t.starts_with("rgba("));
    if hex || func { gdk::RGBA::parse(t).ok() } else { None }
}

/// Guesses the language of a snippet; `None` means it reads as prose.
fn detect_code(text: &str) -> Option<&'static str> {
    let t = text.trim();
    if t.len() < 6 {
        return None;
    }
    if t.starts_with(['{', '[']) && t.len() < 200_000 && serde_json::from_str::<serde_json::Value>(t).is_ok() {
        return Some("JSON");
    }
    let head: String = t.chars().take(4000).collect();
    let has = |p: &str| head.contains(p);
    let line_starts = |p: &str| head.lines().any(|l| l.trim_start().starts_with(p));
    let upper = head.to_uppercase();

    if t.starts_with('<') && (has("</") || has("/>")) {
        return Some("HTML");
    }
    if (has("fn ") && has("(") && has("{")) || has("let mut ") || (line_starts("impl ") && has("{"))
        || (line_starts("use ") && has("::")) {
        return Some("Rust");
    }
    if (line_starts("def ") && has("):")) || (line_starts("from ") && has(" import ")) || line_starts("import os") {
        return Some("Python");
    }
    if (line_starts("function ") && has("{")) || (has("=>") && has("("))
        || ((line_starts("const ") || line_starts("let ")) && has(" = ")) {
        return Some("JavaScript");
    }
    if (upper.starts_with("SELECT ") && upper.contains("FROM ")) || upper.starts_with("INSERT INTO ")
        || (upper.starts_with("UPDATE ") && upper.contains(" SET ")) {
        return Some("SQL");
    }
    let mut words = t.split_whitespace();
    let (first, second) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
    let shell = ["sudo", "cargo", "npm", "pacman", "yay", "systemctl", "docker", "curl", "ssh", "pkill", "hyprctl", "chmod", "mkdir"]
        .contains(&first)
        // "git" is also a Turkish verb
        || (first == "git" && ["add", "commit", "push", "pull", "status", "log", "diff", "checkout", "switch", "clone", "merge", "rebase", "stash", "fetch"].contains(&second));
    if t.starts_with("#!/") || (shell && !second.is_empty() && t.is_ascii()) {
        return Some("Shell");
    }
    let lines: Vec<&str> = head.lines().map(str::trim_end).filter(|l| !l.is_empty()).collect();
    let codey = lines.iter().filter(|l| l.ends_with([';', '{', '}'])).count();
    (lines.len() >= 2 && codey * 2 >= lines.len()).then_some("")
}

/// Theme colour as "#rrggbb" for text on a card: lightened on dark themes,
/// darkened on light ones.
fn ink(color: &str, light_theme: bool) -> String {
    let c = gdk::RGBA::parse(color).unwrap_or(gdk::RGBA::new(0.5, 0.5, 0.5, 1.0));
    let ch = |v: f64| ((if light_theme { v * 0.6 } else { v + (1.0 - v) * 0.3 }) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", ch(c.red()), ch(c.green()), ch(c.blue()))
}

/// Pango markup for a snippet: keywords, calls and strings get a theme colour.
fn highlight(code: &str, theme: &Theme) -> String {
    const KEYWORDS: [&str; 40] = [
        "fn", "let", "mut", "pub", "use", "impl", "struct", "enum", "match", "mod", "const", "static",
        "if", "else", "for", "while", "loop", "in", "return", "async", "await", "def", "class", "import",
        "from", "function", "var", "new", "true", "false", "null", "None", "self", "SELECT", "FROM",
        "WHERE", "INSERT", "UPDATE", "SET", "sudo",
    ];
    let light = theme.is_light();
    let keyword = ink(&theme.code_color, light);
    let call = ink(&theme.file_color, light);
    let string = ink(&theme.accent, light);
    let paint = |color: &str, s: &str| {
        format!("<span foreground=\"{color}\">{}</span>", glib::markup_escape_text(s))
    };

    let chars: Vec<char> = code.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let start = i;
        let c = chars[i];
        i += 1;
        if c.is_alphabetic() || c == '_' {
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') { i += 1; }
            let word: String = chars[start..i].iter().collect();
            if KEYWORDS.contains(&word.as_str()) {
                out.push_str(&paint(&keyword, &word));
            } else if chars.get(i) == Some(&'(') {
                out.push_str(&paint(&call, &word));
            } else {
                out.push_str(&glib::markup_escape_text(&word));
            }
        } else if c == '"' {
            while i < chars.len() && chars[i] != '"' && chars[i] != '\n' { i += 1; }
            if chars.get(i) == Some(&'"') { i += 1; }
            out.push_str(&paint(&string, &chars[start..i].iter().collect::<String>()));
        } else {
            out.push_str(&glib::markup_escape_text(&c.to_string()));
        }
    }
    out
}

/// "https://github.com/hyprwm/Hyprland" → ("Hyprland", "github.com/hyprwm")
fn link_parts(url: &str) -> (String, String) {
    let rest = url.trim().split_once("://").map_or(url.trim(), |(_, r)| r);
    let rest = rest.split(['?', '#']).next().unwrap_or(rest).trim_end_matches('/');
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    match rest.rsplit_once('/') {
        Some((parent, last)) => (last.to_string(), parent.to_string()),
        None => (rest.to_string(), rest.to_string()),
    }
}

// ─── Config ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Config {
    #[serde(default)]
    theme: Theme,
    #[serde(default = "default_max_history")]
    max_history: usize,
    #[serde(default = "default_width_percent")]
    width_percent: i32,
    #[serde(default = "default_toggle_key")]
    toggle_key: String,
}

fn default_max_history() -> usize { MAX_HISTORY }
fn default_width_percent() -> i32 { WIDTH_PERCENT }
fn default_toggle_key() -> String { "Super+V".into() }

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            max_history: MAX_HISTORY,
            width_percent: WIDTH_PERCENT,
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
    filter: Filter,
    query: String,
    /// Index into the filtered list.
    selected: usize,
}

impl AppState {
    fn new(max_history: usize) -> Self {
        let entries = load_history();
        let next_id = entries.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        // Pinned entries sort first, so the last copied one is the newest by id
        let last_clip_text = entries.iter().max_by_key(|e| e.id)
            .and_then(|e| e.raw_text())
            .unwrap_or_default();
        Self {
            entries,
            next_id,
            last_clip_text,
            max_history,
            visible: false,
            filter: Filter::All,
            query: String::new(),
            selected: 0,
        }
    }

    fn add_text(&mut self, text: String) -> bool {
        if text.trim() == self.last_clip_text.trim() {
            return false;
        }
        self.last_clip_text = text.clone();

        // Copying a pinned entry must not leave a second, unpinned copy behind
        if self.entries.iter().any(|e| e.pinned && e.raw_text().is_some_and(|t| t.trim() == text.trim())) {
            return false;
        }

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
        // The clipboard is polled, so the same image arrives again and again.
        // Pinned entries sort first: look at the newest entry, not the first one.
        let same = |e: &ClipEntry| matches!(&e.content, ClipContent::Image { path: p, .. } if *p == path);
        if self.newest().is_some_and(same) || self.entries.iter().any(|e| e.pinned && same(e)) {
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

    fn newest(&self) -> Option<&ClipEntry> {
        self.entries.iter().max_by_key(|e| e.id)
    }

    fn filtered(&self) -> Vec<&ClipEntry> {
        self.entries.iter().filter(|e| e.matches(self.filter, &self.query)).collect()
    }

    fn toggle_pin(&mut self, id: u64) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id) {
            e.pinned = !e.pinned;
        }
        self.truncate(); // also re-sorts
        save_history(&self.entries);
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

    bar_window.style_context().add_class("clipman-window");

    bar_window.init_layer_shell();
    // Compositor blur rules match on this name.
    bar_window.set_namespace("clipman");
    bar_window.set_layer(Layer::Overlay);
    bar_window.set_anchor(Edge::Bottom, true);
    bar_window.set_layer_shell_margin(Edge::Bottom, BAR_MARGIN);
    bar_window.set_keyboard_mode(gtk_layer_shell::KeyboardMode::OnDemand);

    let (bar, bar_root) = build_bar(bar_window.upcast_ref(), &state, &config, &provider);
    bar_window.add(&bar_root);

    // ── Clipboard polling ──
    {
        let state = state.clone();
        let bar = bar.clone();
        glib::timeout_add_local(Duration::from_millis(POLL_INTERVAL_MS as u64), move || {
            poll_clipboard(&state, &bar);
            glib::ControlFlow::Continue
        });
    }

    // ── Global hotkey (XGrabKey) + SIGUSR1 fallback ──
    {
        let state_hk = state.clone();
        let bar_hk = bar.clone();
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
            toggle_bar(&bar_hk, &state_hk);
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

            let state = state.clone();
            let bar = bar.clone();
            let app = app.clone();
            let config = config.clone();
            let provider = provider.clone();
            glib::timeout_add_local(Duration::from_millis(100), move || {
                loop {
                    match tray_rx.try_recv() {
                        Ok(TrayAction::Toggle) => toggle_bar(&bar, &state),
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
        ("Hyprland", Theme {
            bar_bg: "rgba(22, 31, 36, 0.82)".into(),
            card_bg: "rgba(41, 50, 57, 0.55)".into(),
            card_hover_bg: "rgba(56, 66, 75, 0.75)".into(),
            text_primary: "#e6ebf2".into(),
            text_secondary: "#8893ab".into(),
            close_bg: "rgba(175, 185, 216, 0.08)".into(),
            close_hover_bg: "rgba(175, 185, 216, 0.17)".into(),
            border_color: "rgba(175, 185, 216, 0.20)".into(),
            border_radius: 18,
            font_family: "Rubik, Adwaita Sans, Inter, sans-serif".into(),
            ..Theme::default()
        }),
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
            ..Theme::default()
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
            ..Theme::default()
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
            ..Theme::default()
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
            ..Theme::default()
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
            ..Theme::default()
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
            ..Theme::default()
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
            ..Theme::default()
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
            ..Theme::default()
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
            ..Theme::default()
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
            ..Theme::default()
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
    dialog.style_context().add_class("clipman-settings");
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

/// Widgets of the panel that change after it is built.
struct Bar {
    window: gtk::Window,
    cards: gtk::Box,
    pager: gtk::Box,
    count: gtk::Label,
    search: gtk::Entry,
    config: Rc<RefCell<Config>>,
    provider: Rc<gtk::CssProvider>,
    /// Cards per page and their width, from the monitor the panel opens on
    layout: Cell<(usize, i32)>,
}

impl Bar {
    fn page_size(&self) -> usize {
        self.layout.get().0
    }

    /// Sizes the panel for a monitor of the given width.
    fn fit(&self, monitor_width: i32) {
        let percent = self.config.borrow().width_percent.clamp(30, 100);
        let inner = monitor_width * percent / 100 - BAR_INSET;
        let n = ((inner + CARD_GAP) / (CARD_MIN_WIDTH + CARD_GAP)).max(1);
        self.layout.set((n as usize, (inner - (n - 1) * CARD_GAP) / n));
        self.cards.set_size_request(inner, CARD_HEIGHT);
    }

    /// Picks up colours and width edited in config.json since the panel was last open.
    fn reload_look(&self) {
        let Some(new) = config_path()
            .and_then(|p| fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str::<Config>(&t).ok())
        else { return };
        let _ = self.provider.load_from_data(new.theme.to_css().as_bytes());
        let mut config = self.config.borrow_mut();
        config.theme = new.theme;
        config.width_percent = new.width_percent;
    }
}

/// The monitor Hyprland has focused; GTK cannot tell before the panel is mapped.
fn focused_monitor() -> Option<gdk::Monitor> {
    let display = gdk::Display::default()?;
    let focused = || {
        let out = Command::new("hyprctl").args(["monitors", "-j"]).output().ok()?;
        let list: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).ok()?;
        let m = list.into_iter().find(|m| m["focused"] == true)?;
        let (x, y) = (m["x"].as_i64()? as i32, m["y"].as_i64()? as i32);
        (0..display.n_monitors())
            .filter_map(|i| display.monitor(i))
            .find(|m| (m.geometry().x(), m.geometry().y()) == (x, y))
    };
    focused().or_else(|| display.monitor(0))
}

fn with_class<W: IsA<gtk::Widget>>(widget: W, class: &str) -> W {
    for c in class.split(' ') {
        widget.style_context().add_class(c);
    }
    widget
}

fn set_class(widget: &impl IsA<gtk::Widget>, class: &str, on: bool) {
    let ctx = widget.style_context();
    if on { ctx.add_class(class) } else { ctx.remove_class(class) }
}

fn icon_button(name: &str, size: i32, class: &str, tooltip: &str) -> gtk::Button {
    let button = with_class(gtk::Button::new(), class);
    button.add(&icon(name, size));
    button.set_focus_on_click(false);
    button.set_tooltip_text(Some(tooltip));
    button.set_valign(gtk::Align::Center);
    button
}

fn divider(orientation: gtk::Orientation) -> gtk::Box {
    with_class(gtk::Box::new(orientation, 0), "clipman-divider")
}

fn key_cap(child: &impl IsA<gtk::Widget>) -> gtk::Box {
    let cap = with_class(gtk::Box::new(gtk::Orientation::Horizontal, 0), "clipman-key");
    cap.set_valign(gtk::Align::Center);
    cap.pack_start(child, true, false, 0);
    cap
}

fn build_bar(
    window: &gtk::Window,
    state: &Rc<RefCell<AppState>>,
    config: &Rc<RefCell<Config>>,
    provider: &Rc<gtk::CssProvider>,
) -> (Rc<Bar>, gtk::Box) {
    use gtk::Orientation::{Horizontal, Vertical};

    let root = with_class(gtk::Box::new(Vertical, 14), "clipman-bar");

    // ── Header: brand, filters, search, tools ──
    let header = gtk::Box::new(Horizontal, 12);
    header.pack_start(&with_class(icon("logo", 30), "clipman-logo"), false, false, 0);
    header.pack_start(&with_class(gtk::Label::new(Some("Clipman")), "clipman-title"), false, false, 0);
    let sep = divider(Vertical);
    sep.set_margin_top(8);
    sep.set_margin_bottom(8);
    sep.set_margin_start(6);
    header.pack_start(&sep, false, false, 0);

    let filter_box = gtk::Box::new(Horizontal, 4);
    let filter_buttons: Vec<gtk::Button> = FILTERS
        .iter()
        .map(|(_, icon_name, label)| {
            let content = gtk::Box::new(Horizontal, 8);
            content.pack_start(&icon(icon_name, 17), false, false, 0);
            content.pack_start(&gtk::Label::new(Some(label)), false, false, 0);
            let button = with_class(gtk::Button::new(), "clipman-filter");
            button.set_focus_on_click(false);
            button.set_valign(gtk::Align::Center);
            button.add(&content);
            filter_box.pack_start(&button, false, false, 0);
            button
        })
        .collect();
    set_class(&filter_buttons[0], "active", true);
    header.pack_start(&filter_box, false, false, 0);

    let close_btn = icon_button("close", 18, "clipman-tool", "Kapat");
    let clear_btn = icon_button("trash", 18, "clipman-tool", "Temizle (sabitler kalır)");
    header.pack_end(&close_btn, false, false, 0);
    header.pack_end(&clear_btn, false, false, 0);
    let sep = divider(Vertical);
    sep.set_margin_top(8);
    sep.set_margin_bottom(8);
    header.pack_end(&sep, false, false, 0);

    let search = gtk::Entry::new();
    search.set_has_frame(false);
    search.set_placeholder_text(Some("Panoda ara"));
    search.set_width_chars(20);
    let search_box = with_class(gtk::Box::new(Horizontal, 8), "clipman-search");
    search_box.set_valign(gtk::Align::Center);
    search_box.pack_start(&with_class(icon("search", 16), "clipman-muted"), false, false, 0);
    search_box.pack_start(&search, true, true, 0);
    search_box.pack_start(&key_cap(&gtk::Label::new(Some("/"))), false, false, 0);
    header.pack_end(&search_box, false, false, 0);
    root.pack_start(&header, false, false, 0);

    // ── Cards ──
    let cards = gtk::Box::new(Horizontal, CARD_GAP);
    root.pack_start(&cards, false, false, 0);
    root.pack_start(&divider(Horizontal), false, false, 0);

    // ── Footer: count, pages, keys ──
    let footer = gtk::Box::new(Horizontal, 8);
    let dot = with_class(gtk::Box::new(Horizontal, 0), "clipman-status");
    dot.set_valign(gtk::Align::Center);
    dot.set_margin_start(6);
    let count = with_class(gtk::Label::new(None), "clipman-muted");
    footer.pack_start(&dot, false, false, 0);
    footer.pack_start(&count, false, false, 0);
    let pager = gtk::Box::new(Horizontal, 6);
    footer.set_center_widget(Some(&pager));

    let keys = gtk::Box::new(Horizontal, 6);
    let hint = |caps: &[gtk::Box], text: &str| {
        for cap in caps {
            keys.pack_start(cap, false, false, 0);
        }
        let label = with_class(gtk::Label::new(Some(text)), "clipman-muted");
        label.set_margin_end(14);
        keys.pack_start(&label, false, false, 0);
    };
    hint(&[key_cap(&icon("left", 12)), key_cap(&icon("right", 12))], "Gezin");
    hint(&[key_cap(&icon("enter", 12))], "Kopyala");
    hint(&[key_cap(&gtk::Label::new(Some("Esc")))], "Kapat");
    footer.pack_end(&keys, false, false, 0);
    root.pack_start(&footer, false, false, 0);

    let bar = Rc::new(Bar {
        window: window.clone(),
        cards,
        pager,
        count,
        search,
        config: config.clone(),
        provider: provider.clone(),
        layout: Cell::new((1, CARD_MIN_WIDTH)),
    });
    bar.fit(1920);

    // ── Wiring ──
    {
        let (bar, state) = (bar.clone(), state.clone());
        close_btn.connect_clicked(move |_| hide_bar(&bar, &state));
    }
    {
        let (bar, state) = (bar.clone(), state.clone());
        clear_btn.connect_clicked(move |_| {
            state.borrow_mut().clear();
            rebuild_cards(&bar, &state);
        });
    }
    for (i, button) in filter_buttons.iter().enumerate() {
        let (bar, state, all) = (bar.clone(), state.clone(), filter_buttons.clone());
        button.connect_clicked(move |_| {
            for (j, b) in all.iter().enumerate() {
                set_class(b, "active", i == j);
            }
            {
                let mut st = state.borrow_mut();
                st.filter = FILTERS[i].0;
                st.selected = 0;
            }
            rebuild_cards(&bar, &state);
        });
    }
    {
        let (weak, state) = (Rc::downgrade(&bar), state.clone());
        bar.search.connect_changed(move |entry| {
            let Some(bar) = weak.upgrade() else { return };
            {
                let mut st = state.borrow_mut();
                st.query = entry.text().trim().to_string();
                st.selected = 0;
            }
            rebuild_cards(&bar, &state);
        });
    }
    for focused in [true, false] {
        let search_box = search_box.clone();
        let on_focus = move |_: &gtk::Entry, _: &gdk::EventFocus| {
            set_class(&search_box, "focused", focused);
            glib::Propagation::Proceed
        };
        if focused {
            bar.search.connect_focus_in_event(on_focus);
        } else {
            bar.search.connect_focus_out_event(on_focus);
        }
    }
    {
        let (weak, state) = (Rc::downgrade(&bar), state.clone());
        window.connect_key_press_event(move |window, event| {
            use gdk::keys::constants as key;
            let Some(bar) = weak.upgrade() else { return glib::Propagation::Proceed };
            match event.keyval() {
                key::Escape => hide_bar(&bar, &state),
                key::Left => move_selection(&bar, &state, -1),
                key::Right => move_selection(&bar, &state, 1),
                // A button focused with Tab keeps its own Enter
                key::Return | key::KP_Enter
                    if !window.focused_widget().is_some_and(|w| w.is::<gtk::Button>()) =>
                {
                    let entry = {
                        let st = state.borrow();
                        st.filtered().get(st.selected).map(|e| (*e).clone())
                    };
                    if let Some(entry) = entry {
                        copy_entry(&bar, &state, &entry);
                    }
                }
                key::slash if !bar.search.has_focus() => bar.search.grab_focus(),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
    }
    {
        let (weak, state) = (Rc::downgrade(&bar), state.clone());
        window.add_events(gdk::EventMask::SCROLL_MASK);
        window.connect_scroll_event(move |_, event| {
            let Some(bar) = weak.upgrade() else { return glib::Propagation::Proceed };
            let page = state.borrow().selected / bar.page_size();
            match event.direction() {
                gdk::ScrollDirection::Up | gdk::ScrollDirection::Left => {
                    go_to_page(&bar, &state, page.saturating_sub(1))
                }
                gdk::ScrollDirection::Down | gdk::ScrollDirection::Right => {
                    go_to_page(&bar, &state, page + 1)
                }
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
    }

    rebuild_cards(&bar, state);
    (bar, root)
}

fn hide_bar(bar: &Bar, state: &Rc<RefCell<AppState>>) {
    bar.window.hide();
    state.borrow_mut().visible = false;
}

fn copy_entry(bar: &Bar, state: &Rc<RefCell<AppState>>, entry: &ClipEntry) {
    write_to_clipboard(entry);
    hide_bar(bar, state);
}

fn toggle_bar(bar: &Rc<Bar>, state: &Rc<RefCell<AppState>>) {
    if state.borrow().visible {
        hide_bar(bar, state);
        return;
    }
    state.borrow_mut().selected = 0;
    bar.reload_look();
    if let Some(monitor) = focused_monitor() {
        bar.window.set_monitor(&monitor);
        bar.fit(monitor.geometry().width());
    }
    bar.search.set_text("");
    rebuild_cards(bar, state);
    bar.window.show_all();
    bar.window.present();
    // Arrow keys and Enter drive the cards until "/" is pressed
    bar.window.set_focus(None::<&gtk::Widget>);
    state.borrow_mut().visible = true;
}

fn poll_clipboard(state: &Rc<RefCell<AppState>>, bar: &Rc<Bar>) {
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
        rebuild_cards(bar, state);
    }
}

fn move_selection(bar: &Rc<Bar>, state: &Rc<RefCell<AppState>>, delta: isize) {
    let page_size = bar.page_size();
    let (old, new) = {
        let mut st = state.borrow_mut();
        let last = st.filtered().len().saturating_sub(1);
        let old = st.selected;
        st.selected = old.saturating_add_signed(delta).min(last);
        (old, st.selected)
    };
    if old / page_size != new / page_size {
        rebuild_cards(bar, state);
        return;
    }
    for (i, card) in bar.cards.children().iter().enumerate() {
        if let Some(inner) = card.downcast_ref::<gtk::EventBox>().and_then(|c| c.child()) {
            set_class(&inner, "selected", i == new % page_size);
        }
    }
}

fn go_to_page(bar: &Rc<Bar>, state: &Rc<RefCell<AppState>>, page: usize) {
    {
        let mut st = state.borrow_mut();
        let first = page * bar.page_size();
        if first >= st.filtered().len() || page == st.selected / bar.page_size() {
            return;
        }
        st.selected = first;
    }
    rebuild_cards(bar, state);
}

/// Redraws the current page, the page dots and the count.
fn rebuild_cards(bar: &Rc<Bar>, state: &Rc<RefCell<AppState>>) {
    for child in bar.cards.children().iter().chain(&bar.pager.children()) {
        child.parent().and_then(|p| p.downcast::<gtk::Box>().ok()).inspect(|p| p.remove(child));
    }

    let page_size = bar.page_size();
    let (entries, total, selected, has_history) = {
        let mut st = state.borrow_mut();
        let total = st.filtered().len();
        st.selected = st.selected.min(total.saturating_sub(1));
        let first = st.selected / page_size * page_size;
        let page: Vec<ClipEntry> = st.filtered().into_iter().skip(first).take(page_size).cloned().collect();
        (page, total, st.selected, !st.entries.is_empty())
    };

    bar.count.set_text(&format!("{total} öğe"));

    if entries.is_empty() {
        let text = if has_history { "Eşleşen öğe yok" } else { "Kopyaladıkların burada görünür" };
        let empty = with_class(gtk::Label::new(Some(text)), "clipman-muted");
        bar.cards.pack_start(&empty, true, true, 0);
    }
    for (i, entry) in entries.iter().enumerate() {
        let card = build_card(entry, i == selected % page_size, state, bar);
        bar.cards.pack_start(&card, false, false, 0);
    }
    bar.cards.show_all();

    // At most nine dots, centred on the current page
    let pages = total.div_ceil(page_size);
    let current = selected / page_size;
    if pages > 1 {
        let first = current.saturating_sub(4).min(pages.saturating_sub(9));
        for page in first..pages.min(first + 9) {
            let dot = with_class(gtk::Button::new(), "clipman-page");
            set_class(&dot, "active", page == current);
            dot.set_focus_on_click(false);
            dot.set_valign(gtk::Align::Center);
            dot.set_tooltip_text(Some(&format!("Sayfa {}", page + 1)));
            let (bar_ref, state) = (bar.clone(), state.clone());
            dot.connect_clicked(move |_| go_to_page(&bar_ref, &state, page));
            bar.pager.pack_start(&dot, false, false, 0);
        }
    }
    bar.pager.show_all();
}

fn luminance(c: &gdk::RGBA) -> f64 {
    0.299 * c.red() + 0.587 * c.green() + 0.114 * c.blue()
}

/// Size an image is decoded at: it fills the card, unless it is so elongated that
/// filling would need a huge buffer; then it is fitted inside instead.
fn art_size(width: u32, height: u32, card_width: i32) -> (i32, i32) {
    const MAX_OVERFLOW: f64 = 8.0;
    let (w, h) = (width.max(1) as f64, height.max(1) as f64);
    let (sx, sy) = (card_width as f64 / w, CARD_HEIGHT as f64 / h);
    let (fit, fill) = (sx.min(sy), sx.max(sy));
    let scale = if fill / fit > MAX_OVERFLOW { fit } else { fill };
    ((w * scale).ceil() as i32, (h * scale).ceil() as i32)
}

/// Paints image and colour cards edge to edge, below the card's own content.
fn draw_card_art(card: &gtk::Box, cr: &gtk::cairo::Context, kind: Kind, art: Option<&Pixbuf>) {
    use std::f64::consts::{FRAC_PI_2, PI, TAU};
    let (w, h) = (card.allocated_width() as f64, card.allocated_height() as f64);
    let ctx = card.style_context();
    let r = ctx.style_property_for_state("border-radius", ctx.state()).get::<i32>().unwrap_or(14) as f64;

    let _ = cr.save();
    cr.new_sub_path();
    cr.arc(w - r, r, r, -FRAC_PI_2, 0.0);
    cr.arc(w - r, h - r, r, 0.0, FRAC_PI_2);
    cr.arc(r, h - r, r, FRAC_PI_2, PI);
    cr.arc(r, r, r, PI, PI + FRAC_PI_2);
    cr.close_path();
    cr.clip();

    if let Kind::Color(c) = kind {
        cr.set_source_rgb(c.red(), c.green(), c.blue());
        let _ = cr.paint();
        for (radius, x, y) in [(0.62, 1.05, 0.88), (0.42, 1.05, 1.0)] {
            cr.arc(w * x, h * y, h * radius, 0.0, TAU);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
            let _ = cr.fill_preserve();
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.35);
            cr.set_line_width(1.0);
            let _ = cr.stroke();
        }
    } else if let Some(art) = art {
        cr.set_source_pixbuf(art, (w - art.width() as f64) / 2.0, (h - art.height() as f64) / 2.0);
        let _ = cr.paint();
        // Darkened top and bottom keep the labels readable on any picture
        let shade = gtk::cairo::LinearGradient::new(0.0, 0.0, 0.0, h);
        for (stop, alpha) in [(0.0, 0.70), (0.35, 0.10), (0.65, 0.10), (1.0, 0.75)] {
            shade.add_color_stop_rgba(stop, 0.02, 0.05, 0.08, alpha);
        }
        if cr.set_source(&shade).is_ok() {
            let _ = cr.paint();
        }
    }
    let _ = cr.restore();
}

fn card_label(text: &str, class: &str, chars: i32, lines: i32) -> gtk::Label {
    let label = with_class(gtk::Label::new(Some(text)), class);
    label.set_line_wrap(true);
    label.set_line_wrap_mode(pango::WrapMode::WordChar);
    label.set_max_width_chars(chars);
    label.set_lines(lines);
    label.set_ellipsize(pango::EllipsizeMode::End);
    label.set_xalign(0.0);
    label.set_yalign(0.0);
    label
}

fn build_card(
    entry: &ClipEntry,
    selected: bool,
    state: &Rc<RefCell<AppState>>,
    bar: &Rc<Bar>,
) -> gtk::Widget {
    use gtk::Orientation::{Horizontal, Vertical};

    let kind = entry.kind();
    let (kind_class, kind_icon, kind_name) = kind.look();
    let card = with_class(gtk::Box::new(Vertical, 10), "clipman-card");
    let card_width = bar.layout.get().1;
    card.set_size_request(card_width, CARD_HEIGHT);
    set_class(&card, kind_class, true);
    set_class(&card, "selected", selected);

    // ── Kind, age, delete ──
    let head = gtk::Box::new(Horizontal, 9);
    head.pack_start(&with_class(icon(kind_icon, 19), "clipman-card-icon"), false, false, 0);
    head.pack_start(&with_class(gtk::Label::new(Some(kind_name)), "clipman-card-kind"), false, false, 0);
    let delete_btn = icon_button("close", 12, "clipman-action", "Sil (orta tık)");
    head.pack_end(&with_class(gtk::Label::new(Some(&entry.time_ago())), "clipman-muted"), false, false, 0);
    head.pack_end(&delete_btn, false, false, 0);
    card.pack_start(&head, false, false, 0);

    // ── Content ──
    // An overlay child never asks for room, so long text is clipped instead of
    // stretching the card.
    let slot = gtk::Overlay::new();
    slot.add(&gtk::Box::new(Vertical, 0));
    card.pack_start(&slot, true, true, 0);
    let mut meta = String::new();
    match (&entry.content, kind) {
        (ClipContent::Image { path, width, height }, _) => {
            meta = entry.preview_text();
            let (w, h) = art_size(*width, *height, card_width);
            let art = Pixbuf::from_file_at_scale(path, w, h, false).ok();
            card.connect_draw(move |c, cr| {
                draw_card_art(c, cr, kind, art.as_ref());
                glib::Propagation::Proceed
            });
        }
        (_, Kind::Color(rgba)) => {
            meta = entry.preview_text();
            set_class(&card, if luminance(&rgba) > 0.6 { "ink-dark" } else { "ink-light" }, true);
            card.connect_draw(move |c, cr| {
                draw_card_art(c, cr, kind, None);
                glib::Propagation::Proceed
            });
        }
        (ClipContent::Text(text), Kind::Code(lang)) => {
            meta = lang.to_string();
            let snippet: Vec<String> = text
                .trim_matches('\n')
                .lines()
                .take(6)
                .map(|l| truncate_chars(&l.replace('\t', "  "), (card_width - 30) as usize / 8 - 1))
                .collect();
            let label = with_class(gtk::Label::new(None), "clipman-card-text code");
            label.set_markup(&highlight(&snippet.join("\n"), &bar.config.borrow().theme));
            label.set_xalign(0.0);
            label.set_yalign(0.0);
            slot.add_overlay(&label);
            slot.set_overlay_pass_through(&label, true);
        }
        (ClipContent::Link(url), _) => {
            let (title, host) = link_parts(url);
            let row = gtk::Box::new(Horizontal, 11);
            let initial = host.chars().next().unwrap_or('?').to_uppercase().to_string();
            let badge = with_class(gtk::Label::new(Some(&initial)), "clipman-link-host");
            badge.set_valign(gtk::Align::Center);
            row.pack_start(&badge, false, false, 0);
            let texts = gtk::Box::new(Vertical, 2);
            texts.set_valign(gtk::Align::Center);
            texts.pack_start(&card_label(&title, "clipman-card-text short", 20, 2), false, false, 0);
            texts.pack_start(&card_label(&host, "clipman-muted", 28, 1), false, false, 0);
            row.pack_start(&texts, true, true, 0);
            slot.add_overlay(&row);
            slot.set_overlay_pass_through(&row, true);
        }
        _ => {
            let text = entry.preview_text();
            let short = text.chars().count() <= 48 && text.lines().count() <= 3;
            let label = if short {
                card_label(&text, "clipman-card-text short", 18, 4)
            } else {
                // The line limit counts per paragraph, so cap the paragraphs too
                let text: Vec<&str> = text.lines().take(7).collect();
                card_label(&text.join("\n"), "clipman-card-text", 26, 6)
            };
            slot.add_overlay(&label);
            slot.set_overlay_pass_through(&label, true);
        }
    }

    // ── Foot: details left, actions right ──
    let foot = gtk::Box::new(Horizontal, 4);
    let pin_btn = icon_button("pin", 17, "clipman-action", if entry.pinned { "Sabitlemeyi kaldır" } else { "Sabitle" });
    if entry.pinned {
        set_class(&pin_btn, "pinned", true);
        set_class(&pin_btn, "always", true);
    }
    let copy_btn = icon_button("enter", 15, "clipman-action clipman-copy", "Kopyala");
    if let ClipContent::Link(url) = &entry.content {
        let open_btn = icon_button("open", 17, "clipman-action always", "Tarayıcıda aç");
        let (bar, state, url) = (bar.clone(), state.clone(), url.trim().to_string());
        open_btn.connect_clicked(move |_| {
            if let Err(err) = gtk::gio::AppInfo::launch_default_for_uri(&url, gtk::gio::AppLaunchContext::NONE) {
                eprintln!("clipman: bağlantı açılamadı: {err}");
            }
            hide_bar(&bar, &state);
        });
        foot.pack_end(&open_btn, false, false, 0);
    }
    foot.pack_end(&copy_btn, false, false, 0);
    if meta.is_empty() {
        set_class(&pin_btn, "flush", true);
        foot.pack_start(&pin_btn, false, false, 0);
    } else {
        foot.pack_start(&with_class(gtk::Label::new(Some(&meta)), "clipman-muted clipman-meta"), false, false, 0);
        foot.pack_end(&pin_btn, false, false, 0);
    }
    card.pack_end(&foot, false, false, 0);

    // ── Card surface: hover, click, drag ──
    let root = gtk::EventBox::new();
    root.add(&card);
    root.set_tooltip_text(Some(&entry.preview_text()));
    {
        let card = card.clone();
        root.connect_enter_notify_event(move |_, _| {
            set_class(&card, "hover", true);
            glib::Propagation::Proceed
        });
    }
    {
        let card = card.clone();
        root.connect_leave_notify_event(move |_, ev| {
            // Moving onto one of the card's own buttons is not leaving it
            if ev.detail() != gdk::NotifyType::Inferior {
                set_class(&card, "hover", false);
            }
            glib::Propagation::Proceed
        });
    }
    {
        let (bar, state, entry) = (bar.clone(), state.clone(), entry.clone());
        copy_btn.connect_clicked(move |_| copy_entry(&bar, &state, &entry));
    }
    {
        let (bar, state, id) = (bar.clone(), state.clone(), entry.id);
        pin_btn.connect_clicked(move |_| {
            state.borrow_mut().toggle_pin(id);
            rebuild_cards(&bar, &state);
        });
    }
    {
        let (bar, state, entry) = (bar.clone(), state.clone(), entry.clone());
        delete_btn.connect_clicked(move |_| {
            // Clear the clipboard if it still holds this entry, or the next poll re-adds it
            let is_image = matches!(entry.content, ClipContent::Image { .. });
            let newest = state.borrow().newest().is_some_and(|e| e.id == entry.id);
            if newest || (entry.pinned && is_image) {
                let _ = Command::new("wl-copy").arg("--clear").status();
            }
            state.borrow_mut().remove(entry.id);
            rebuild_cards(&bar, &state);
        });
    }
    {
        let (bar, state, entry) = (bar.clone(), state.clone(), entry.clone());
        root.connect_button_release_event(move |w, ev| {
            let (x, y) = ev.position();
            let inside = x >= 0.0 && y >= 0.0
                && x < w.allocated_width() as f64 && y < w.allocated_height() as f64;
            match ev.button() {
                1 if inside => copy_entry(&bar, &state, &entry),
                2 if inside => delete_btn.clicked(),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
    }

    // ── Drag & Drop ──
    {
        let is_image = matches!(&entry.content, ClipContent::Image { .. });
        let is_file = matches!(&entry.content, ClipContent::File(_));

        if is_image {
            let targets = vec![
                gtk::TargetEntry::new("text/uri-list", gtk::TargetFlags::OTHER_APP, 1),
                gtk::TargetEntry::new("image/png", gtk::TargetFlags::OTHER_APP, 2),
            ];
            root.drag_source_set(gdk::ModifierType::BUTTON1_MASK, &targets, gdk::DragAction::COPY);
        } else if is_file {
            let targets = vec![
                gtk::TargetEntry::new("text/uri-list", gtk::TargetFlags::OTHER_APP, 1),
                gtk::TargetEntry::new("text/plain", gtk::TargetFlags::OTHER_APP, 0),
                gtk::TargetEntry::new("UTF8_STRING", gtk::TargetFlags::OTHER_APP, 0),
                gtk::TargetEntry::new("STRING", gtk::TargetFlags::OTHER_APP, 0),
            ];
            root.drag_source_set(gdk::ModifierType::BUTTON1_MASK, &targets, gdk::DragAction::COPY);
        } else {
            // Use GTK's built-in text target set — handles atom negotiation across X11/Wayland
            root.drag_source_set(gdk::ModifierType::BUTTON1_MASK, &[], gdk::DragAction::COPY);
            root.drag_source_add_text_targets();
        }

        root.drag_source_set_icon_name("edit-paste-symbolic");

        let entry_drag = entry.clone();
        root.connect_drag_data_get(move |_, _, selection_data, info, _| {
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
        root.connect_drag_begin(move |btn, _| {
            if let Some(toplevel) = btn.toplevel() {
                if let Ok(window) = toplevel.downcast::<gtk::Window>() {
                    window.set_opacity(0.0);
                }
            }
        });

        // On drag end: actually hide and reset opacity
        let state_drag = state.clone();
        root.connect_drag_end(move |btn, _| {
            if let Some(toplevel) = btn.toplevel() {
                if let Ok(window) = toplevel.downcast::<gtk::Window>() {
                    window.hide();
                    window.set_opacity(1.0);
                }
            }
            state_drag.borrow_mut().visible = false;
        });
    }

    root.upcast()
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

    fn text_entry(id: u64, text: &str) -> ClipEntry {
        ClipEntry { id, content: ClipContent::Text(text.into()), timestamp: String::new(), pinned: false }
    }

    #[test]
    fn old_config_gets_default_accents() {
        let theme: Theme = serde_json::from_str(r##"{"bar_bg": "#000", "link_color": "#ff0000"}"##).unwrap();
        assert_eq!(theme.accent, "#3beed3");
        assert!(theme.to_css().contains("alpha(#ff0000, 0.20)"));
    }

    #[test]
    fn text_is_sorted_into_kinds() {
        let kind = |t: &str| text_entry(1, t).kind();
        assert!(matches!(kind("#2DD4BF"), Kind::Color(_)));
        assert_eq!(kind("#123"), Kind::Text);
        assert_eq!(kind("fn main() {\n    run();\n}"), Kind::Code("Rust"));
        assert_eq!(kind("{\"a\": 1}"), Kind::Code("JSON"));
        assert_eq!(kind("git push origin main"), Kind::Code("Shell"));
        assert_eq!(kind("git ve ekmek al"), Kind::Text);
        assert_eq!(kind("Yeni sürüm için son kontrolleri tamamla."), Kind::Text);
    }

    #[test]
    fn filter_and_search() {
        let e = text_entry(1, "ISPARTA siparişi");
        assert!(e.matches(Filter::Text, "ısparta"));
        assert!(!e.matches(Filter::Code, ""));
        assert!(!e.matches(Filter::Pinned, ""));
        assert!(!e.matches(Filter::All, "ankara"));
    }

    #[test]
    fn link_is_split_into_title_and_host() {
        assert_eq!(
            link_parts("https://github.com/hyprwm/Hyprland/?tab=readme"),
            ("Hyprland".into(), "github.com/hyprwm".into())
        );
        assert_eq!(link_parts("https://www.th.com.tr"), ("th.com.tr".into(), "th.com.tr".into()));
    }

    #[test]
    fn elongated_images_do_not_blow_up() {
        assert_eq!(art_size(1920, 1080, 320), (427, 240));
        for (w, h) in [(20000, 1), (1, 20000), (u32::MAX, 1), (0, 0)] {
            let (aw, ah) = art_size(w, h, 320);
            assert!((1..=320 * 8).contains(&aw) && (1..=CARD_HEIGHT * 8).contains(&ah), "{w}x{h}: {aw}x{ah}");
        }
    }

    #[test]
    fn every_embedded_size_converts() {
        assert_eq!(tray_icons().len(), TRAY_ICON_PNGS.len());
        assert!(decode_png(APP_ICON_PNG).is_some());
    }
}
