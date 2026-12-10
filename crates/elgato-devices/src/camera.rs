//! Vendor camera controls carried in UVC extension units.
//!
//! Elgato cameras expose features beyond standard UVC through extension
//! units. Their unit IDs differ between models and the selectors differ
//! between families; both tables come from Elgato Studio 2.0.0 for macOS
//! (see `docs/analysis/protocols.md`). Firmware upload and reboot selectors
//! are left out on purpose.

use crate::descriptors::{ExtensionUnit, Guid};
use crate::products::Family;

/// GUID of `UVC_CONTROL_XU1` (`kExtensionGuid2` in Elgato's code). Confirmed
/// on a Facecam 4K, where it is unit 6.
pub const XU1_GUID: Guid =
    Guid::from_fields(0x23E49ED0, 0x1178, 0x4f31, [0xAE, 0x52, 0xD2, 0xFB, 0x8A, 0x8D, 0x30, 0x01]);
/// GUID of `UVC_CONTROL_XU2` (`kExtensionGuid3`). Confirmed on a Facecam 4K,
/// where it is unit 7.
pub const XU2_GUID: Guid =
    Guid::from_fields(0x2C49D16A, 0x32B8, 0x4485, [0x3E, 0xA8, 0x64, 0x3A, 0x15, 0x23, 0x60, 0x02]);

/// Which extension unit a control lives in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// The vendor unit (unit type `0x1060000`).
    Vendor,
    /// `UVC_CONTROL_XU1` (unit type `0x2060000`).
    Xu1,
    /// `UVC_CONTROL_XU2` (unit type `0x2070000`).
    Xu2,
}

/// Unit IDs of one model's extension units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitLayout {
    pub name: &'static str,
    pub vendor: Option<u8>,
    pub xu1: Option<u8>,
    pub xu2: Option<u8>,
}

impl UnitLayout {
    pub fn unit_id(&self, unit: Unit) -> Option<u8> {
        match unit {
            Unit::Vendor => self.vendor,
            Unit::Xu1 => self.xu1,
            Unit::Xu2 => self.xu2,
        }
    }

    fn ids(&self) -> impl Iterator<Item = u8> {
        [self.vendor, self.xu1, self.xu2].into_iter().flatten()
    }
}

const FACECAM: UnitLayout = UnitLayout { name: "FacecamUVCUnitMapping", vendor: Some(3), xu1: None, xu2: None };
const FACECAM_PRO: UnitLayout = UnitLayout { name: "FacecamProUVCUnitMapping", vendor: Some(10), xu1: None, xu2: None };
const MK2_AND_NEO: UnitLayout = UnitLayout { name: "UVCUnitIDMK2AndNeo", vendor: Some(6), xu1: Some(7), xu2: Some(8) };
const CAPRA_V1: UnitLayout = UnitLayout { name: "UVCUnitIDCapraVersion1", vendor: None, xu1: Some(5), xu2: Some(6) };
const CAPRA_V2: UnitLayout = UnitLayout { name: "UVCUnitIDCapraVersion2", vendor: None, xu1: Some(6), xu2: Some(7) };

/// Candidate unit layouts for a product, most likely first.
pub fn layouts(family: Family, code_name: Option<&str>) -> &'static [UnitLayout] {
    match (family, code_name) {
        (Family::Facecam, _) => &[FACECAM],
        (Family::FacecamPro, _) => &[FACECAM_PRO],
        (Family::ElgatoWebcam, Some("capra")) => &[CAPRA_V2, CAPRA_V1],
        (Family::ElgatoWebcam, _) => &[MK2_AND_NEO],
        _ => &[],
    }
}

/// Picks the layout whose unit IDs all appear among the device's extension
/// units and agree with the units carrying the XU1 and XU2 GUIDs. With no
/// descriptor information, falls back to the first candidate.
pub fn resolve_layout(family: Family, code_name: Option<&str>, units: &[ExtensionUnit]) -> Option<UnitLayout> {
    let candidates = layouts(family, code_name);
    if units.is_empty() {
        return candidates.first().copied();
    }
    let unit_with = |guid: Guid| units.iter().find(|u| u.guid == guid).map(|u| u.unit_id);
    let (xu1, xu2) = (unit_with(XU1_GUID), unit_with(XU2_GUID));
    candidates
        .iter()
        .filter(|layout| layout.ids().all(|id| units.iter().any(|u| u.unit_id == id)))
        .find(|layout| xu1.is_none_or(|id| layout.xu1 == Some(id)) && xu2.is_none_or(|id| layout.xu2 == Some(id)))
        .copied()
}

