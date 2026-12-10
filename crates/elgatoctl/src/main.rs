use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use elgato_devices::camera::{self, ControlDef, UnitLayout};
use elgato_devices::{elgato_devices, ExtensionUnit, Family, UsbDevice};

#[derive(Parser)]
#[command(name = "elgatoctl", about = "Control Elgato devices on Linux")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List connected Elgato devices with their video, HID and extension units.
    List,
    /// List the standard UVC controls of a video node.
    Controls { device: PathBuf },
    /// Read a standard control by its V4L2 ID (decimal or 0x hex).
    Get { device: PathBuf, id: String },
    /// Write a standard control.
    Set { device: PathBuf, id: String, value: i32 },
    /// Read an extension-unit control: prints its bytes in hex.
    XuGet { device: PathBuf, unit: u8, selector: u8 },
    /// Write an extension-unit control from hex bytes (e.g. 01ff00).
    XuSet { device: PathBuf, unit: u8, selector: u8, hex: String },
    /// List the vendor controls known for the camera behind a video node.
    VendorControls { device: PathBuf },
    /// Read a vendor control by name (see vendor-controls).
    VendorGet { device: PathBuf, name: String },
    /// Write a vendor control by name: an integer for 1, 2 and 4-byte
    /// controls, hex bytes otherwise.
    VendorSet { device: PathBuf, name: String, value: String },
    /// Show what a camera reports about itself: firmware, video mode, LED.
    Info { device: PathBuf },
    /// Save, restore or show a camera's settings (the same files the
    /// elcat-studio app uses).
    Settings {
        #[command(subcommand)]
        action: SettingsAction,
    },
    /// Read-only dump of every selector the camera's extension units
    /// advertise: capabilities, length, current, minimum, maximum and default.
    /// Firmware and reboot selectors are skipped.
    VendorDump { device: PathBuf },
}

