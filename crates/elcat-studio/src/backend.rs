//! Sources of controls and video: a real camera, or a demo for development.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use elgato_devices::controls::{self as model, Camera, Control, ControlKey, Display, Group, Kind};
use elgato_devices::uvc::{ctrl, ControlInfo, MenuItem};

/// Where the preview comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VideoSource {
    Device(PathBuf),
    TestPattern,
}

pub trait Backend {
    fn title(&self) -> String;
    fn video(&self) -> Option<VideoSource>;
    /// All controls with current values (re-read after every change, since
    /// one control can enable or disable others).
    fn controls(&self) -> Result<Vec<Control>, String>;
    fn set(&self, key: &ControlKey, value: i64) -> Result<(), String>;
    /// Short facts for the page header, such as "Facecam 4K · FW 2.26.0".
    fn kicker(&self) -> String;
    /// The device's name, for the sidebar.
    fn name(&self) -> String;
    /// Identifies the device for saved settings (the demo camera has one too,
    /// so the feature can be tried without hardware); `None` keeps nothing.
    fn settings_id(&self) -> Option<String>;
}

/// A connected Elgato camera.
pub struct CameraBackend(pub Camera);

impl CameraBackend {
    pub fn discover() -> Result<Vec<CameraBackend>, String> {
        Ok(Camera::discover()?.into_iter().map(CameraBackend).collect())
    }
}

impl Backend for CameraBackend {
    fn kicker(&self) -> String {
        match self.0.firmware_version() {
            Some((major, minor, build)) => {
                format!("{} · FW {major}.{minor}.{build}", self.0.name())
            }
            None => self.0.name().to_string(),
        }
    }

    fn name(&self) -> String {
        self.0.name().to_string()
    }

    fn title(&self) -> String {
        format!("{} ({})", self.0.name(), self.0.node.display())
    }

    fn video(&self) -> Option<VideoSource> {
        Some(VideoSource::Device(self.0.node.clone()))
    }

    fn controls(&self) -> Result<Vec<Control>, String> {
        self.0.controls()
    }

    fn set(&self, key: &ControlKey, value: i64) -> Result<(), String> {
        self.0.set(key, value)
    }

    fn settings_id(&self) -> Option<String> {
        Some(self.0.settings_id())
    }
}

/// In-memory controls shaped like a Facecam 4K's, and a test pattern, to
/// work on the interface without a camera.
pub struct DemoBackend {
    controls: RefCell<Vec<Control>>,
}

