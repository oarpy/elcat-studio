//! Parsing of USB configuration descriptors to find UVC extension units.
//!
//! Linux exposes the raw descriptors of every USB device in
//! `/sys/bus/usb/devices/<dev>/descriptors`: the 18-byte device descriptor
//! followed by the configuration descriptor(s). Elgato cameras and capture
//! cards expose vendor features through UVC extension units (XU), each
//! identified by a GUID. The kernel's `UVCIOC_CTRL_QUERY` ioctl addresses an
//! extension unit by its unit ID, which differs between products, so the ID
//! has to be looked up from the descriptors by GUID.

use std::fmt;

const DESC_INTERFACE: u8 = 0x04;
const DESC_CS_INTERFACE: u8 = 0x24;
const CLASS_VIDEO: u8 = 0x0e;
const SUBCLASS_VIDEO_CONTROL: u8 = 0x01;
const VC_EXTENSION_UNIT: u8 = 0x06;
const DEVICE_DESCRIPTOR_LEN: usize = 18;

/// A GUID in its canonical textual form, stored as the 16 bytes a USB
/// descriptor carries (the first three fields little-endian).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Guid(pub [u8; 16]);

impl Guid {
    /// Parses `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` (braces optional,
    /// case-insensitive) into descriptor byte order.
    pub fn parse(text: &str) -> Option<Guid> {
        let hex: String = text
            .trim()
            .trim_start_matches('{')
            .trim_end_matches('}')
            .chars()
            .filter(|c| *c != '-')
            .collect();
        if hex.len() != 32 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let mut be = [0u8; 16];
        for (i, byte) in be.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
        }
        let mut le = be;
        le[0..4].reverse();
        le[4..6].reverse();
        le[6..8].reverse();
        Some(Guid(le))
    }

    /// Same as [`Guid::parse`] for compile-time known constants.
    pub const fn from_fields(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> Guid {
        let a = d1.to_le_bytes();
        let b = d2.to_le_bytes();
        let c = d3.to_le_bytes();
        Guid([
            a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d4[0], d4[1], d4[2], d4[3], d4[4],
            d4[5], d4[6], d4[7],
        ])
    }
}

impl fmt::Display for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let b = &self.0;
        write!(
            f,
            "{{{:02X}{:02X}{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
            b[3], b[2], b[1], b[0], b[5], b[4], b[7], b[6], b[8], b[9], b[10], b[11], b[12], b[13],
            b[14], b[15]
        )
    }
}

impl fmt::Debug for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// One UVC extension unit found in a VideoControl interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionUnit {
    /// `bInterfaceNumber` of the VideoControl interface holding the unit.
    pub interface: u8,
    /// `bUnitID`: the value `UVCIOC_CTRL_QUERY` takes as `unit`.
    pub unit_id: u8,
    pub guid: Guid,
    /// `bNumControls` as declared.
    pub num_controls: u8,
    /// Selectors (1-based) whose bit is set in `bmControls`.
    pub selectors: Vec<u8>,
}

/// Returns every extension unit declared in `descriptors`, the content of a
/// sysfs `descriptors` file. A leading device descriptor is skipped when
/// present; truncated or malformed trailing data ends the walk.
pub fn extension_units(descriptors: &[u8]) -> Vec<ExtensionUnit> {
    let mut data = descriptors;
    if data.len() >= DEVICE_DESCRIPTOR_LEN && data[0] as usize == DEVICE_DESCRIPTOR_LEN && data[1] == 0x01 {
        data = &data[DEVICE_DESCRIPTOR_LEN..];
    }

    let mut units = Vec::new();
    let mut in_video_control: Option<u8> = None;
    let mut offset = 0;
    while offset + 2 <= data.len() {
        let len = data[offset] as usize;
        if len < 2 || offset + len > data.len() {
            break;
        }
        let desc = &data[offset..offset + len];
        match desc[1] {
            DESC_INTERFACE if len >= 9 => {
                in_video_control = (desc[5] == CLASS_VIDEO && desc[6] == SUBCLASS_VIDEO_CONTROL)
                    .then_some(desc[2]);
            }
            DESC_CS_INTERFACE if len >= 3 && desc[2] == VC_EXTENSION_UNIT => {
                if let (Some(interface), Some(unit)) = (in_video_control, parse_extension_unit(desc)) {
                    units.push(ExtensionUnit { interface, ..unit });
                }
            }
            _ => {}
        }
        offset += len;
    }
    units
}

