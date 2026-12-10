//! Known Elgato products, by USB vendor and product ID.
//!
//! Recovered from Elgato Studio 2.0.0 for macOS (`ElgatoDeviceCapabilities.json`
//! and `EGAV_ElgatoDeviceTypeFromDeviceID`); see `docs/analysis/protocols.md`.

use crate::discovery::ELGATO_VENDOR_ID;

/// USB vendor ID of DisplayLink, which the Prompter enumerates under.
pub const DISPLAYLINK_VENDOR_ID: u16 = 0x17e9;

/// How a product is driven.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    /// Original Facecam: vendor extension unit and a HID protocol.
    Facecam,
    /// Facecam Pro: its own vendor extension unit.
    FacecamPro,
    /// Facecam MK.2, MK.2 Rev.2, Neo and 4K: extension units XU1 and XU2.
    ElgatoWebcam,
    /// Cam Link and Cam Link 4K (rev. 1–3).
    CamLink,
    /// Cam Link 4K MK.2 (Realtek UB700E): AT commands over an extension unit.
    CamLinkRealtek,
    /// Game Capture USB devices.
    GameCapture,
    /// Elgato Prompter (a DisplayLink display with HID).
    Prompter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Product {
    pub vendor_id: u16,
    pub product_id: u16,
    pub name: &'static str,
    /// Elgato's internal code name, when the capabilities file gives one.
    pub code_name: Option<&'static str>,
    pub family: Family,
}

const fn elgato(product_id: u16, name: &'static str, code_name: Option<&'static str>, family: Family) -> Product {
    Product { vendor_id: ELGATO_VENDOR_ID, product_id, name, code_name, family }
}

use Family::*;

pub const PRODUCTS: &[Product] = &[
    elgato(0x0077, "Facecam (USB 2.0)", None, Facecam),
    elgato(0x0078, "Facecam", None, Facecam),
    elgato(0x0087, "Facecam Pro (USB 2.0)", None, FacecamPro),
    elgato(0x0079, "Facecam Pro", None, FacecamPro),
    elgato(0x0081, "Facecam Neo", None, ElgatoWebcam),
    elgato(0x0093, "Facecam MK.2 (USB 2.0)", Some("tipo"), ElgatoWebcam),
    elgato(0x0094, "Facecam MK.2", Some("tipo"), ElgatoWebcam),
    elgato(0x00d6, "Facecam MK.2 Rev.2 (USB 2.0)", Some("tipo2"), ElgatoWebcam),
    elgato(0x00d7, "Facecam MK.2 Rev.2", Some("tipo2"), ElgatoWebcam),
    elgato(0x0091, "Facecam 4K (USB 2.0)", Some("capra"), ElgatoWebcam),
    elgato(0x0092, "Facecam 4K", Some("capra"), ElgatoWebcam),
    elgato(0x0061, "Cam Link", None, CamLink),
    elgato(0x0062, "Cam Link", None, CamLink),
    elgato(0x0066, "Cam Link 4K", None, CamLink),
    elgato(0x0067, "Cam Link 4K", None, CamLink),
    elgato(0x007b, "Cam Link 4K", None, CamLink),
    elgato(0x0085, "Cam Link 4K", None, CamLink),
    elgato(0x00a1, "Cam Link 4K", Some("cam-link-4k-rev3"), CamLink),
    elgato(0x00a2, "Cam Link 4K", Some("cam-link-4k-rev3"), CamLink),
    elgato(0x00f4, "Cam Link 4K MK.2", Some("cam-link-4k-rev4"), CamLinkRealtek),
    elgato(0x00f5, "Cam Link 4K MK.2", Some("cam-link-4k-rev4"), CamLinkRealtek),
    elgato(0x006a, "Game Capture HD60 S+", None, GameCapture),
    elgato(0x006b, "Game Capture HD60 S+", None, GameCapture),
    elgato(0x0082, "Game Capture HD60 X", None, GameCapture),
    elgato(0x0083, "Game Capture HD60 X", None, GameCapture),
    elgato(0x008a, "Game Capture HD60 X Rev.2", None, GameCapture),
    elgato(0x008b, "Game Capture HD60 X Rev.2", None, GameCapture),
    elgato(0x008c, "Game Capture Neo", Some("gc-neo"), GameCapture),
    elgato(0x008d, "Game Capture Neo", Some("gc-neo"), GameCapture),
    elgato(0x009b, "Game Capture 4K X", Some("gc-4k-x"), GameCapture),
    elgato(0x009c, "Game Capture 4K X", Some("gc-4k-x-usb3"), GameCapture),
    elgato(0x009d, "Game Capture 4K X (USB 2.0)", Some("gc-4k-x-usb2"), GameCapture),
    elgato(0x00ae, "Game Capture 4K S", None, GameCapture),
    elgato(0x00af, "Game Capture 4K S", None, GameCapture),
    elgato(0x00db, "Game Capture 4K S", None, GameCapture),
    elgato(0x00dc, "Game Capture 4K S", None, GameCapture),
    Product { vendor_id: DISPLAYLINK_VENDOR_ID, product_id: 0xff1a, name: "Elgato Prompter", code_name: None, family: Prompter },
    Product { vendor_id: DISPLAYLINK_VENDOR_ID, product_id: 0xff20, name: "Elgato Prompter XL", code_name: None, family: Prompter },
];

/// Looks up a product by USB IDs.
pub fn product(vendor_id: u16, product_id: u16) -> Option<&'static Product> {
    PRODUCTS.iter().find(|p| p.vendor_id == vendor_id && p.product_id == product_id)
}

/// Screen size of a Prompter model, in pixels (`gPrompterSizes`).
pub fn prompter_screen_size(product_id: u16) -> Option<(u32, u32)> {
    match product_id {
        0xff1a => Some((1024, 600)),
        0xff20 => Some((1920, 1080)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn looks_up_products_and_ids_are_unique() {
        assert_eq!(product(0x0fd9, 0x0094).unwrap().name, "Facecam MK.2");
        assert_eq!(product(0x0fd9, 0x0092).unwrap().family, Family::ElgatoWebcam);
        assert_eq!(product(0x17e9, 0xff20).unwrap().family, Family::Prompter);
        assert!(product(0x17e9, 0x0001).is_none());
        let ids: HashSet<_> = PRODUCTS.iter().map(|p| (p.vendor_id, p.product_id)).collect();
        assert_eq!(ids.len(), PRODUCTS.len());
        assert_eq!(prompter_screen_size(0xff1a), Some((1024, 600)));
    }
}
