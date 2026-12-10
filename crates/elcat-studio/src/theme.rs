//! Colours and stylesheet, following Mixtap3's active colour scheme.
//!
//! Mixtap3 writes its scheme (generated from the wallpaper, or a static
//! theme) to `~/.cache/quickshell/colorscheme.json`. When that file exists
//! the app takes its background, text, accent and complementary colours, and
//! reloads them whenever the file changes; otherwise it uses Mixtap3's
//! default dark scheme.

use std::cell::RefCell;
use std::path::PathBuf;

use gtk4 as gtk;
use gtk4::prelude::*;
use gtk4::{gdk, gio, glib};
use serde_json::Value;

const STYLE: &str = include_str!("style.css");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Palette {
    pub bg: String,
    pub fg: String,
    pub accent: String,
    pub complementary: String,
}

impl Default for Palette {
    /// Used when no scheme is saved: Mixtap3's dark background and text with
    /// the logo's mandarin (#FF7A1A) as accent, and a rose red for recording.
    fn default() -> Palette {
        Palette { accent: "#ff7a1a".into(), complementary: "#ff5470".into(), ..Palette::mixtap3() }
    }
}

impl Palette {
    /// Mixtap3's "Default" dark scheme (Theme.qml).
    pub fn mixtap3() -> Palette {
        Palette {
            bg: "#030107".into(),
            fg: "#d1d1d1".into(),
            accent: "#a77ef5".into(),
            complementary: "#f57eb6".into(),
        }
    }

    /// Reads Mixtap3's `colorscheme.json`; missing or bad colours are taken
    /// from Mixtap3's default scheme.
    pub fn from_json(text: &str) -> Palette {
        let doc: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        let defaults = Palette::mixtap3();
        let color =
            |key: &str, fallback: String| doc.get(key).and_then(Value::as_str).and_then(normalize).unwrap_or(fallback);
        Palette {
            // `opaqueBg` ignores the bar's transparency setting.
            bg: color("opaqueBg", color("bg", defaults.bg)),
            fg: color("fg", defaults.fg),
            accent: color("accent", defaults.accent),
            complementary: color("accentComplementary", defaults.complementary),
        }
    }

    /// Whether the background is dark (so dark variants of GTK widgets fit).
    pub fn is_dark(&self) -> bool {
        let channel = |i: usize| u8::from_str_radix(&self.bg[i..i + 2], 16).unwrap_or(0) as f64;
        0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5) < 128.0
    }

    pub fn css(&self) -> String {
        format!(
            "@define-color bg {};\n@define-color fg {};\n@define-color accent {};\n@define-color complementary {};\n{STYLE}",
            self.bg, self.fg, self.accent, self.complementary
        )
    }
}

/// `#rrggbb`, or Qt's `#aarrggbb` (alpha dropped), as `#rrggbb`.
fn normalize(text: &str) -> Option<String> {
    let hex = text.strip_prefix('#')?;
    let rgb = match hex.len() {
        6 => hex,
        8 => &hex[2..],
        _ => return None,
    };
    rgb.chars().all(|c| c.is_ascii_hexdigit()).then(|| format!("#{}", rgb.to_ascii_lowercase()))
}

/// Whether the active scheme is dark.
pub fn is_dark() -> bool {
    load_palette().is_dark()
}

/// Mixtap3's scheme file.
pub fn scheme_path() -> PathBuf {
    glib::user_cache_dir().join("quickshell").join("colorscheme.json")
}

fn load_palette() -> Palette {
    std::fs::read_to_string(scheme_path()).map(|t| Palette::from_json(&t)).unwrap_or_default()
}

thread_local! {
    static MONITOR: RefCell<Option<gio::FileMonitor>> = const { RefCell::new(None) };
}

/// Installs the stylesheet on the default display and keeps it in step
/// with Mixtap3's scheme.
pub fn install() {
    let Some(display) = gdk::Display::default() else {
        return;
    };
    let provider = gtk::CssProvider::new();
    let apply = {
        let provider = provider.clone();
        move || {
            let palette = load_palette();
            provider.load_from_string(&palette.css());
            if let Some(settings) = gtk::Settings::default() {
                settings.set_gtk_application_prefer_dark_theme(palette.is_dark());
            }
        }
    };
    apply();
    gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);

    let file = gio::File::for_path(scheme_path());
    if let Ok(monitor) = file.monitor_file(gio::FileMonitorFlags::WATCH_MOVES, None::<&gio::Cancellable>) {
        monitor.connect_changed(move |_, _, _, event| {
            if matches!(
                event,
                gio::FileMonitorEvent::ChangesDoneHint
                    | gio::FileMonitorEvent::Created
                    | gio::FileMonitorEvent::MovedIn
                    | gio::FileMonitorEvent::Renamed
            ) {
                apply();
            }
        });
        MONITOR.with(|m| *m.borrow_mut() = Some(monitor));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_mixtap3_schemes() {
        let json = r##"{"bg": "#ff120a1e", "opaqueBg": "#120a1e", "fg": "#E0E0E0", "accent": "#7aa2f7", "accentComplementary": "bad"}"##;
        let palette = Palette::from_json(json);
        assert_eq!(palette.bg, "#120a1e");
        assert_eq!(palette.fg, "#e0e0e0");
        assert_eq!(palette.accent, "#7aa2f7");
        assert_eq!(palette.complementary, Palette::mixtap3().complementary);
        assert!(palette.is_dark());
        assert_eq!(Palette::from_json("nope"), Palette::mixtap3());
        // With no scheme saved: the logo's mandarin.
        assert_eq!(Palette::default().accent, "#ff7a1a");
        assert!(Palette::default().is_dark());
        let light = Palette { bg: "#e8dbff".into(), ..Palette::default() };
        assert!(!light.is_dark());
        assert!(palette.css().starts_with("@define-color bg #120a1e;"));
    }
}
