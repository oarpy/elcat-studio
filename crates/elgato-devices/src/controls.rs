//! A camera's adjustable controls as one list, for user interfaces and for
//! saving settings.
//!
//! Standard V4L2 controls and the Elgato vendor controls whose meaning is
//! known are turned into [`Control`]s, each with a kind, a range and a value.

use std::path::PathBuf;

use crate::camera::{self, ControlDef, Format, UnitLayout};
use crate::descriptors::ExtensionUnit;
use crate::discovery::{elgato_devices, UsbDevice};
use crate::products::Family;
use crate::uvc::{ctrl, ControlInfo, MenuItem, Request, UvcDevice, XuRange};
use crate::webcam::{self, LedMode, LedSlot};

/// Where a control is read and written.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ControlKey {
    /// A standard V4L2 control ID.
    V4l2(u32),
    /// An extension-unit control with a 1, 2 or 4-byte integer payload.
    Vendor { unit: u8, selector: u8, len: usize },
    /// The camera LED, driven through XU2 (see [`crate::webcam`]).
    Led { xu2: u8, field: LedField },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LedField {
    /// A [`LedMode`] index.
    Mode,
    /// Brightness in percent.
    Brightness,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Integer { min: i64, max: i64, step: i64 },
    Boolean,
    Menu(Vec<MenuItem>),
}

/// Panel section a control belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Image,
    Camera,
    Elgato,
}

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Group::Image => "Image",
            Group::Camera => "Exposure and framing",
            Group::Elgato => "Elgato",
        }
    }
}

/// How a value is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Display {
    Plain,
    /// As a percentage of the given maximum. Used for pan and tilt: V4L2
    /// defines them in arc seconds, but the Facecam 4K's ±5184000 would be
    /// ±1440°, so the unit does not hold for its digital pan.
    PercentOf(i64),
}