#[derive(Subcommand)]
enum SettingsAction {
    /// Print where the camera's settings are stored and what they hold.
    Show {
        device: PathBuf,
        /// Use this file instead of the default location.
        #[arg(long)]
        file: Option<PathBuf>,
    },
    /// Store the camera's current values.
    Save {
        device: PathBuf,
        #[arg(long)]
        file: Option<PathBuf>,
    },
    /// Apply stored values to the camera.
    Restore {
        device: PathBuf,
        #[arg(long)]
        file: Option<PathBuf>,
    },
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("elgatoctl: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    use elgato_devices::uvc::UvcDevice;
    match cli.command {
        Command::List => {
            let devices = elgato_devices()?;
            if devices.is_empty() {
                println!("No Elgato devices found.");
            }
            for d in devices {
                let name = d.product().map(|p| p.name).or(d.product.as_deref()).unwrap_or("?");
                println!(
                    "{:04x}:{:04x}  {}  serial={}  ({})",
                    d.vendor_id,
                    d.product_id,
                    name,
                    d.serial.as_deref().unwrap_or("-"),
                    d.sysfs_path.display()
                );
                for v in &d.video_nodes {
                    println!("    video   {}", v.display());
                }
                for h in &d.hidraw_nodes {
                    println!("    hidraw  {}", h.display());
                }
                for xu in &d.extension_units {
                    println!(
                        "    xu      unit={} {} selectors={:?}",
                        xu.unit_id, xu.guid, xu.selectors
                    );
                }
            }
        }
        Command::Controls { device } => {
            for c in UvcDevice::open(device)?.controls()? {
                println!(
                    "0x{:08x}  {:<32} min={} max={} step={} default={}",
                    c.id, c.name, c.minimum, c.maximum, c.step, c.default_value
                );
            }
        }
        Command::Get { device, id } => {
            println!("{}", UvcDevice::open(device)?.get_control(parse_id(&id)?)?);
        }
        Command::Set { device, id, value } => {
            UvcDevice::open(device)?.set_control(parse_id(&id)?, value)?;
        }
        Command::XuGet { device, unit, selector } => {
            let data = UvcDevice::open(device)?.xu_get(unit, selector)?;
            println!("{}", data.iter().map(|b| format!("{b:02x}")).collect::<String>());
        }
        Command::XuSet { device, unit, selector, hex } => {
            UvcDevice::open(device)?.xu_set(unit, selector, &parse_hex(&hex)?)?;
        }
        Command::VendorControls { device } => {
            let (family, layout, units) = camera_for(&device)?;
            println!("layout {} (vendor={:?} xu1={:?} xu2={:?})", layout.name, layout.vendor, layout.xu1, layout.xu2);
            for c in camera::controls(family) {
                let state = match camera::advertised(c, &layout, &units) {
                    Some(true) => "yes",
                    Some(false) => "no ",
                    None => "?  ",
                };
                let access = match (c.access.readable(), c.access.writable()) {
                    (true, true) => "rw",
                    (true, false) => "r",
                    _ => "w",
                };
                let len = c.len.map(|l| l.to_string()).unwrap_or_else(|| "?".into());
                println!(
                    "{:<28} advertised={} {:<2} {:?}/{:<3} len={:<3} {}",
                    c.name, state, access, c.unit, c.selector, len, c.description
                );
            }
        }
        Command::VendorGet { device, name } => {
            let (family, layout, units) = camera_for(&device)?;
            let (control, unit) = control_for(family, &layout, &units, &name)?;
            if !control.access.readable() {
                return Err(format!("{name} is write-only").into());
            }
            let data = UvcDevice::open(&device)?.xu_get(unit, control.selector)?;
            println!("{}", control.format_value(&data));
        }
        Command::VendorSet { device, name, value } => {
            let (family, layout, units) = camera_for(&device)?;
            let (control, unit) = control_for(family, &layout, &units, &name)?;
            if !control.access.writable() {
                return Err(format!("{name} is read-only").into());
            }
            let uvc = UvcDevice::open(&device)?;
            let len = match control.len {
                Some(len) => len as usize,
                None => uvc.xu_len(unit, control.selector)?,
            };
            uvc.xu_set(unit, control.selector, &control.parse_value(&value, len)?)?;
        }
        Command::Settings { action } => settings_command(action)?,
        Command::Info { device } => info_command(&device)?,
        Command::VendorDump { device } => {
            let (family, layout, units) = camera_for(&device)?;
            let uvc = UvcDevice::open(&device)?;
            for xu in &units {
                let role = [camera::Unit::Vendor, camera::Unit::Xu1, camera::Unit::Xu2]
                    .into_iter()
                    .find(|u| layout.unit_id(*u) == Some(xu.unit_id));
                println!("unit {} {} ({})", xu.unit_id, xu.guid, role.map(|r| format!("{r:?}")).unwrap_or("not used by Elgato Studio".into()));
                for &selector in &xu.selectors {
                    let control = role
                        .and_then(|r| camera::controls(family).iter().find(|c| c.unit == r && c.selector == selector));
                    let name = control.map(|c| c.name).unwrap_or("-");
                    if role.is_some_and(|r| camera::is_unsafe_selector(family, r, selector)) {
                        println!("  {selector:>3} {name:<26} skipped (firmware or reboot)");
                        continue;
                    }
                    println!("  {selector:>3} {name:<26} {}", dump_selector(&uvc, xu.unit_id, selector, control));
                }
            }
        }
    }
    Ok(())
}

fn info_command(device: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    use elgato_devices::controls::{Camera, ControlKey, Kind, LedField};
    use elgato_devices::uvc::UvcDevice;
    use elgato_devices::webcam;

    let camera = Camera::for_node(device)?;
    let product = camera.device.product();
    println!("{}  ({:04x}:{:04x})", camera.name(), camera.device.vendor_id, camera.device.product_id);
    if let Some(serial) = &camera.device.serial {
        println!("serial        {serial}");
    }
    let code_name = product.and_then(|p| p.code_name);
    if let (Some(product), Ok((family, layout, _units))) = (product, camera_for(device)) {
        let uvc = UvcDevice::open(device)?;
        println!("layout        {}", layout.name);
        if family == Family::ElgatoWebcam {
            if let Some(xu2) = layout.xu2 {
                if let Ok(features) = uvc.xu_get(xu2, webcam::SEL_FEATURES) {
                    if let Some((major, minor, build)) = webcam::firmware_version(&features) {
                        println!("firmware      {major}.{minor}.{build}");
                    }
                }
                if let Ok(modes) = uvc.xu_get(xu2, webcam::SEL_VIDEO_MODES) {
                    match webcam::closest_video_mode(code_name, &modes) {
                        Some((mode, usb3, 0)) => println!(
                            "video mode    {} (USB {})",
                            webcam::VIDEO_MODES[mode],
                            if usb3 { 3 } else { 2 }
                        ),
                        Some((mode, usb3, diff)) => println!(
                            "video mode    closest to {} (USB {}), {diff} byte(s) differ",
                            webcam::VIDEO_MODES[mode],
                            if usb3 { 3 } else { 2 }
                        ),
                        None => println!("video mode    unknown for {}", product.name),
                    }
                }
            }
        }
    }
    for control in camera.controls()? {
        if let ControlKey::Led { field, .. } = control.key {
            match (field, &control.kind) {
                (LedField::Mode, Kind::Menu(items)) => {
                    let label = items.iter().find(|i| i64::from(i.index) == control.value).map(|i| i.label.as_str());
                    println!("LED           {}", label.unwrap_or("?"));
                }
                (LedField::Brightness, _) => println!("LED brightness {}%", control.value),
                _ => {}
            }
        }
    }
    Ok(())
}

fn settings_command(action: SettingsAction) -> Result<(), Box<dyn std::error::Error>> {
    use elgato_devices::controls::Camera;
    use elgato_devices::settings::{self, Settings};

    let (SettingsAction::Show { device, file } | SettingsAction::Save { device, file } | SettingsAction::Restore { device, file }) =
        &action;
    let camera = Camera::for_node(device)?;
    let path = match file {
        Some(path) => path.clone(),
        None => settings::settings_path(&camera.settings_id()).ok_or("no configuration directory ($HOME is not set)")?,
    };
    match action {
        SettingsAction::Show { .. } => {
            println!("{}", path.display());
            match settings::load(&path)? {
                None => println!("no saved settings"),
                Some(saved) => {
                    let controls = camera.controls()?;
                    for (key, value) in &saved.values {
                        let control = controls.iter().find(|c| &settings::key_id(&c.key) == key);
                        let label = control.map(|c| c.label.as_str()).unwrap_or("(not on this camera)");
                        let now = control.map(|c| format!(" (now {})", c.value)).unwrap_or_default();
                        println!("{key:<18} {label:<32} {value}{now}");
                    }
                }
            }
        }
        SettingsAction::Save { .. } => {
            let saved = Settings::capture(camera.name(), &camera.controls()?);
            settings::save(&path, &saved)?;
            println!("saved {} value(s) to {}", saved.values.len(), path.display());
        }
        SettingsAction::Restore { .. } => {
            let saved = settings::load(&path)?.ok_or_else(|| format!("no saved settings at {}", path.display()))?;
            let report = settings::apply(&saved, || camera.controls(), |k, v| camera.set(k, v))?;
            println!("{}", report.summary());
            for label in &report.skipped {
                println!("  skipped: {label}");
            }
            for (label, err) in &report.failed {
                println!("  failed: {label}: {err}");
            }
        }
    }
    Ok(())
}

/// Reads one selector with every GET request, as `info=.. len=.. cur=.. …`.
fn dump_selector(uvc: &elgato_devices::uvc::UvcDevice, unit: u8, selector: u8, control: Option<&ControlDef>) -> String {
    use elgato_devices::uvc::Request;
    let mut out = Vec::new();
    let mut info = [0u8; 1];
    match uvc.xu_query(unit, selector, Request::GetInfo, &mut info) {
        Ok(()) => {
            // GET_INFO bits (UVC 1.5, 4.1.2): D0 get, D1 set, D2 disabled by an
            // automatic mode, D3 autoupdate, D4 asynchronous.
            let flags: Vec<&str> = ["get", "set", "auto-disabled", "autoupdate", "async"]
                .iter()
                .enumerate()
                .filter(|(bit, _)| info[0] & (1 << bit) != 0)
                .map(|(_, name)| *name)
                .collect();
            out.push(format!("info={:#04x}[{}]", info[0], flags.join(",")));
        }
        Err(e) => out.push(format!("info=error({e})")),
    }
    let len = match uvc.xu_len(unit, selector) {
        Ok(len) => len,
        Err(e) => {
            out.push(format!("len=error({e})"));
            return out.join(" ");
        }
    };
    out.push(format!("len={len}"));
    for (label, request) in [("cur", Request::GetCur), ("min", Request::GetMin), ("max", Request::GetMax), ("def", Request::GetDef), ("res", Request::GetRes)] {
        let mut data = vec![0u8; len];
        match uvc.xu_query(unit, selector, request, &mut data) {
            Ok(()) => out.push(format!(
                "{label}={}",
                control.map(|c| c.format_value(&data)).unwrap_or_else(|| camera::format_value(&data))
            )),
            Err(_) => out.push(format!("{label}=-")),
        }
    }
    out.join(" ")
}

/// Finds the Elgato camera behind a `/dev/videoN` node: its family, the unit
/// layout its descriptors confirm, and its extension units.
fn camera_for(device: &std::path::Path) -> Result<(Family, UnitLayout, Vec<ExtensionUnit>), String> {
    let devices = elgato_devices().map_err(|e| e.to_string())?;
    let usb: &UsbDevice = devices
        .iter()
        .find(|d| d.video_nodes.iter().any(|v| v == device))
        .ok_or_else(|| format!("{} is not the video node of a connected Elgato device", device.display()))?;
    let product = usb.product().ok_or_else(|| format!("unknown product {:04x}:{:04x}", usb.vendor_id, usb.product_id))?;
    let layout = camera::resolve_layout(product.family, product.code_name, &usb.extension_units)
        .ok_or_else(|| format!("{}: no known extension-unit layout matches its descriptors", product.name))?;
    Ok((product.family, layout, usb.extension_units.clone()))
}

fn control_for(
    family: Family,
    layout: &UnitLayout,
    units: &[ExtensionUnit],
    name: &str,
) -> Result<(&'static ControlDef, u8), String> {
    let control = camera::find_control(family, name).ok_or_else(|| format!("unknown control {name:?}; see vendor-controls"))?;
    let unit = layout.unit_id(control.unit).ok_or_else(|| format!("{name}: unit {:?} not present", control.unit))?;
    if camera::advertised(control, layout, units) == Some(false) {
        return Err(format!(
            "{name}: this camera does not advertise selector {} on unit {unit}, so the driver will refuse it",
            control.selector
        ));
    }
    Ok((control, unit))
}

fn parse_id(text: &str) -> Result<u32, std::num::ParseIntError> {
    match text.strip_prefix("0x") {
        Some(hex) => u32::from_str_radix(hex, 16),
        None => text.parse(),
    }
}

fn parse_hex(text: &str) -> Result<Vec<u8>, String> {
    let text: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if text.len() % 2 != 0 {
        return Err(format!("odd number of hex digits in {text:?}"));
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).map_err(|e| format!("{text:?}: {e}")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ids_and_hex() {
        assert_eq!(parse_id("0x009a0901").unwrap(), 0x009a0901);
        assert_eq!(parse_id("10094849").unwrap(), 10094849);
        assert_eq!(parse_hex("01 ff 00").unwrap(), vec![1, 0xff, 0]);
        assert!(parse_hex("abc").is_err());
    }
}
