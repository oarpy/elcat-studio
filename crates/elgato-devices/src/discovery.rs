//! Discovery of Elgato USB devices through sysfs.
//!
//! Each USB device directory under `/sys/bus/usb/devices` carries `idVendor`,
//! `idProduct`, `product`, `serial` and `descriptors`. Its interface
//! subdirectories hold the kernel nodes bound to it: `video4linux/videoN` for
//! UVC video and `hidraw/hidrawN` for HID.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::descriptors::{extension_units, ExtensionUnit};

/// USB vendor ID used by Elgato devices (observed in EGAVDeviceSupport as
/// `usb#vid_0fd9&pid_`).
pub const ELGATO_VENDOR_ID: u16 = 0x0fd9;

/// Default sysfs location of USB devices.
pub const SYSFS_USB_DEVICES: &str = "/sys/bus/usb/devices";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsbDevice {
    /// sysfs device directory, e.g. `/sys/bus/usb/devices/3-2`.
    pub sysfs_path: PathBuf,
    pub vendor_id: u16,
    pub product_id: u16,
    pub product: Option<String>,
    pub serial: Option<String>,
    /// V4L2 capture nodes (`/dev/videoN` whose sysfs `index` is 0).
    pub video_nodes: Vec<PathBuf>,
    /// `/dev/hidrawN` nodes.
    pub hidraw_nodes: Vec<PathBuf>,
    pub extension_units: Vec<ExtensionUnit>,
}

/// Lists Elgato devices on this machine: everything with Elgato's vendor ID,
/// plus known products under other vendor IDs (the Prompter enumerates as a
/// DisplayLink device). A system without USB in sysfs (such as a container)
/// has none.
pub fn elgato_devices() -> io::Result<Vec<UsbDevice>> {
    elgato_devices_in(Path::new(SYSFS_USB_DEVICES))
}

/// [`elgato_devices`] under another sysfs `devices` directory.
pub fn elgato_devices_in(root: &Path) -> io::Result<Vec<UsbDevice>> {
    match usb_devices(root, None) {
        Ok(devices) => Ok(devices
            .into_iter()
            .filter(|d| d.vendor_id == ELGATO_VENDOR_ID || crate::products::product(d.vendor_id, d.product_id).is_some())
            .collect()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(err) => Err(err),
    }
}

impl UsbDevice {
    /// The known product this device is, if any.
    pub fn product(&self) -> Option<&'static crate::products::Product> {
        crate::products::product(self.vendor_id, self.product_id)
    }
}

/// Lists USB devices under `root` (a sysfs `devices` directory), optionally
/// filtered by vendor ID. Interface entries (`1-2:1.0`) and hubs without
/// `idVendor` are skipped.
pub fn usb_devices(root: &Path, vendor: Option<u16>) -> io::Result<Vec<UsbDevice>> {
    let mut devices = Vec::new();
    for entry in fs::read_dir(root)? {
        let path = entry?.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if name.contains(':') {
            continue;
        }
        let Some(vendor_id) = read_hex(&path.join("idVendor")) else { continue };
        if vendor.is_some_and(|v| v != vendor_id) {
            continue;
        }
        let Some(product_id) = read_hex(&path.join("idProduct")) else { continue };
        let descriptors = fs::read(path.join("descriptors")).unwrap_or_default();
        let mut device = UsbDevice {
            vendor_id,
            product_id,
            product: read_trimmed(&path.join("product")),
            serial: read_trimmed(&path.join("serial")),
            video_nodes: Vec::new(),
            hidraw_nodes: Vec::new(),
            extension_units: extension_units(&descriptors),
            sysfs_path: path.clone(),
        };
        collect_nodes(&path, &mut device, 0);
        device.video_nodes.sort();
        device.hidraw_nodes.sort();
        devices.push(device);
    }
    devices.sort_by(|a, b| a.sysfs_path.cmp(&b.sysfs_path));
    Ok(devices)
}

