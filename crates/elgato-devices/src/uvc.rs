//! UVC control access on Linux through the `uvcvideo` driver.
//!
//! * Standard controls (brightness, focus, exposure…) go through the V4L2
//!   `VIDIOC_QUERYCTRL` / `VIDIOC_G_CTRL` / `VIDIOC_S_CTRL` ioctls.
//! * Vendor controls live in UVC extension units and go through
//!   `UVCIOC_CTRL_QUERY` (`linux/uvcvideo.h`), which forwards a raw
//!   class-specific request (`GET_CUR`, `SET_CUR`, `GET_LEN`…) to the device.

use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::path::Path;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum UvcError {
    #[error("cannot open {path}: {source}")]
    Open { path: String, source: std::io::Error },
    #[error("{request} failed: {source}")]
    Ioctl { request: &'static str, source: nix::Error },
    #[error("extension unit {unit} selector {selector}: device reported length {len}, buffer has {buffer}")]
    Length { unit: u8, selector: u8, len: usize, buffer: usize },
}

/// UVC class-specific request codes (UVC 1.5, table A-8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Request {
    SetCur = 0x01,
    GetCur = 0x81,
    GetMin = 0x82,
    GetMax = 0x83,
    GetRes = 0x84,
    GetLen = 0x85,
    GetInfo = 0x86,
    GetDef = 0x87,
}

#[repr(C)]
struct UvcXuControlQuery {
    unit: u8,
    selector: u8,
    query: u8,
    size: u16,
    data: *mut u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct V4l2Control {
    id: u32,
    value: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct V4l2QueryCtrl {
    id: u32,
    kind: u32,
    name: [u8; 32],
    minimum: i32,
    maximum: i32,
    step: i32,
    default_value: i32,
    flags: u32,
    reserved: [u32; 2],
}

/// `struct v4l2_querymenu` (packed): the union holds a name or an i64.
#[repr(C, packed)]
#[derive(Clone, Copy)]
struct V4l2QueryMenu {
    id: u32,
    index: u32,
    name_or_value: [u8; 32],
    reserved: u32,
}

nix::ioctl_readwrite!(uvcioc_ctrl_query, b'u', 0x21, UvcXuControlQuery);
nix::ioctl_readwrite!(vidioc_querymenu, b'V', 37, V4l2QueryMenu);
nix::ioctl_readwrite!(vidioc_g_ctrl, b'V', 27, V4l2Control);
nix::ioctl_readwrite!(vidioc_s_ctrl, b'V', 28, V4l2Control);
nix::ioctl_readwrite!(vidioc_queryctrl, b'V', 36, V4l2QueryCtrl);

const V4L2_CTRL_FLAG_NEXT_CTRL: u32 = 0x8000_0000;
const V4L2_CTRL_FLAG_DISABLED: u32 = 0x0001;

/// `V4L2_CTRL_TYPE_*` values and `V4L2_CTRL_FLAG_*` bits used by callers.
pub mod ctrl {
    pub const TYPE_INTEGER: u32 = 1;
    pub const TYPE_BOOLEAN: u32 = 2;
    pub const TYPE_MENU: u32 = 3;
    pub const TYPE_BUTTON: u32 = 4;
    pub const TYPE_CTRL_CLASS: u32 = 6;
    pub const TYPE_INTEGER_MENU: u32 = 9;
    pub const FLAG_GRABBED: u32 = 0x0002;
    pub const FLAG_READ_ONLY: u32 = 0x0004;
    pub const FLAG_INACTIVE: u32 = 0x0010;
    pub const FLAG_WRITE_ONLY: u32 = 0x0040;
}

/// One entry of a menu control.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuItem {
    pub index: u32,
    /// The entry's name, or for integer menus its value as text.
    pub label: String,
}

/// What an extension-unit control reports about itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XuRange {
    /// `GET_INFO` bits: 1 get, 2 set, 4 disabled by an automatic mode.
    pub info: u8,
    pub len: usize,
    pub min: Option<Vec<u8>>,
    pub max: Option<Vec<u8>>,
    pub def: Option<Vec<u8>>,
    pub res: Option<Vec<u8>>,
}

/// A standard V4L2 control as reported by the driver.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ControlInfo {
    pub id: u32,
    pub name: String,
    pub kind: u32,
    pub minimum: i32,
    pub maximum: i32,
    pub step: i32,
    pub default_value: i32,
    pub flags: u32,
}

/// An open V4L2 node of a UVC device.
pub struct UvcDevice {
    file: File,
}

impl UvcDevice {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, UvcError> {
        let path = path.as_ref();
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(|source| UvcError::Open { path: path.display().to_string(), source })?;
        Ok(Self { file })
    }

    /// Sends one raw request to an extension unit. `data` is both the
    /// request payload (`SET_CUR`) and the response buffer (`GET_*`).
    pub fn xu_query(&self, unit: u8, selector: u8, request: Request, data: &mut [u8]) -> Result<(), UvcError> {
        let mut query = UvcXuControlQuery {
            unit,
            selector,
            query: request as u8,
            size: data.len() as u16,
            data: data.as_mut_ptr(),
        };
        // SAFETY: `query.data` points to `data`, valid for `size` bytes for
        // the duration of the call; the driver copies at most `size` bytes.
        unsafe { uvcioc_ctrl_query(self.file.as_raw_fd(), &mut query) }
            .map(drop)
            .map_err(|source| UvcError::Ioctl { request: "UVCIOC_CTRL_QUERY", source })
    }

    /// Length in bytes of an extension-unit control (`GET_LEN`).
    pub fn xu_len(&self, unit: u8, selector: u8) -> Result<usize, UvcError> {
        let mut len = [0u8; 2];
        self.xu_query(unit, selector, Request::GetLen, &mut len)?;
        Ok(u16::from_le_bytes(len) as usize)
    }