fn parse_extension_unit(desc: &[u8]) -> Option<ExtensionUnit> {
    // bLength, bDescriptorType, bDescriptorSubtype, bUnitID, guid[16],
    // bNumControls, bNrInPins, baSourceID[p], bControlSize, bmControls[n], iExtension
    let unit_id = *desc.get(3)?;
    let guid = Guid(desc.get(4..20)?.try_into().ok()?);
    let num_controls = *desc.get(20)?;
    let pins = *desc.get(21)? as usize;
    let control_size = *desc.get(22 + pins)? as usize;
    let bitmap = desc.get(23 + pins..23 + pins + control_size)?;
    let selectors = bitmap
        .iter()
        .enumerate()
        .flat_map(|(byte, bits)| {
            (0..8).filter(move |bit| bits & (1 << bit) != 0).map(move |bit| (byte * 8 + bit + 1) as u8)
        })
        .collect();
    Some(ExtensionUnit { interface: 0, unit_id, guid, num_controls, selectors })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FACECAM_XU: &str = "{23E49ED0-1178-4f31-AE52-D2FB8A8D3001}";

    #[test]
    fn guid_round_trips_and_uses_descriptor_byte_order() {
        let guid = Guid::parse(FACECAM_XU).unwrap();
        assert_eq!(&guid.0[..4], &[0xD0, 0x9E, 0xE4, 0x23]);
        assert_eq!(&guid.0[4..8], &[0x78, 0x11, 0x31, 0x4F]);
        assert_eq!(guid.to_string(), FACECAM_XU.to_uppercase());
        assert_eq!(
            guid,
            Guid::from_fields(0x23E49ED0, 0x1178, 0x4f31, [0xAE, 0x52, 0xD2, 0xFB, 0x8A, 0x8D, 0x30, 0x01])
        );
        assert!(Guid::parse("not-a-guid").is_none());
    }

    fn device_descriptor() -> Vec<u8> {
        let mut d = vec![18, 0x01];
        d.extend_from_slice(&[0; 16]);
        d
    }

    fn interface(number: u8, class: u8, subclass: u8) -> Vec<u8> {
        vec![9, DESC_INTERFACE, number, 0, 0, class, subclass, 0, 0]
    }

    fn xu(unit_id: u8, guid: Guid, bitmap: &[u8]) -> Vec<u8> {
        let mut d = vec![0, DESC_CS_INTERFACE, VC_EXTENSION_UNIT, unit_id];
        d.extend_from_slice(&guid.0);
        d.extend_from_slice(&[8, 1, 2, bitmap.len() as u8]);
        d.extend_from_slice(bitmap);
        d.push(0);
        d[0] = d.len() as u8;
        d
    }

    #[test]
    fn finds_extension_units_in_video_control_interfaces_only() {
        let guid = Guid::parse(FACECAM_XU).unwrap();
        let mut blob = device_descriptor();
        blob.extend(vec![9, 0x02, 0, 0, 2, 1, 0, 0x80, 250]); // configuration
        blob.extend(interface(0, CLASS_VIDEO, SUBCLASS_VIDEO_CONTROL));
        blob.extend(xu(4, guid, &[0b0000_0101, 0b1000_0000]));
        blob.extend(interface(1, 0x03, 0)); // HID: not VideoControl
        blob.extend(xu(9, guid, &[0xff]));

        let units = extension_units(&blob);
        assert_eq!(units.len(), 1);
        assert_eq!(units[0].interface, 0);
        assert_eq!(units[0].unit_id, 4);
        assert_eq!(units[0].guid, guid);
        assert_eq!(units[0].selectors, vec![1, 3, 16]);
    }

    #[test]
    fn stops_on_truncated_descriptor() {
        let mut blob = interface(0, CLASS_VIDEO, SUBCLASS_VIDEO_CONTROL);
        blob.extend_from_slice(&[40, DESC_CS_INTERFACE, VC_EXTENSION_UNIT, 1]);
        assert!(extension_units(&blob).is_empty());
    }
}