fn collect_nodes(dir: &Path, device: &mut UsbDevice, depth: usize) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // Only descend into this device's interfaces and their children,
        // never into child USB devices (they have their own entry).
        let is_child_device = depth == 0 && !name.contains(':') && path.join("idVendor").exists();
        if is_child_device || entry.file_type().map(|t| t.is_symlink()).unwrap_or(true) {
            continue;
        }
        if !path.is_dir() {
            continue;
        }
        match name.as_ref() {
            "video4linux" => {
                for node in subdirs(&path) {
                    let index = read_trimmed(&node.join("index"));
                    if index.as_deref().unwrap_or("0") == "0" {
                        device.video_nodes.push(dev_node(&node));
                    }
                }
            }
            "hidraw" => device.hidraw_nodes.extend(subdirs(&path).iter().map(|n| dev_node(n))),
            _ => collect_nodes(&path, device, depth + 1),
        }
    }
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .map(|entries| entries.flatten().map(|e| e.path()).collect())
        .unwrap_or_default()
}

fn dev_node(sysfs_node: &Path) -> PathBuf {
    Path::new("/dev").join(sysfs_node.file_name().unwrap_or_default())
}

fn read_trimmed(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

fn read_hex(path: &Path) -> Option<u16> {
    u16::from_str_radix(&read_trimmed(path)?, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{create_dir_all, write};

    fn usb_device(root: &Path, name: &str, vid: &str, pid: &str) -> PathBuf {
        let dir = root.join(name);
        create_dir_all(&dir).unwrap();
        write(dir.join("idVendor"), format!("{vid}\n")).unwrap();
        write(dir.join("idProduct"), format!("{pid}\n")).unwrap();
        write(dir.join("product"), "Test Camera\n").unwrap();
        dir
    }

    #[test]
    fn finds_elgato_devices_and_their_nodes() {
        let root = tempfile::tempdir().unwrap();
        let cam = usb_device(root.path(), "3-2", "0fd9", "1234");
        usb_device(root.path(), "3-3", "046d", "085e");
        create_dir_all(root.path().join("3-2:1.0")).unwrap();

        let v0 = cam.join("3-2:1.0/video4linux/video2");
        let v1 = cam.join("3-2:1.0/video4linux/video3");
        create_dir_all(&v0).unwrap();
        create_dir_all(&v1).unwrap();
        write(v0.join("index"), "0\n").unwrap();
        write(v1.join("index"), "1\n").unwrap();
        create_dir_all(cam.join("3-2:1.3/0003:0FD9:1234.0007/hidraw/hidraw5")).unwrap();

        let prompter = usb_device(root.path(), "1-4", "17e9", "ff1a");
        create_dir_all(prompter.join("1-4:1.0")).unwrap();
        usb_device(root.path(), "1-5", "17e9", "4301"); // other DisplayLink device

        let all = elgato_devices_in(root.path()).unwrap();
        let ids: Vec<_> = all.iter().map(|d| (d.vendor_id, d.product_id)).collect();
        assert_eq!(ids, vec![(0x17e9, 0xff1a), (0x0fd9, 0x1234)]);
        assert_eq!(all[0].product().unwrap().name, "Elgato Prompter");
        assert!(elgato_devices_in(&root.path().join("missing")).unwrap().is_empty());

        let devices = usb_devices(root.path(), Some(ELGATO_VENDOR_ID)).unwrap();
        assert_eq!(devices.len(), 1);
        let d = &devices[0];
        assert_eq!((d.vendor_id, d.product_id), (0x0fd9, 0x1234));
        assert_eq!(d.product.as_deref(), Some("Test Camera"));
        assert_eq!(d.video_nodes, vec![PathBuf::from("/dev/video2")]);
        assert_eq!(d.hidraw_nodes, vec![PathBuf::from("/dev/hidraw5")]);
    }
}