    /// Reads the current value of an extension-unit control, sized by `GET_LEN`.
    pub fn xu_get(&self, unit: u8, selector: u8) -> Result<Vec<u8>, UvcError> {
        let mut data = vec![0u8; self.xu_len(unit, selector)?];
        self.xu_query(unit, selector, Request::GetCur, &mut data)?;
        Ok(data)
    }

    /// Writes an extension-unit control. The payload length must equal the
    /// control's `GET_LEN`, which the device enforces.
    pub fn xu_set(&self, unit: u8, selector: u8, payload: &[u8]) -> Result<(), UvcError> {
        let len = self.xu_len(unit, selector)?;
        if len != payload.len() {
            return Err(UvcError::Length { unit, selector, len, buffer: payload.len() });
        }
        let mut data = payload.to_vec();
        self.xu_query(unit, selector, Request::SetCur, &mut data)
    }

    /// Lists the enabled standard controls.
    pub fn controls(&self) -> Result<Vec<ControlInfo>, UvcError> {
        let mut controls = Vec::new();
        let mut id = V4L2_CTRL_FLAG_NEXT_CTRL;
        loop {
            let mut q = V4l2QueryCtrl {
                id,
                kind: 0,
                name: [0; 32],
                minimum: 0,
                maximum: 0,
                step: 0,
                default_value: 0,
                flags: 0,
                reserved: [0; 2],
            };
            // SAFETY: `q` is a valid, initialised v4l2_queryctrl.
            match unsafe { vidioc_queryctrl(self.file.as_raw_fd(), &mut q) } {
                Ok(_) => {}
                Err(nix::Error::EINVAL) => break,
                Err(source) => return Err(UvcError::Ioctl { request: "VIDIOC_QUERYCTRL", source }),
            }
            if q.flags & V4L2_CTRL_FLAG_DISABLED == 0 {
                let end = q.name.iter().position(|b| *b == 0).unwrap_or(q.name.len());
                controls.push(ControlInfo {
                    id: q.id,
                    name: String::from_utf8_lossy(&q.name[..end]).into_owned(),
                    kind: q.kind,
                    minimum: q.minimum,
                    maximum: q.maximum,
                    step: q.step,
                    default_value: q.default_value,
                    flags: q.flags,
                });
            }
            id = q.id | V4L2_CTRL_FLAG_NEXT_CTRL;
        }
        Ok(controls)
    }

    /// Entries of a menu or integer-menu control, skipping indices the
    /// driver reports as invalid.
    pub fn menu(&self, control: &ControlInfo) -> Vec<MenuItem> {
        let (Ok(first), Ok(last)) = (u32::try_from(control.minimum), u32::try_from(control.maximum)) else {
            return Vec::new();
        };
        (first..=last)
            .filter_map(|index| {
                let mut q = V4l2QueryMenu { id: control.id, index, name_or_value: [0; 32], reserved: 0 };
                // SAFETY: `q` is a valid, initialised v4l2_querymenu.
                unsafe { vidioc_querymenu(self.file.as_raw_fd(), &mut q) }.ok()?;
                let bytes = q.name_or_value;
                let label = if control.kind == ctrl::TYPE_INTEGER_MENU {
                    i64::from_ne_bytes(bytes[..8].try_into().ok()?).to_string()
                } else {
                    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
                    String::from_utf8_lossy(&bytes[..end]).into_owned()
                };
                Some(MenuItem { index, label })
            })
            .collect()
    }

    /// Reads `GET_INFO`, `GET_LEN` and the `GET_MIN/MAX/DEF/RES` values of an
    /// extension-unit control; a request the device refuses gives `None`.
    pub fn xu_range(&self, unit: u8, selector: u8) -> Result<XuRange, UvcError> {
        let mut info = [0u8; 1];
        self.xu_query(unit, selector, Request::GetInfo, &mut info)?;
        let len = self.xu_len(unit, selector)?;
        let read = |request| {
            let mut data = vec![0u8; len];
            self.xu_query(unit, selector, request, &mut data).ok().map(|_| data)
        };
        Ok(XuRange {
            info: info[0],
            len,
            min: read(Request::GetMin),
            max: read(Request::GetMax),
            def: read(Request::GetDef),
            res: read(Request::GetRes),
        })
    }

    pub fn get_control(&self, id: u32) -> Result<i32, UvcError> {
        let mut c = V4l2Control { id, value: 0 };
        // SAFETY: `c` is a valid v4l2_control.
        unsafe { vidioc_g_ctrl(self.file.as_raw_fd(), &mut c) }
            .map_err(|source| UvcError::Ioctl { request: "VIDIOC_G_CTRL", source })?;
        Ok(c.value)
    }

    pub fn set_control(&self, id: u32, value: i32) -> Result<(), UvcError> {
        let mut c = V4l2Control { id, value };
        // SAFETY: `c` is a valid v4l2_control.
        unsafe { vidioc_s_ctrl(self.file.as_raw_fd(), &mut c) }
            .map(drop)
            .map_err(|source| UvcError::Ioctl { request: "VIDIOC_S_CTRL", source })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ioctl_structs_match_kernel_layout() {
        // struct uvc_xu_control_query and struct v4l2_queryctrl on 64-bit Linux.
        assert_eq!(std::mem::size_of::<UvcXuControlQuery>(), 16);
        assert_eq!(std::mem::size_of::<V4l2QueryCtrl>(), 68);
        assert_eq!(std::mem::size_of::<V4l2Control>(), 8);
        assert_eq!(std::mem::size_of::<V4l2QueryMenu>(), 44);
    }
}
