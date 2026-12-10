//! Linux support for Elgato video devices.
//!
//! This crate is the Linux counterpart of the device layer that Elgato Studio
//! for macOS ships as `EGAVDeviceSupport.framework`: device discovery, UVC
//! controls and the vendor extension units the cameras and capture cards use.

pub mod camera;
#[cfg(target_os = "linux")]
pub mod controls;
pub mod descriptors;
pub mod discovery;
pub mod products;
#[cfg(target_os = "linux")]
pub mod settings;
#[cfg(target_os = "linux")]
pub mod uvc;
pub mod webcam;

pub use descriptors::{ExtensionUnit, Guid};
pub use discovery::{elgato_devices, usb_devices, UsbDevice, ELGATO_VENDOR_ID};
pub use products::{product, Family, Product, DISPLAYLINK_VENDOR_ID};
