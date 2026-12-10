//! Saving a camera's control values and applying them again.
//!
//! UVC cameras forget their settings when unplugged and Linux does not keep
//! them, so they are stored per camera (USB IDs and serial number) in
//! `$XDG_CONFIG_HOME/elcat-studio/cameras/<id>.json`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::controls::{Control, ControlKey, Kind};

const FORMAT_VERSION: u64 = 1;

/// Saved values, keyed by [`key_id`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    /// Product name, for people reading the file.
    pub product: String,
    pub values: BTreeMap<String, i64>,
}

/// Stable text form of a control key: `v4l2:0x00980900` or `xu:7:3`
/// (unit 7, selector 3).
pub fn key_id(key: &ControlKey) -> String {
    match key {
        ControlKey::V4l2(id) => format!("v4l2:{id:#010x}"),
        ControlKey::Vendor { unit, selector, .. } => format!("xu:{unit}:{selector}"),
        ControlKey::Led { field: crate::controls::LedField::Mode, .. } => "led:mode".into(),
        ControlKey::Led { field: crate::controls::LedField::Brightness, .. } => "led:brightness".into(),
    }
}

impl Settings {
    /// The current values of `controls`.
    pub fn capture(product: &str, controls: &[Control]) -> Settings {
        Settings {
            product: product.to_string(),
            values: controls.iter().map(|c| (key_id(&c.key), c.value)).collect(),
        }
    }

    pub fn to_json(&self) -> String {
        let doc = json!({ "version": FORMAT_VERSION, "product": self.product, "values": self.values });
        serde_json::to_string_pretty(&doc).expect("settings serialise")
    }

    pub fn from_json(text: &str) -> Result<Settings, String> {
        let doc: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        match doc.get("version").and_then(Value::as_u64) {
            Some(FORMAT_VERSION) => {}
            other => return Err(format!("unsupported settings version {other:?}")),
        }
        let values = doc
            .get("values")
            .and_then(Value::as_object)
            .ok_or("no \"values\" object")?
            .iter()
            .filter_map(|(k, v)| Some((k.clone(), v.as_i64()?)))
            .collect();
        let product = doc.get("product").and_then(Value::as_str).unwrap_or_default().to_string();
        Ok(Settings { product, values })
    }
}

/// `$XDG_CONFIG_HOME/elcat-studio`, or `~/.config/elcat-studio`.
pub fn config_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join("elcat-studio"))
}

/// Where the settings of the camera with `id` (see `Camera::settings_id`) live.
pub fn settings_path(id: &str) -> Option<PathBuf> {
    Some(config_dir()?.join("cameras").join(format!("{id}.json")))
}

/// Reads settings; `Ok(None)` when none were saved yet.
pub fn load(path: &Path) -> Result<Option<Settings>, String> {
    match fs::read_to_string(path) {
        Ok(text) => Settings::from_json(&text).map(Some).map_err(|e| format!("{}: {e}", path.display())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!("{}: {err}", path.display())),
    }
}

/// Writes settings atomically (a temporary file renamed over the old one).
pub fn save(path: &Path, settings: &Settings) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, settings.to_json()).map_err(|e| format!("{}: {e}", temp.display()))?;
    fs::rename(&temp, path).map_err(|e| format!("{}: {e}", path.display()))
}

/// What applying settings did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub applied: usize,
    pub unchanged: usize,
    /// Labels of controls left alone: inactive (an automatic mode is on) or
    /// with a saved value the camera no longer accepts.
    pub skipped: Vec<String>,
    /// Labels and errors of writes the camera refused.
    pub failed: Vec<(String, String)>,
}

impl Report {
    pub fn summary(&self) -> String {
        let mut text = format!("{} setting(s) restored", self.applied);
        if !self.skipped.is_empty() {
            text += &format!(", {} skipped", self.skipped.len());
        }
        if !self.failed.is_empty() {
            let names: Vec<&str> = self.failed.iter().map(|(n, _)| n.as_str()).collect();
            text += &format!(", failed: {}", names.join(", "));
        }
        text
    }
}

/// Applies `settings`: modes (menus and switches) first, then numeric values,
/// re-reading the controls in between because modes enable or disable
/// others (manual exposure enables the exposure time).
pub fn apply(
    settings: &Settings,
    read: impl Fn() -> Result<Vec<Control>, String>,
    set: impl Fn(&ControlKey, i64) -> Result<(), String>,
) -> Result<Report, String> {
    let mut report = Report::default();
    for modes in [true, false] {
        for control in read()? {
            if matches!(control.kind, Kind::Integer { .. }) == modes {
                continue;
            }
            let Some(&saved) = settings.values.get(&key_id(&control.key)) else { continue };
            if saved == control.value {
                report.unchanged += 1;
            } else if control.inactive || !accepts(&control, saved) {
                report.skipped.push(control.label.clone());
            } else {
                match set(&control.key, saved) {
                    Ok(()) => report.applied += 1,
                    Err(err) => report.failed.push((control.label.clone(), err)),
                }
            }
        }
    }
    Ok(report)
}