/// Whether the device's descriptors advertise `control` (its selector bit is
/// set in `bmControls`). The Linux driver refuses selectors that are not.
/// `None` without descriptor information for that unit.
pub fn advertised(control: &ControlDef, layout: &UnitLayout, units: &[ExtensionUnit]) -> Option<bool> {
    let id = layout.unit_id(control.unit)?;
    let unit = units.iter().find(|u| u.unit_id == id)?;
    Some(unit.selectors.contains(&control.selector))
}

/// Selectors never queried, not even read, because Elgato's code uses them
/// for firmware upload or reboot.
pub fn is_unsafe_selector(family: Family, unit: Unit, selector: u8) -> bool {
    match (family, unit) {
        (Family::ElgatoWebcam, Unit::Xu2) => matches!(selector, 16 | 21..=24),
        (Family::ElgatoWebcam, Unit::Vendor) => selector == 5,
        (Family::Facecam, Unit::Vendor) => selector == 19,
        (Family::FacecamPro, Unit::Vendor) => selector == 1,
        _ => false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
    ReadWrite,
}

impl Access {
    pub fn readable(self) -> bool {
        matches!(self, Access::Read | Access::ReadWrite)
    }
    pub fn writable(self) -> bool {
        matches!(self, Access::Write | Access::ReadWrite)
    }
}

/// How a control's payload is shown and parsed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// 1, 2 and 4 bytes as an unsigned little-endian integer; hex otherwise.
    Auto,
    /// Two signed 32-bit little-endian integers, written `a,b`.
    I32Pair,
    /// NUL-padded ASCII text.
    Ascii,
    /// Raw bytes in hex.
    Hex,
}

/// One vendor control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControlDef {
    /// Lower-case name used on the command line.
    pub name: &'static str,
    pub unit: Unit,
    pub selector: u8,
    /// Payload length when Elgato's code fixes it; otherwise the device's
    /// `GET_LEN` decides.
    pub len: Option<u16>,
    pub access: Access,
    pub description: &'static str,
    pub format: Format,
}

const fn c(name: &'static str, unit: Unit, selector: u8, len: Option<u16>, access: Access, description: &'static str) -> ControlDef {
    ControlDef { name, unit, selector, len, access, description, format: Format::Auto }
}

impl ControlDef {
    const fn fmt(self, format: Format) -> ControlDef {
        ControlDef { format, ..self }
    }

    /// Shows a payload of this control.
    pub fn format_value(&self, data: &[u8]) -> String {
        match self.format {
            Format::Auto => format_value(data),
            Format::Hex => hex(data),
            Format::Ascii => {
                let text: String = data.iter().filter(|b| **b != 0).map(|b| *b as char).collect();
                if data.iter().all(|b| *b == 0 || b.is_ascii_graphic() || *b == b' ') { text } else { hex(data) }
            }
            Format::I32Pair if data.len() == 8 => {
                let a = i32::from_le_bytes([data[0], data[1], data[2], data[3]]);
                let b = i32::from_le_bytes([data[4], data[5], data[6], data[7]]);
                format!("{a},{b}")
            }
            Format::I32Pair => hex(data),
        }
    }