impl Display {
    pub fn format(self, value: i64) -> String {
        match self {
            Display::Plain => value.to_string(),
            Display::PercentOf(max) if max > 0 => {
                format!("{:.0}%", value as f64 * 100.0 / max as f64)
            }
            Display::PercentOf(_) => value.to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Control {
    pub key: ControlKey,
    pub group: Group,
    pub label: String,
    pub kind: Kind,
    pub default: i64,
    pub value: i64,
    /// Shown but not editable (read-only, or disabled by an automatic mode).
    pub inactive: bool,
    pub display: Display,
}

/// V4L2 control class of an ID (`V4L2_CTRL_ID2CLASS`).
fn class(id: u32) -> u32 {
    id & 0x0fff_0000
}
const CLASS_USER: u32 = 0x0098_0000;
const CID_PAN_ABSOLUTE: u32 = 0x009a_0908;
const CID_TILT_ABSOLUTE: u32 = 0x009a_0909;

/// Builds the standard controls. `menus` gives the entries of menu controls;
/// `value` reads a control's current value.
pub fn standard_controls(
    infos: &[ControlInfo],
    menus: impl Fn(&ControlInfo) -> Vec<MenuItem>,
    value: impl Fn(u32) -> Option<i64>,
) -> Vec<Control> {
    infos
        .iter()
        .filter_map(|info| {
            let kind = match info.kind {
                ctrl::TYPE_INTEGER => Kind::Integer {
                    min: info.minimum.into(),
                    max: info.maximum.into(),
                    step: i64::from(info.step).max(1),
                },
                ctrl::TYPE_BOOLEAN => Kind::Boolean,
                ctrl::TYPE_MENU | ctrl::TYPE_INTEGER_MENU => Kind::Menu(menus(info)),
                _ => return None, // classes, buttons, strings and compound types
            };
            if info.flags & ctrl::FLAG_WRITE_ONLY != 0 {
                return None;
            }
            Some(Control {
                key: ControlKey::V4l2(info.id),
                group: if class(info.id) == CLASS_USER { Group::Image } else { Group::Camera },
                label: info.name.clone(),
                kind,
                default: info.default_value.into(),
                value: value(info.id).unwrap_or(info.default_value.into()),
                inactive: info.flags & (ctrl::FLAG_READ_ONLY | ctrl::FLAG_INACTIVE | ctrl::FLAG_GRABBED) != 0,
                display: if matches!(info.id, CID_PAN_ABSOLUTE | CID_TILT_ABSOLUTE) {
                    Display::PercentOf(i64::from(info.maximum.max(info.minimum.saturating_abs())))
                } else {
                    Display::Plain
                },
            })
        })
        .collect()
}

/// Vendor controls the panel offers, with a user-facing label. Others stay
/// available in `elgatoctl` until their meaning is known.
const VENDOR_UI: &[(&str, &str)] = &[
    ("noise-reduction-2d", "Noise reduction (2D)"),
    ("noise-reduction-3d", "Noise reduction (3D)"),
    ("noise-reduction", "Noise reduction"),
    ("ae-metering", "Exposure metering"),
    ("exposure-metering", "Exposure metering"),
    ("focus-metering", "Focus metering"),
    ("exposure-compensation", "Exposure compensation"),
    ("led-brightness", "LED brightness"),
];

/// Builds the vendor controls the device advertises, can read and write, and
/// reports a real range for. `range` and `value` query the device.
pub fn vendor_controls(
    family: Family,
    layout: &UnitLayout,
    units: &[ExtensionUnit],
    range: impl Fn(u8, u8) -> Option<XuRange>,
    value: impl Fn(u8, u8, usize) -> Option<i64>,
) -> Vec<Control> {
    VENDOR_UI
        .iter()
        .filter_map(|(name, label)| {
            let def: &ControlDef = camera::find_control(family, name)?;
            if !def.access.readable() || !def.access.writable() || def.format != Format::Auto {
                return None;
            }
            if camera::advertised(def, layout, units) == Some(false) {
                return None;
            }
            let unit = layout.unit_id(def.unit)?;
            let r = range(unit, def.selector)?;
            if !matches!(r.len, 1 | 2 | 4) || r.info & 0x03 != 0x03 {
                return None;
            }
            let (min, max) = (int(r.min.as_deref()?), int(r.max.as_deref()?));
            if min >= max {
                return None; // fixed on this model
            }
            let default = r.def.as_deref().map(int).unwrap_or(min);
            Some(Control {
                key: ControlKey::Vendor { unit, selector: def.selector, len: r.len },
                group: Group::Elgato,
                label: (*label).to_string(),
                kind: Kind::Integer { min, max, step: r.res.as_deref().map(int).unwrap_or(1).max(1) },
                default,
                value: value(unit, def.selector, r.len).unwrap_or(default),
                inactive: r.info & 0x04 != 0,
                display: Display::Plain,
            })
        })
        .collect()
}

/// A connected Elgato camera: its USB device and V4L2 node.
pub struct Camera {
    pub device: UsbDevice,
    pub node: PathBuf,
}

impl Camera {
    /// Connected Elgato devices that have a video node.
    pub fn discover() -> Result<Vec<Camera>, String> {
        let devices = elgato_devices().map_err(|e| format!("cannot list USB devices: {e}"))?;
        Ok(devices
            .into_iter()
            .filter_map(|device| {
                let node = device.video_nodes.first()?.clone();
                Some(Camera { device, node })
            })
            .collect())
    }

    /// The camera behind a `/dev/videoN` node.
    pub fn for_node(node: &std::path::Path) -> Result<Camera, String> {
        Camera::discover()?
            .into_iter()
            .find(|c| c.node == node)
            .ok_or_else(|| format!("{} is not the video node of a connected Elgato camera", node.display()))
    }

    pub fn name(&self) -> &str {
        self.device.product().map(|p| p.name).or(self.device.product.as_deref()).unwrap_or("Elgato device")
    }

    /// Identifies this camera across reconnections: USB IDs and serial.
    pub fn settings_id(&self) -> String {
        let serial: String = self
            .device
            .serial
            .as_deref()
            .unwrap_or("no-serial")
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
            .collect();
        format!("{:04x}-{:04x}-{serial}", self.device.vendor_id, self.device.product_id)
    }

    fn open(&self) -> Result<UvcDevice, String> {
        UvcDevice::open(&self.node).map_err(|e| e.to_string())
    }

    /// All controls with their current values.
    pub fn controls(&self) -> Result<Vec<Control>, String> {
        let uvc = self.open()?;
        let infos = uvc.controls().map_err(|e| e.to_string())?;
        let mut controls =
            standard_controls(&infos, |info| uvc.menu(info), |id| uvc.get_control(id).ok().map(i64::from));
        if let Some(product) = self.device.product() {
            let units = &self.device.extension_units;
            if let Some(layout) = camera::resolve_layout(product.family, product.code_name, units) {
                controls.extend(vendor_controls(
                    product.family,
                    &layout,
                    units,
                    |unit, selector| uvc.xu_range(unit, selector).ok(),
                    |unit, selector, len| {
                        let mut data = vec![0u8; len];
                        uvc.xu_query(unit, selector, Request::GetCur, &mut data).ok()?;
                        Some(int(&data))
                    },
                ));
                if let Some(xu2) = self.led_unit(&layout) {
                    if let Ok((mode, brightness)) = read_led(&uvc, xu2) {
                        controls.extend(led_controls(xu2, mode, brightness));
                    }
                }
            }
        }
        Ok(controls)
    }

    /// Firmware version, for the cameras whose XU2 features block has one.
    pub fn firmware_version(&self) -> Option<(u8, u8, u16)> {
        let product = self.device.product()?;
        if product.family != Family::ElgatoWebcam {
            return None;
        }
        let layout = camera::resolve_layout(product.family, product.code_name, &self.device.extension_units)?;
        let features = self.open().ok()?.xu_get(layout.xu2?, webcam::SEL_FEATURES).ok()?;
        webcam::firmware_version(&features)
    }

    /// XU2's unit ID when this camera's LED can be controlled: a model that
    /// supports it, advertising the LED and index selectors.
    fn led_unit(&self, layout: &UnitLayout) -> Option<u8> {
        let product = self.device.product()?;
        if !webcam::supports_led(product.code_name) {
            return None;
        }
        let xu2 = layout.xu2?;
        let unit = self.device.extension_units.iter().find(|u| u.unit_id == xu2)?;
        [webcam::SEL_LED, webcam::SEL_UVC_INDEX].iter().all(|s| unit.selectors.contains(s)).then_some(xu2)
    }

    pub fn set(&self, key: &ControlKey, value: i64) -> Result<(), String> {
        let uvc = self.open()?;
        match *key {
            ControlKey::Led { xu2, field } => {
                let (mut mode, mut brightness) = read_led(&uvc, xu2)?;
                match field {
                    LedField::Mode => mode = LedMode::from_index(value).ok_or("unknown LED mode")?,
                    LedField::Brightness => brightness = value.clamp(0, 100) as u8,
                }
                if mode != LedMode::Off && brightness == 0 {
                    brightness = 100;
                }
                for mut payload in webcam::led_writes(mode, brightness) {
                    uvc.xu_query(xu2, webcam::SEL_LED, Request::SetCur, &mut payload).map_err(|e| e.to_string())?;
                }
                Ok(())
            }
            ControlKey::V4l2(id) => {
                let value = i32::try_from(value).map_err(|_| format!("{value} out of range"))?;
                uvc.set_control(id, value).map_err(|e| e.to_string())
            }
            ControlKey::Vendor { unit, selector, len } => {
                let mut data = bytes(value, len);
                uvc.xu_query(unit, selector, Request::SetCur, &mut data).map_err(|e| e.to_string())
            }
        }
    }
}

/// Reads the LED's mode and brightness: selects each slot with `UVC_INDEX`,
/// then reads `LED_CONTROL` (`ReadRawLED`).
fn read_led(uvc: &UvcDevice, xu2: u8) -> Result<(LedMode, u8), String> {
    let level = |slot| -> Result<u8, String> {
        let mut index = webcam::led_index_payload(slot);
        uvc.xu_query(xu2, webcam::SEL_UVC_INDEX, Request::SetCur, &mut index).map_err(|e| e.to_string())?;
        let mut data = webcam::led_payload(slot, 100);
        uvc.xu_query(xu2, webcam::SEL_LED, Request::GetCur, &mut data).map_err(|e| e.to_string())?;
        webcam::led_brightness(&data).ok_or_else(|| "short LED reply".to_string())
    };
    let streaming = level(LedSlot::Streaming)?;
    let idle = level(LedSlot::Idle)?;
    Ok(webcam::led_mode(idle, streaming))
}

/// The LED mode and brightness controls. Defaults are the camera's out of
/// the box: on while streaming, full brightness.
pub fn led_controls(xu2: u8, mode: LedMode, brightness: u8) -> Vec<Control> {
    let items = [LedMode::Off, LedMode::WhileStreaming, LedMode::Always]
        .iter()
        .map(|m| MenuItem { index: *m as u32, label: m.label().into() })
        .collect();
    vec![
        Control {
            key: ControlKey::Led { xu2, field: LedField::Mode },
            group: Group::Elgato,
            label: "LED".into(),
            kind: Kind::Menu(items),
            default: LedMode::WhileStreaming as i64,
            value: mode as i64,
            inactive: false,
            display: Display::Plain,
        },
        Control {
            key: ControlKey::Led { xu2, field: LedField::Brightness },
            group: Group::Elgato,
            label: "LED brightness".into(),
            kind: Kind::Integer { min: 0, max: 100, step: 1 },
            default: 100,
            value: brightness.into(),
            inactive: mode == LedMode::Off,
            display: Display::Plain,
        },
    ]
}

/// Unsigned little-endian integer of a 1, 2 or 4-byte payload.
pub fn int(data: &[u8]) -> i64 {
    data.iter().rev().fold(0i64, |acc, b| (acc << 8) | i64::from(*b))
}

/// Encodes `value` as a `len`-byte little-endian payload.
pub fn bytes(value: i64, len: usize) -> Vec<u8> {
    value.to_le_bytes()[..len].to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::descriptors::Guid;

    fn info(id: u32, name: &str, kind: u32, min: i32, max: i32, def: i32, flags: u32) -> ControlInfo {
        ControlInfo { id, name: name.into(), kind, minimum: min, maximum: max, step: 1, default_value: def, flags }
    }

    #[test]
    fn maps_standard_controls_to_widgets() {
        let infos = vec![
            info(0x0098_0001, "User Controls", ctrl::TYPE_CTRL_CLASS, 0, 0, 0, 0),
            info(0x0098_0900, "Brightness", ctrl::TYPE_INTEGER, -9, 9, 2, 0),
            info(0x0098_090c, "White Balance, Automatic", ctrl::TYPE_BOOLEAN, 0, 1, 1, 0),
            info(0x0098_0918, "Power Line Frequency", ctrl::TYPE_MENU, 0, 2, 2, 0),
            info(0x009a_0902, "Exposure Time, Absolute", ctrl::TYPE_INTEGER, 1, 1000, 156, ctrl::FLAG_INACTIVE),
        ];
        let menu = |_: &ControlInfo| vec![MenuItem { index: 0, label: "Disabled".into() }];
        let controls = standard_controls(&infos, menu, |id| (id == 0x0098_0900).then_some(5));
        assert_eq!(controls.len(), 4);
        assert_eq!(controls[0].label, "Brightness");
        assert_eq!(controls[0].kind, Kind::Integer { min: -9, max: 9, step: 1 });
        assert_eq!((controls[0].value, controls[0].default), (5, 2));
        assert_eq!(controls[1].kind, Kind::Boolean);
        assert!(matches!(controls[2].kind, Kind::Menu(ref m) if m.len() == 1));
        assert_eq!(controls[3].group, Group::Camera);
        assert!(controls[3].inactive);
    }

    /// Extension units and ranges observed on a Facecam 4K.
    #[test]
    fn offers_only_adjustable_vendor_controls() {
        let units = vec![
            ExtensionUnit {
                interface: 0,
                unit_id: 6,
                guid: camera::XU1_GUID,
                num_controls: 12,
                selectors: vec![1, 2, 3, 6, 7, 8, 9, 10, 11, 17, 21, 24],
            },
            ExtensionUnit {
                interface: 0,
                unit_id: 7,
                guid: camera::XU2_GUID,
                num_controls: 21,
                selectors: vec![1, 2, 3, 4, 5, 6, 7, 9, 11, 12, 13, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29],
            },
            ExtensionUnit { interface: 0, unit_id: 8, guid: Guid([0; 16]), num_controls: 0, selectors: vec![] },
        ];
        let layout = camera::resolve_layout(Family::ElgatoWebcam, Some("capra"), &units).unwrap();
        let range = |unit, selector| {
            let (min, max, def) = match (unit, selector) {
                (6, 2) => (0, 2, 0),
                (7, 3) => (0, 100, 0),
                (7, 20) => (0, 100, 50),
                _ => (0, 0, 0),
            };
            Some(XuRange {
                info: 3,
                len: 1,
                min: Some(vec![min]),
                max: Some(vec![max]),
                def: Some(vec![def]),
                res: Some(vec![1]),
            })
        };
        let controls = vendor_controls(Family::ElgatoWebcam, &layout, &units, range, |_, _, _| Some(7));
        let labels: Vec<_> = controls.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels, ["Noise reduction (2D)", "Noise reduction (3D)", "Exposure metering"]);
        assert_eq!(controls[1].default, 50);
        assert_eq!(controls[1].key, ControlKey::Vendor { unit: 7, selector: 20, len: 1 });
        assert_eq!(controls[0].value, 7);
    }

    #[test]
    fn shows_pan_and_tilt_as_percent_of_travel() {
        let infos = vec![info(CID_PAN_ABSOLUTE, "Pan, Absolute", ctrl::TYPE_INTEGER, -5_184_000, 5_184_000, 0, 0)];
        let controls = standard_controls(&infos, |_| vec![], |_| Some(-2_592_000));
        assert_eq!(controls[0].display.format(controls[0].value), "-50%");
        assert_eq!(Display::Plain.format(156), "156");
    }

    #[test]
    fn builds_led_controls() {
        let controls = led_controls(7, LedMode::Off, 0);
        assert_eq!(controls.len(), 2);
        assert!(
            matches!(&controls[0].kind, Kind::Menu(items) if items.len() == 3 && items[1].label == "On while streaming")
        );
        assert!(controls[1].inactive);
        assert_eq!(controls[1].key, ControlKey::Led { xu2: 7, field: LedField::Brightness });
    }

    #[test]
    fn encodes_little_endian_integers() {
        assert_eq!(int(&[0x2c, 0x01]), 300);
        assert_eq!(bytes(300, 2), vec![0x2c, 0x01]);
        assert_eq!(int(&bytes(10485760, 4)), 10485760);
    }
}
