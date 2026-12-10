//! App preferences, in `$XDG_CONFIG_HOME/elcat-studio/app.json`.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    /// Where recordings go; `None` means the default (see [`Config::recordings_dir`]).
    pub recordings_dir: Option<PathBuf>,
    /// The user's copy of `Elgato Studio.app`, for the Prompter's web apps.
    pub elgato_app: Option<PathBuf>,
    pub prompter: PrompterPrefs,
}

/// Teleprompter presentation settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrompterPrefs {
    /// Auto-scroll speed, 10-480.
    pub speed: i64,
    /// Font size in points, 12-144.
    pub font_size: i64,
    /// Mirror the text, for a beam-splitter teleprompter.
    pub mirrored: bool,
}

impl Default for PrompterPrefs {
    fn default() -> PrompterPrefs {
        PrompterPrefs { speed: 120, font_size: 48, mirrored: false }
    }
}

impl Config {
    pub fn path() -> Option<PathBuf> {
        Some(elgato_devices::settings::config_dir()?.join("app.json"))
    }

    pub fn load() -> Config {
        Config::path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| Config::from_json(&t)).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Config::path().ok_or("no configuration directory ($HOME is not set)")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        std::fs::write(&path, self.to_json()).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn from_json(text: &str) -> Config {
        let doc: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        let path = |key| doc.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(PathBuf::from);
        let p = doc.get("prompter");
        let int = |key, default| p.and_then(|p| p.get(key)).and_then(Value::as_i64).unwrap_or(default);
        let defaults = PrompterPrefs::default();
        Config {
            recordings_dir: path("recordings_dir"),
            elgato_app: path("elgato_app"),
            prompter: PrompterPrefs {
                speed: int("speed", defaults.speed),
                font_size: int("font_size", defaults.font_size),
                mirrored: p.and_then(|p| p.get("mirrored")).and_then(Value::as_bool).unwrap_or(defaults.mirrored),
            },
        }
    }

    pub fn to_json(&self) -> String {
        let text = |p: &Option<PathBuf>| p.as_deref().map(Path::display).map(|d| d.to_string());
        let doc = json!({
            "recordings_dir": text(&self.recordings_dir),
            "elgato_app": text(&self.elgato_app),
            "prompter": {
                "speed": self.prompter.speed,
                "font_size": self.prompter.font_size,
                "mirrored": self.prompter.mirrored,
            },
        });
        serde_json::to_string_pretty(&doc).expect("config serialises")
    }

    /// The chosen folder, or `<Videos>/Elcat Studio`.
    pub fn recordings_dir(&self) -> PathBuf {
        self.recordings_dir.clone().unwrap_or_else(|| {
            let videos = gtk4::glib::user_special_dir(gtk4::glib::UserDirectory::Videos)
                .unwrap_or_else(|| gtk4::glib::home_dir().join("Videos"));
            videos.join("Elcat Studio")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_tolerates_bad_files() {
        let config = Config {
            recordings_dir: Some("/v/rec".into()),
            elgato_app: None,
            prompter: PrompterPrefs { speed: 200, font_size: 60, mirrored: true },
        };
        assert_eq!(Config::from_json(&config.to_json()), config);
        assert_eq!(Config::from_json("not json"), Config::default());
        assert_eq!(Config::from_json(r#"{"recordings_dir": "/r"}"#).prompter, PrompterPrefs::default());
        assert!(Config::default().recordings_dir().ends_with("Elcat Studio"));
    }
}