    /// Parses a value for this control, `len` bytes long.
    pub fn parse_value(&self, text: &str, len: usize) -> Result<Vec<u8>, String> {
        match self.format {
            Format::I32Pair => {
                let (a, b) = text.split_once(',').ok_or_else(|| format!("{text:?}: expected a,b"))?;
                let parse = |t: &str| t.trim().parse::<i32>().map_err(|e| format!("{t:?}: {e}"));
                let mut bytes = parse(a)?.to_le_bytes().to_vec();
                bytes.extend_from_slice(&parse(b)?.to_le_bytes());
                if bytes.len() != len {
                    return Err(format!("expected {len} bytes, got {}", bytes.len()));
                }
                Ok(bytes)
            }
            _ => parse_value(text, len),
        }
    }
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

use Access::*;
use Unit::*;

/// Facecam MK.2, MK.2 Rev.2, Neo and 4K.
pub const ELGATO_WEBCAM_CONTROLS: &[ControlDef] = &[
    c("camera-status", Xu1, 1, None, Read, "Camera state"),
    c("ae-metering", Xu1, 2, Some(1), ReadWrite, "Auto-exposure metering mode"),
    c("ae-speed", Xu1, 3, Some(2), ReadWrite, "Auto-exposure speed"),
    c("ae-lock", Xu1, 4, Some(1), ReadWrite, "Auto-exposure lock"),
    c("ae-lock-delay", Xu1, 5, Some(2), ReadWrite, "Auto-exposure lock delay"),
    c("ae-current", Xu1, 6, None, Read, "Current auto-exposure value"),
    c("ae-target", Xu1, 7, None, Read, "Auto-exposure target value"),
    c("gain", Xu1, 8, None, Read, "Current gain"),
    c("gain-limit", Xu1, 9, Some(4), ReadWrite, "Gain limit"),
    c("exposure-time", Xu1, 10, Some(4), ReadWrite, "Absolute exposure time"),
    c("exposure-time-value", Xu1, 11, None, Read, "Current absolute exposure time"),
    c("exposure-priority", Xu1, 12, Some(4), ReadWrite, "Exposure priority defaults"),
    c("focus-value", Xu1, 13, None, Read, "Current focus value"),
    c("vibrancy", Xu1, 14, Some(2), ReadWrite, "Vibrancy"),
    c("awb-lock", Xu1, 15, Some(1), ReadWrite, "Auto white balance lock"),
    c("awb-lock-delay", Xu1, 16, Some(2), Write, "Auto white balance lock delay"),
    c("tint", Xu1, 18, Some(2), Write, "Tint"),
    c("hdr", Xu1, 21, Some(1), Write, "HDR mode"),
    c("noise-reduction", Xu1, 22, Some(1), ReadWrite, "Noise reduction"),
    c("digital-window", Xu1, 23, Some(12), ReadWrite, "Digital window (zoom and pan), 12 bytes").fmt(Format::Hex),
    c("pan-tilt", Xu1, 24, None, Read, "Pan and tilt: two i32, same units as V4L2 pan/tilt absolute").fmt(Format::I32Pair),
    c("af-metering", Xu1, 25, Some(1), Write, "Autofocus metering mode"),
    c("af-lock", Xu1, 26, Some(1), Write, "Autofocus lock"),
    c("af-lock-delay", Xu1, 27, Some(2), Write, "Autofocus lock delay"),
    c("one-time-auto", Xu1, 30, Some(4), Write, "Trigger one-time auto adjustment"),
    c("features", Xu2, 1, None, Read, "Feature flags (100 bytes on Facecam 4K; embeds the serial number)").fmt(Format::Hex),
    c("video-modes", Xu2, 2, None, ReadWrite, "Video modes and codecs (0x41 or 0x81 bytes)").fmt(Format::Hex),
    c("noise-reduction-2d", Xu2, 3, Some(1), ReadWrite, "2D noise reduction level (0-100 on Facecam 4K)"),
    c("led", Xu2, 4, Some(10), ReadWrite, "LED settings, 10 bytes").fmt(Format::Hex),
    c("profile-load", Xu2, 6, Some(1), Write, "Load user profile"),
    c("profile-save", Xu2, 7, Some(1), Write, "Save user profile"),
    c("profile-clear", Xu2, 9, Some(1), Write, "Clear user profile"),
    c("mute", Xu2, 10, Some(1), ReadWrite, "Microphone mute"),
    c("usb-transfer-mode", Xu2, 11, Some(1), ReadWrite, "USB transfer mode"),
    c("power-line-frequency", Xu2, 14, Some(1), ReadWrite, "Anti-flicker frequency"),
    c("power-line-frequency-mode", Xu2, 15, Some(1), ReadWrite, "Anti-flicker mode"),
    c("noise-reduction-3d", Xu2, 20, Some(1), ReadWrite, "3D noise reduction level (0-100, default 50 on Facecam 4K)"),
    c("serial-number", Xu2, 26, None, Read, "Serial number, ASCII (seen on Facecam 4K; not used by Elgato Studio)").fmt(Format::Ascii),
    c("binning", Xu2, 29, Some(2), ReadWrite, "Sensor binning mode"),
];

/// Original Facecam.
pub const FACECAM_CONTROLS: &[ControlDef] = &[
    c("exposure-metering", Vendor, 8, Some(1), ReadWrite, "0 manual, 1 centre-weighted, 2 average"),
    c("noise-reduction", Vendor, 18, Some(1), ReadWrite, "Noise reduction"),
    c("exposure-time", Vendor, 20, Some(4), ReadWrite, "Exposure time"),
    c("ae-speed", Vendor, 21, Some(2), ReadWrite, "Auto-exposure speed"),
    c("shutter-speed", Vendor, 22, Some(2), Read, "Current shutter speed"),
    c("iso", Vendor, 23, Some(2), Read, "Current ISO"),
    c("white-balance-temperature", Vendor, 24, Some(2), Read, "Current white-balance temperature"),
    c("ae-lock", Vendor, 25, Some(1), ReadWrite, "Auto-exposure lock"),
];

/// Facecam Pro.
pub const FACECAM_PRO_CONTROLS: &[ControlDef] = &[
    c("exposure-metering", Vendor, 2, Some(1), ReadWrite, "0 average, 1 centre, 2 spot"),
    c("device-info", Vendor, 3, None, Read, "Device information"),
    c("touch-exposure-position", Vendor, 4, None, ReadWrite, "Touch-to-exposure position"),
    c("touch-focus-position", Vendor, 5, None, ReadWrite, "Touch-to-focus position"),
    c("focus-metering", Vendor, 6, Some(1), ReadWrite, "Focus metering mode"),
    c("encoder-bitrate", Vendor, 8, Some(4), ReadWrite, "Encoder bitrate"),
    c("led-brightness", Vendor, 9, Some(1), ReadWrite, "LED brightness"),
    c("exposure-compensation", Vendor, 10, Some(1), ReadWrite, "Exposure compensation"),
    c("load-defaults", Vendor, 12, Some(1), Write, "Load default settings"),
    c("usb-power-spec", Vendor, 13, Some(2), Read, "USB power specification"),
    c("exposure-time", Vendor, 15, Some(4), ReadWrite, "Exposure time"),
    c("digital-window", Vendor, 16, Some(12), ReadWrite, "Digital window (zoom and pan), 12 bytes").fmt(Format::Hex),
];

/// Vendor controls for a product family.
pub fn controls(family: Family) -> &'static [ControlDef] {
    match family {
        Family::ElgatoWebcam => ELGATO_WEBCAM_CONTROLS,
        Family::Facecam => FACECAM_CONTROLS,
        Family::FacecamPro => FACECAM_PRO_CONTROLS,
        _ => &[],
    }
}