impl DemoBackend {
    pub fn new() -> DemoBackend {
        let int = |id, label: &str, min, max, step, def| ControlInfo {
            id,
            name: label.into(),
            kind: ctrl::TYPE_INTEGER,
            minimum: min,
            maximum: max,
            step,
            default_value: def,
            flags: 0,
        };
        let infos = vec![
            int(0x0098_0900, "Brightness", -9, 9, 1, 2),
            int(0x0098_0901, "Contrast", 0, 200, 1, 110),
            int(0x0098_0902, "Saturation", 0, 200, 1, 140),
            ControlInfo { kind: ctrl::TYPE_BOOLEAN, ..int(0x0098_090c, "White Balance, Automatic", 0, 1, 1, 1) },
            int(0x0098_0913, "Gain", 0, 160, 1, 0),
            ControlInfo { kind: ctrl::TYPE_MENU, ..int(0x0098_0918, "Power Line Frequency", 0, 2, 1, 2) },
            ControlInfo {
                flags: ctrl::FLAG_INACTIVE,
                ..int(0x0098_091a, "White Balance Temperature", 2400, 10000, 100, 4500)
            },
            int(0x0098_091b, "Sharpness", 0, 200, 1, 100),
            ControlInfo { kind: ctrl::TYPE_BOOLEAN, ..int(0x0098_091c, "Backlight Compensation", 0, 1, 1, 0) },
            ControlInfo { kind: ctrl::TYPE_MENU, ..int(0x009a_0901, "Auto Exposure", 0, 3, 1, 3) },
            ControlInfo { flags: ctrl::FLAG_INACTIVE, ..int(0x009a_0902, "Exposure Time, Absolute", 1, 1000, 1, 156) },
            int(0x009a_0908, "Pan, Absolute", -5_184_000, 5_184_000, 3600, 0),
            int(0x009a_0909, "Tilt, Absolute", -2_916_000, 2_916_000, 3600, 0),
            int(0x009a_090d, "Zoom, Absolute", 100, 400, 1, 100),
        ];
        let menu = |info: &ControlInfo| {
            let labels: &[&str] = match info.id {
                0x0098_0918 => &["Disabled", "50 Hz", "60 Hz"],
                _ => &["Auto Mode", "Manual Mode", "Shutter Priority Mode", "Aperture Priority Mode"],
            };
            labels.iter().enumerate().map(|(i, l)| MenuItem { index: i as u32, label: (*l).into() }).collect()
        };
        let mut controls = model::standard_controls(&infos, menu, |_| None);
        // UVC cameras offer only Manual and Aperture Priority.
        if let Some(Control { kind: Kind::Menu(items), .. }) =
            controls.iter_mut().find(|c| c.key == ControlKey::V4l2(0x009a_0901))
        {
            items.retain(|i| i.index == 1 || i.index == 3);
        }
        let vendor = |selector, unit, label: &str, max, def| Control {
            key: ControlKey::Vendor { unit, selector, len: 1 },
            group: Group::Elgato,
            label: label.into(),
            kind: Kind::Integer { min: 0, max, step: 1 },
            default: def,
            value: def,
            inactive: false,
            display: Display::Plain,
        };
        controls.push(vendor(3, 7, "Noise reduction (2D)", 100, 0));
        controls.push(vendor(20, 7, "Noise reduction (3D)", 100, 50));
        controls.push(vendor(2, 6, "Exposure metering", 2, 0));
        controls.extend(model::led_controls(7, elgato_devices::webcam::LedMode::WhileStreaming, 100));
        DemoBackend { controls: RefCell::new(controls) }
    }
}

impl Backend for DemoBackend {
    fn title(&self) -> String {
        "Demo camera (no device)".into()
    }

    fn kicker(&self) -> String {
        "Demo camera · no device".into()
    }

    fn name(&self) -> String {
        "Demo camera".into()
    }

    fn settings_id(&self) -> Option<String> {
        Some("demo".into())
    }

    fn video(&self) -> Option<VideoSource> {
        Some(VideoSource::TestPattern)
    }

    fn controls(&self) -> Result<Vec<Control>, String> {
        Ok(self.controls.borrow().clone())
    }

    fn set(&self, key: &ControlKey, value: i64) -> Result<(), String> {
        let mut controls = self.controls.borrow_mut();
        let control = controls.iter_mut().find(|c| &c.key == key).ok_or("unknown control")?;
        control.value = value;
        // Mirror the camera: manual exposure enables the exposure time, and
        // automatic white balance disables the temperature.
        let values: HashMap<_, _> = controls.iter().map(|c| (c.key.clone(), c.value)).collect();
        for c in controls.iter_mut() {
            match c.key {
                ControlKey::V4l2(0x009a_0902) => c.inactive = values[&ControlKey::V4l2(0x009a_0901)] != 1,
                ControlKey::V4l2(0x0098_091a) => c.inactive = values[&ControlKey::V4l2(0x0098_090c)] != 0,
                ControlKey::Led { xu2, field: model::LedField::Brightness } => {
                    c.inactive = values[&ControlKey::Led { xu2, field: model::LedField::Mode }] == 0;
                }
                _ => {}
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_mirrors_dependent_controls() {
        let demo = DemoBackend::new();
        let inactive = |id| demo.controls().unwrap().iter().find(|c| c.key == ControlKey::V4l2(id)).unwrap().inactive;
        assert!(inactive(0x009a_0902));
        demo.set(&ControlKey::V4l2(0x009a_0901), 1).unwrap();
        assert!(!inactive(0x009a_0902));
        assert_eq!(demo.controls().unwrap().iter().filter(|c| c.group == Group::Elgato).count(), 5);
    }
}