fn accepts(control: &Control, value: i64) -> bool {
    match &control.kind {
        Kind::Integer { min, max, .. } => (*min..=*max).contains(&value),
        Kind::Boolean => value == 0 || value == 1,
        Kind::Menu(items) => items.iter().any(|i| i64::from(i.index) == value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls::{Display, Group};
    use crate::uvc::MenuItem;
    use std::cell::RefCell;

    const AUTO_EXPOSURE: u32 = 0x009a_0901;
    const EXPOSURE_TIME: u32 = 0x009a_0902;
    const BRIGHTNESS: u32 = 0x0098_0900;

    fn control(id: u32, label: &str, kind: Kind, value: i64) -> Control {
        Control {
            key: ControlKey::V4l2(id),
            group: Group::Camera,
            label: label.into(),
            kind,
            default: value,
            value,
            inactive: false,
            display: Display::Plain,
        }
    }

    /// A fake camera on which the exposure time only takes writes in manual
    /// mode (auto exposure = 1), like a real UVC camera.
    struct FakeCamera {
        values: RefCell<BTreeMap<u32, i64>>,
        writes: RefCell<Vec<u32>>,
    }

    impl FakeCamera {
        fn new() -> FakeCamera {
            let values = [(AUTO_EXPOSURE, 3), (EXPOSURE_TIME, 156), (BRIGHTNESS, 2)].into_iter().collect();
            FakeCamera { values: RefCell::new(values), writes: RefCell::default() }
        }

        fn read(&self) -> Result<Vec<Control>, String> {
            let v = self.values.borrow();
            let menu = Kind::Menu(vec![
                MenuItem { index: 1, label: "Manual Mode".into() },
                MenuItem { index: 3, label: "Aperture Priority Mode".into() },
            ]);
            // Listed in the driver's order: the exposure time comes after
            // brightness but depends on the mode.
            Ok(vec![
                control(BRIGHTNESS, "Brightness", Kind::Integer { min: -9, max: 9, step: 1 }, v[&BRIGHTNESS]),
                Control {
                    inactive: v[&AUTO_EXPOSURE] != 1,
                    ..control(EXPOSURE_TIME, "Exposure Time, Absolute", Kind::Integer { min: 1, max: 1000, step: 1 }, v[&EXPOSURE_TIME])
                },
                control(AUTO_EXPOSURE, "Auto Exposure", menu, v[&AUTO_EXPOSURE]),
            ])
        }

        fn set(&self, key: &ControlKey, value: i64) -> Result<(), String> {
            let ControlKey::V4l2(id) = *key else { return Err("vendor".into()) };
            if id == EXPOSURE_TIME && self.values.borrow()[&AUTO_EXPOSURE] != 1 {
                return Err("permission denied".into());
            }
            self.values.borrow_mut().insert(id, value);
            self.writes.borrow_mut().push(id);
            Ok(())
        }
    }

    #[test]
    fn applies_modes_before_the_values_they_enable() {
        let camera = FakeCamera::new();
        let saved = Settings {
            product: "Facecam 4K".into(),
            values: [(AUTO_EXPOSURE, 1), (EXPOSURE_TIME, 400), (BRIGHTNESS, 2)]
                .into_iter()
                .map(|(id, v)| (key_id(&ControlKey::V4l2(id)), v))
                .collect(),
        };
        let report = apply(&saved, || camera.read(), |k, v| camera.set(k, v)).unwrap();
        assert_eq!(report, Report { applied: 2, unchanged: 1, skipped: vec![], failed: vec![] });
        assert_eq!(*camera.writes.borrow(), vec![AUTO_EXPOSURE, EXPOSURE_TIME]);
        assert_eq!(camera.values.borrow()[&EXPOSURE_TIME], 400);
    }

    #[test]
    fn skips_inactive_controls_and_values_out_of_range() {
        let camera = FakeCamera::new();
        let saved = Settings {
            product: String::new(),
            values: [(EXPOSURE_TIME, 400), (BRIGHTNESS, 50)]
                .into_iter()
                .map(|(id, v)| (key_id(&ControlKey::V4l2(id)), v))
                .collect(),
        };
        let report = apply(&saved, || camera.read(), |k, v| camera.set(k, v)).unwrap();
        assert_eq!(report.applied, 0);
        assert_eq!(report.skipped, vec!["Brightness".to_string(), "Exposure Time, Absolute".to_string()]);
        assert!(camera.writes.borrow().is_empty());
        assert_eq!(report.summary(), "0 setting(s) restored, 2 skipped");
    }

    #[test]
    fn round_trips_through_json_and_disk() {
        let camera = FakeCamera::new();
        let mut settings = Settings::capture("Facecam 4K", &camera.read().unwrap());
        settings.values.insert(key_id(&ControlKey::Vendor { unit: 7, selector: 3, len: 1 }), 60);
        assert_eq!(settings.values["xu:7:3"], 60);
        assert_eq!(settings.values["v4l2:0x00980900"], 2);

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cameras/0fd9-0092-TEST.json");
        assert_eq!(load(&path).unwrap(), None);
        save(&path, &settings).unwrap();
        assert_eq!(load(&path).unwrap(), Some(settings));
        assert!(Settings::from_json(r#"{"version": 9, "values": {}}"#).is_err());
    }
}