pub fn find_control(family: Family, name: &str) -> Option<&'static ControlDef> {
    controls(family).iter().find(|c| c.name == name)
}

/// Formats a control payload: 1, 2 and 4-byte values as unsigned
/// little-endian integers, anything else as hex.
pub fn format_value(data: &[u8]) -> String {
    match data.len() {
        1 => data[0].to_string(),
        2 => u16::from_le_bytes([data[0], data[1]]).to_string(),
        4 => u32::from_le_bytes([data[0], data[1], data[2], data[3]]).to_string(),
        _ => data.iter().map(|b| format!("{b:02x}")).collect(),
    }
}

/// Parses a value for a control of `len` bytes: a decimal or `0x` integer
/// for 1, 2 and 4 bytes, otherwise exactly `len` bytes of hex.
pub fn parse_value(text: &str, len: usize) -> Result<Vec<u8>, String> {
    let int = |t: &str| match t.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(hex, 16),
        None => t.parse::<u64>(),
    };
    let bytes = match len {
        1 | 2 | 4 => {
            let value = int(text).map_err(|e| format!("{text:?}: {e}"))?;
            if len < 8 && value >> (len * 8) != 0 {
                return Err(format!("{value} does not fit in {len} byte(s)"));
            }
            value.to_le_bytes()[..len].to_vec()
        }
        _ => {
            let hex: String = text.chars().filter(|c| !c.is_whitespace()).collect();
            if hex.len() % 2 != 0 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(format!("{text:?} is not hex bytes"));
            }
            (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
        }
    };
    if bytes.len() != len {
        return Err(format!("expected {len} bytes, got {}", bytes.len()));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::descriptors::Guid;

    fn xu(unit_id: u8) -> ExtensionUnit {
        // GUID of zeros: matches neither XU1 nor XU2.
        ExtensionUnit { interface: 0, unit_id, guid: Guid([0; 16]), num_controls: 0, selectors: vec![] }
    }

    #[test]
    fn resolves_capra_layout_from_descriptors() {
        let v1 = resolve_layout(Family::ElgatoWebcam, Some("capra"), &[xu(5), xu(6)]).unwrap();
        assert_eq!(v1.name, "UVCUnitIDCapraVersion1");
        let v2 = resolve_layout(Family::ElgatoWebcam, Some("capra"), &[xu(6), xu(7)]).unwrap();
        assert_eq!(v2.name, "UVCUnitIDCapraVersion2");
        assert_eq!(v2.unit_id(Unit::Xu1), Some(6));
        assert!(resolve_layout(Family::ElgatoWebcam, Some("capra"), &[xu(9)]).is_none());
        let mk2 = resolve_layout(Family::ElgatoWebcam, Some("tipo"), &[]).unwrap();
        assert_eq!((mk2.vendor, mk2.xu1, mk2.xu2), (Some(6), Some(7), Some(8)));
        assert!(resolve_layout(Family::CamLink, None, &[]).is_none());
    }

    /// Extension units reported by a Facecam 4K (0fd9:0092) on Linux.
    fn facecam_4k_units() -> Vec<ExtensionUnit> {
        let unit = |unit_id, guid: &str, selectors: &[u8]| ExtensionUnit {
            interface: 0,
            unit_id,
            guid: Guid::parse(guid).unwrap(),
            num_controls: selectors.len() as u8,
            selectors: selectors.to_vec(),
        };
        vec![
            unit(6, "{23E49ED0-1178-4F31-AE52-D2FB8A8D3001}", &[1, 2, 3, 6, 7, 8, 9, 10, 11, 17, 21, 24]),
            unit(7, "{2C49D16A-32B8-4485-3EA8-643A15236002}", &[1, 2, 3, 4, 5, 6, 7, 9, 11, 12, 13, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29]),
            unit(8, "{D800B323-6777-48C6-B600-C4D9AB5C9003}", &[]),
        ]
    }

    #[test]
    fn real_facecam_4k_resolves_to_capra_v2() {
        let units = facecam_4k_units();
        let layout = resolve_layout(Family::ElgatoWebcam, Some("capra"), &units).unwrap();
        assert_eq!(layout.name, "UVCUnitIDCapraVersion2");
        let ae_lock = find_control(Family::ElgatoWebcam, "ae-lock").unwrap();
        assert_eq!(advertised(ae_lock, &layout, &units), Some(false));
        let led = find_control(Family::ElgatoWebcam, "led").unwrap();
        assert_eq!(advertised(led, &layout, &units), Some(true));
        assert!(is_unsafe_selector(Family::ElgatoWebcam, Unit::Xu2, 21));
        assert!(!is_unsafe_selector(Family::ElgatoWebcam, Unit::Xu1, 21));
    }

    #[test]
    fn guids_rule_out_layouts_with_matching_ids() {
        // Units 5, 6 and 7 all exist, but the GUIDs put XU1 on 6: version 2.
        let mut units = facecam_4k_units();
        units[2].unit_id = 5;
        let layout = resolve_layout(Family::ElgatoWebcam, Some("capra"), &units).unwrap();
        assert_eq!(layout.name, "UVCUnitIDCapraVersion2");
    }

    #[test]
    fn control_tables_are_consistent() {
        for family in [Family::ElgatoWebcam, Family::Facecam, Family::FacecamPro] {
            let table = controls(family);
            for (i, a) in table.iter().enumerate() {
                assert!(table[i + 1..].iter().all(|b| b.name != a.name), "duplicate {}", a.name);
                assert!(table[i + 1..].iter().all(|b| (b.unit, b.selector) != (a.unit, a.selector)));
                assert!(layouts(family, None).iter().any(|l| l.unit_id(a.unit).is_some()));
            }
        }
        assert_eq!(find_control(Family::ElgatoWebcam, "ae-lock").unwrap().selector, 4);
    }

    #[test]
    fn formats_observed_facecam_4k_payloads() {
        let pan_tilt = find_control(Family::ElgatoWebcam, "pan-tilt").unwrap();
        let min = [0x00, 0xe6, 0xb0, 0xff, 0x60, 0x81, 0xd3, 0xff];
        assert_eq!(pan_tilt.format_value(&min), "-5184000,-2916000");
        assert_eq!(pan_tilt.parse_value("-5184000,-2916000", 8).unwrap(), min);

        let serial = find_control(Family::ElgatoWebcam, "serial-number").unwrap();
        let mut data = vec![0u8];
        data.extend_from_slice(b"TESTSERIAL0001");
        data.resize(33, 0);
        assert_eq!(serial.format_value(&data), "TESTSERIAL0001");

        let led = find_control(Family::ElgatoWebcam, "led").unwrap();
        assert_eq!(led.format_value(&[0x30, 0, 3, 0, 0, 0xff, 0, 0, 0, 0]), "3000030000ff00000000");
    }

    #[test]
    fn values_round_trip() {
        assert_eq!(parse_value("300", 2).unwrap(), vec![0x2c, 0x01]);
        assert_eq!(format_value(&[0x2c, 0x01]), "300");
        assert_eq!(parse_value("0xff", 1).unwrap(), vec![0xff]);
        assert!(parse_value("256", 1).is_err());
        assert_eq!(parse_value("000102030405060708090a0b", 12).unwrap().len(), 12);
        assert!(parse_value("0001", 12).is_err());
        assert_eq!(format_value(&[1, 2, 3]), "010203");
    }
}
