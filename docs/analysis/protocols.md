# Elgato device protocols (from EGAVDeviceSupport 1.1.3.3417)

Recovered by decompiling the x86_64 slice of `EGAVDeviceSupport.framework`
(SHA-256 of the slice `86dc0febca816cd987f3d62680dfa5f0dbca4a701229943bc258783410bcb68a`)
with Ghidra 12.2 through REA `decompile_all` (6,032 functions, REA evidence
`ev_af25601e6824d792d28b7a047f2f05fbaf33d8e9785427d52644680cab134491`).
The library keeps its C++ symbols and log strings, so names below are the
vendor's own (for example `UVC_CONTROL_XU1::AE_LOCK_CONTROL`).

Labels: **observed** = read in the decompiled code or shipped data;
**inferred** = deduced, not yet checked on hardware; **unknown** = open.
Only the Facecam 4K section below has been checked against a real device.

## Product table (observed)

Source: `ElgatoDeviceCapabilities.json`, shipped in the framework's
`Resources`, and `EGAV_ElgatoDeviceTypeFromDeviceID`. USB vendor `0x0FD9`
unless noted; "code name" is the JSON template name.

| PID | Product | Code name | Device type | Driver class (inferred from names) |
|---|---|---|---|---|
| `0x0077` / `0x0078` | Facecam (USB 2.0 / USB 3) | – | 10 | `CFacecamSupport` |
| `0x0087` / `0x0079` | Facecam Pro (USB 2.0 / USB 3) | – | 11 | `CFacecamProSupport` |
| `0x0081` | Facecam Neo | – | 21 | `CElgatoWebcamBaseSupport` |
| `0x0093` / `0x0094` | Facecam MK.2 (USB 2.0 / USB 3) | `tipo` | 20 | `CElgatoWebcamBaseSupport` |
| `0x00d6` / `0x00d7` | Facecam MK.2 Rev.2 | `tipo2` | 25 | `CElgatoWebcamBaseSupport` |
| `0x0091` / `0x0092` | Facecam 4K (USB 2.0 / USB 3) | `capra` | 23 | `CElgatoWebcamBaseSupport` |
| `0x0061` / `0x0062` | Cam Link | – | 4 | – |
| `0x0066` / `0x0067` | Cam Link 4K | – | 5 | `CCamLinkSupport` |
| `0x007b` / `0x0085` | Cam Link 4K | – | 12 | `CCamLinkSupport` |
| `0x00a1` / `0x00a2` | Cam Link 4K (rev. 3) | `cam-link-4k-rev3` | 22 | `CCamLinkSupport` |
| `0x00f4` / `0x00f5` | Cam Link 4K MK.2 (rev. 4) | `cam-link-4k-rev4` | 31 | `CCamLinkSupportUB700E` (Realtek) |
| `0x006a` / `0x006b` | Game Capture HD60 S+ | – | 8 | – |
| `0x0082` / `0x0083` / `0x008a` / `0x008b` | Game Capture HD60 X (Rev.2) | – | 13 | – |
| `0x008c` / `0x008d` | Game Capture Neo | `gc-neo` | 17 | – |
| `0x009b` / `0x009c` / `0x009d` | Game Capture 4K X | `gc-4k-x*` | 18 | – |
| `0x00ae` / `0x00af` / `0x00db` / `0x00dc` | Game Capture 4K S | – | 24 | – |
| PCI `0x1CFA:0x0007…0x0012` | 4K60 Pro, 4K60 Pro MK.2, Cam Link Pro, 4K Pro | – | – | `CCamLinkSupportPCI` |

The Prompter is a separate family, keyed on the **DisplayLink** vendor ID
(`PrompterDeviceSupport::gSupportedPrompters`, observed):

| VID:PID | Product | Screen |
|---|---|---|
| `0x17E9:0xFF1A` | Elgato Prompter | 1024 × 600 |
| `0x17E9:0xFF20` | Elgato Prompter XL | 1920 × 1080 |

## Cameras: UVC extension units

The camera classes call one interface with a *unit type* and a selector:
`Set(unitType, selector, data, length)` / `Get(unitType, selector)`. Unit
types (observed): `0x1020201` camera terminal, `0x1050000` processing unit,
`0x1060000` vendor unit, `0x2060000` **XU1**, `0x2070000` **XU2**.

### Unit IDs per model (observed, `UVCUnitMapping<…>::UnitIDFromType`)

| Mapping | Products | Camera terminal | Processing unit | Vendor unit | XU1 | XU2 |
|---|---|---|---|---|---|---|
| `FacecamUVCUnitMapping` | Facecam | 1 | 2 | 3 | – | – |
| `FacecamProUVCUnitMapping` | Facecam Pro | 1 | 5 | 10 | 10 | 10 |
| `UVCUnitIDMK2AndNeo` | Facecam MK.2, Neo | 1 | 3 | 6 | 7 | 8 |
| `UVCUnitIDCapraVersion1` | Facecam 4K | 1 | 4 | – | 5 | 6 |
| `UVCUnitIDCapraVersion2` | Facecam 4K | 1 | 4 | – | 6 | 7 |

`CameraDeviceElgatoWebcam::Open` tries a mapping and falls back on failure
(observed); which Facecam 4K firmware uses which is unknown. The port picks
the mapping whose XU1 and XU2 IDs both appear as extension units in the
device's USB descriptors (design choice).

### Checked on hardware: Facecam 4K (`0fd9:0092`), Linux

Extension units read from the device's descriptors by `elgatoctl list`:

| Unit | GUID | Advertised selectors |
|---|---|---|
| 6 | `{23E49ED0-1178-4F31-AE52-D2FB8A8D3001}` | 1, 2, 3, 6, 7, 8, 9, 10, 11, 17, 21, 24 |
| 7 | `{2C49D16A-32B8-4485-3EA8-643A15236002}` | 1–7, 9, 11, 12, 13, 20–29 |
| 8 | `{D800B323-6777-48C6-B600-C4D9AB5C9003}` | none |

This confirms the `UVCUnitIDCapraVersion2` layout (XU1 = 6, XU2 = 7) and
settles which GUID is which: **XU1 = `kExtensionGuid2`** (`…3001`) and
**XU2 = `kExtensionGuid3`** (`2C49D16A…`). Unit 8's GUID does not appear in
Elgato's library. The camera advertises fewer XU1 selectors than the code
knows (no AE/AWB/AF locks, vibrancy, tint, noise reduction or digital window
on XU1), and some the tables do not name (XU1 17; XU2 5, 12, 25–28). Linux's
`uvcvideo` refuses a selector whose `bmControls` bit is clear, so the port
checks the descriptors before a query.

Values read with `elgatoctl vendor-dump` (GET_INFO / LEN / CUR / MIN / MAX /
DEF) on the same camera:

| Unit/sel. | Name | Len | Observed | Reading |
|---|---|---|---|---|
| XU1/1 | `CAMERA_STATUS` | 13 | all zero | unknown layout |
| XU1/2 | `AE_METERING_CONTROL` | 1 | 0, range 0–2 | three metering modes |
| XU1/3 | `AE_SPEED_CONTROL` | 2 | fixed 90 | not adjustable on this model |
| XU1/6, 7, 8, 11 | AE current/target, gain, exposure value | 4 | 0 | likely only live while streaming (unknown) |
| XU1/9 | `GAIN_LIMIT_CONTROL` | 4 | fixed 10485760 (`0xA00000`) | not adjustable |
| XU1/10 | `EXPOSURE_TIME_ABSOLUTE_CONTROL` | 4 | 156, range 1–1000; GET_INFO `0x0f` (disabled in auto mode, autoupdate) | same values as V4L2 *Exposure Time, Absolute* |
| XU1/17 | not named in Elgato's code | 4 | fixed 4700 | unknown (a colour temperature?) |
| XU1/21 | `HDR_CONTROL` | 1 | range 0–0 | HDR not available |
| XU1/24 | pan/tilt | 8 | two `i32`: ±5184000 / ±2916000, step 3600 | same values as V4L2 *Pan/Tilt, Absolute* |
| XU2/1 | `FEATURES_CONTROL` | 100 | get-only; starts `02 1a 00 00 e9 07 05 1a` and embeds the serial number | layout unknown (`e9 07 05 1a` reads as 2025-05-26) |
| XU2/2 | `VIDEOMODES_CONTROL` | 65 | `30 06 06 00 06 06 00 0e 0e 00 0e 0c 00 0c 08 …` | `VideoCodecSettingsV2` size; layout unknown |
| XU2/3 | `NOISE_REDUCTION_2D_CONTROL` | 1 | 0, range 0–100 | a level, not on/off; **write checked**: `SET_CUR` 100 read back as 100, then restored to 0 |
| XU2/4 | `LED_CONTROL` | 10 | fixed `30 00 03 00 00 ff 00 00 00 00` | layout unknown |
| XU2/5 | not named | 25 | starts `0x30` | unknown |
| XU2/6, 7 | profile load / save | 1 | set-only, range 0–1 | – |
| XU2/9 | profile clear | 1 | range 0–1 | – |
| XU2/11 | `USB_TRANSFER_MODE_CONTROL` | 1 | 0, range 0–0, default 1 | not adjustable |
| XU2/12 | not named | 1 | 0, range 0–2 | unknown three-state setting |
| XU2/13 | `UVC_INDEX` | 34 | `00 03 00 03 00 00 00 33 00 01 …` | unknown |
| XU2/20 | `NOISE_REDUCTION_3D_CONTROL` | 1 | 50, range 0–100 | a level |
| XU2/25 | not named | 4 | fixed 3145728 (`0x300000`) | unknown |
| XU2/26 | not named | 33 | NUL then ASCII | **the serial number** (matches the USB serial) |
| XU2/27, 28 | not named | 4 | 0 | unknown |
| XU2/29 | `BINNING_CONTROL` | 2 | 6, range 0–14 | meaning on this model unknown |

Standard V4L2 controls on this camera: brightness −9…9 (2), contrast 0–200
(110), saturation 0–200 (140), auto white balance, gain 0–160, power-line
frequency 0–2 (2), white-balance temperature 2400–10000 step 100 (4500),
sharpness 0–200 (100), backlight compensation 0–1, auto exposure 0–3 (3),
exposure time 1–1000 (156), pan ±5184000 and tilt ±2916000 step 3600, zoom
100–400. So brightness, colour, exposure and digital pan/tilt/zoom need no
vendor protocol on Linux; the extension units add noise-reduction levels,
metering, profiles, video modes and the rest.

The library also defines three GUIDs, `kExtensionGuid`
`{23E49ED0-1178-4f31-AE52-D2FB8A8D3B48}`, `kExtensionGuid2`
`{23E49ED0-1178-4f31-AE52-D2FB8A8D3001}` and `kExtensionGuid3`
`{2C49D16A-32B8-4485-3EA8-643A15236002}`, but the macOS code never uses them:
it addresses units by ID. Which GUID is XU1 or XU2 is unknown (probably used
by the Windows build).

### XU1 controls (Facecam MK.2, Neo, 4K, MK.2 Rev.2; observed)

| Sel. | Name | Bytes | Access |
|---|---|---|---|
| 1 | `CAMERA_STATUS` | ? | get |
| 2 | `AE_METERING_CONTROL` | 1 | get/set |
| 3 | `AE_SPEED_CONTROL` | 2 | get/set |
| 4 | `AE_LOCK_CONTROL` | 1 | get/set |
| 5 | `AE_LOCK_DELAY_CONTROL` | 2 | get/set |
| 6 | `AE_CURRENT_VALUE` | ? | get |
| 7 | `AE_TARGET_VALUE` | ? | get |
| 8 | `GAIN_VALUE` | ? | get |
| 9 | `GAIN_LIMIT_CONTROL` | 4 | get/set |
| 10 | `EXPOSURE_TIME_ABSOLUTE_CONTROL` | 4 | get/set |
| 11 | `EXPOSURE_TIME_ABSOLUTE_VALUE` | ? | get |
| 12 | `EXPOSURE_PRIORITY_CONTROL` | 4 | get/set |
| 13 | `FOCUS_VALUE` | ? | get |
| 14 | `VIBRANCY_CONTROL` | 2 | get/set |
| 15 | `AWB_LOCK_CONTROL` | 1 | get/set |
| 16 | `AWB_LOCK_DELAY_CONTROL` | 2 | get/set |
| 18 | `TINT_CONTROL` | 2 | get/set |
| 21 | `HDR_CONTROL` | 1 | get/set |
| 22 | `NOISE_REDUCTION_CONTROL` | 1 | get/set |
| 23 | `DIGITAL_WINDOW_CONTROL` | 12 | get/set |
| 24 | pan/tilt (`GetPanTilt`) | ? | get |
| 25 | `AF_METERING_CONTROL` | 1 | set |
| 26 | `AF_LOCK_CONTROL` | 1 | set |
| 27 | `AF_LOCK_DELAY_CONTROL` | 2 | set |
| 30 | `ONE_TIME_AUTO` | 4 | set |

"?" means the getter takes the length from the device; the port reads it
with `GET_LEN`.

### XU2 controls (same products; observed)

| Sel. | Name | Bytes | Access |
|---|---|---|---|
| 1 | `FEATURES_CONTROL` | ? | get |
| 2 | `VIDEOMODES_CONTROL` | 0x41 (V2) / 0x81 (V3) | get/set |
| 3 | `NOISE_REDUCTION_2D_CONTROL` | 1 | get/set |
| 4 | `LED_CONTROL` | 10 | get/set |
| 6 | `USER_PROFILE_LOAD` | 1 | set |
| 7 | `USER_PROFILE_SAVE` | 1 | set |
| 9 | `USER_PROFILE_CLEAR` | 1 | set |
| 10 | `MUTE_CONTROL` | 1 | get/set |
| 11 | `USB_TRANSFER_MODE_CONTROL` | 1 | get/set |
| 13 | `UVC_INDEX` | ? | set |
| 14 | `POWER_LINE_FREQUENCY_CONTROL` | 1 | get/set |
| 15 | `POWER_LINE_FREQUENCY_MODE_CONTROL` | 1 | get/set |
| 16 | `REBOOT` | 1 | set |
| 20 | `NOISE_REDUCTION_3D_CONTROL` | 1 | set |
| 21–24 | firmware upload (`UploadData`: 0x220-byte blocks on 21) | – | – |
| 29 | `BINNING_CONTROL` | 2 | get/set |

Firmware upload (21–24) and `REBOOT` are deliberately not exposed by the
port: a mistake there can leave a camera unusable.

### Structured XU2 payloads (Facecam MK.2 / Neo / 4K / MK.2 Rev.2)

Decoded from `CameraDeviceElgatoWebcam` (observed in code unless noted);
implemented in `crates/elgato-devices/src/webcam.rs`.

**`FEATURES_CONTROL` (XU2/1, 100 bytes, read-only).** Bytes 0 and 1 are
the firmware's major and minor version and bytes 2–3 its build
(`MakeFirmwareVersionThreeUshorts`); `CAMERA_FEATURES` also copies bytes
13–16, 17 and 32 (meaning unknown). The Facecam 4K checked reports
`02 1a 00 00`, firmware **2.26.0**; Elgato Studio's capabilities file
promotes an update to 2.49.0 for that model. The block also embeds the
serial number. Facecam 4K: `Open` reopens the camera with the other
`CapraVersion` unit layout depending on the firmware version.

**`UVC_INDEX` (XU2/13, 34 bytes, write).** Selects what the next read of
another selector returns: bytes 0–1 name the selector, later bytes its
argument. Elgato writes it before reading the LED (`04 00`, the LED slot in
byte 7) and before reading the video modes.

**`LED_CONTROL` (XU2/4, 10 bytes).** `ff 00`, slot (2 = idle, 3 =
streaming), `00 00`, brightness 0–255, then zeros. `ApplyLEDControl` writes
the streaming slot, then the idle slot: off = 0/0, on while streaming =
brightness/0, always on = brightness/brightness. Reading a slot: write
`UVC_INDEX`, then read `LED_CONTROL`. Supported (`SupportsLEDControl`:
camera types 4–6) on the **Facecam 4K** and the **Facecam MK.2 Rev.2**.
The Facecam 4K's read-back `30 00 03 00 00 ff …` is the streaming slot at
full brightness.

**`VIDEOMODES_CONTROL` (XU2/2, 65 bytes).** `0x30`, then 40 bytes, then
zeros. Elgato does not decode the 40 bytes: it compares them with
per-model tables (`kCapraVideoModeMap`, `kTipoVideoModeMap`), one per
`CAMERA_VIDEO_MODE` and USB generation: Standard, Video conferencing,
Vertical, Nintendo Switch 2, Video production, All. Each table looks like
13 groups of three bytes, one per resolution, holding bit masks (`0x0e`,
`0x0c`, `0x08`…) (inferred); Vertical repeats the groups for portrait
sizes. `SetVideoMode` writes `0x30` and the chosen table. The Facecam 4K
checked is closest to Standard (USB 3), differing in 4 bytes: its first two
groups read `06 06` where the table has `0e 0e` (one bit clear; possibly
firmware-dependent, unknown). The tables are in `webcam.rs`; the port only
reads the mode for now (`elgatoctl info`).

**`DIGITAL_WINDOW_CONTROL` (Facecam Pro vendor/16, XU1/23; 12 bytes).**
Four `u16` from `EGAVDevicePropertyDigitalWindow::GetViewRegion` (the
visible region; field order inferred), then four zero bytes. Not advertised
by the Facecam 4K, whose standard V4L2 zoom, pan and tilt do the same.

### Vendor unit, Facecam (original; observed)

| Sel. | Name (`XU_SELECTOR::…`) | Bytes |
|---|---|---|
| 8 | `EXPOSURE_METERING` | 1 (0 manual, 1 centre-weighted, 2 average) |
| 18 | `NOISE_REDUCTION` | 1 |
| 19 | `SERVICE_MODE` | 1 |
| 20 | `EXPOSURE_TIME` | 4 |
| 21 | `AUTO_EXPOSURE_SPEED` | 2 |
| 22 | shutter speed | 2 (get) |
| 23 | ISO | 2 (get) |
| 24 | white-balance colour temperature | 2 (get) |
| 25 | `AUTO_EXPOSURE_LOCK` | 1 |

The original Facecam also has a HID protocol (`CFacecamSupport::WriteHIDAndWaitForResponse`)
for profiles, LED and firmware, with tags such as `USER_PROFILE_SET`,
`LED_CONTROL`, `TRANSFER_MODE`, `EXPOSURE_PRIORITY_GET/SET`,
`CX3_FW_DOWNLOAD_START`. Report layout: not yet recovered.

### Vendor unit, Facecam Pro (observed)

| Sel. | Function | Bytes |
|---|---|---|
| 1 | service mode | var. |
| 2 | exposure metering (0 average, 1 centre, 2 spot) | 1 |
| 3 | device info | var. (get) |
| 4 | touch-to-exposure position | var. |
| 5 | touch-to-focus position | var. |
| 6 | focus metering | 1 |
| 8 | encoder bitrate | 4 |
| 9 | LED brightness | 1 |
| 10 | exposure compensation | 1 |
| 12 | load defaults | 1 (set) |
| 13 | USB power specification | 2 (get) |
| 15 | exposure time | 4 |
| 16 | digital window | 12 |

## Prompter (observed, with an open problem)

* USB identity: DisplayLink device `17E9:FF1A` / `17E9:FF20` (table above).
* HID (`PrompterHidTransport`): firmware version (report IDs `0x04`, `0x07`,
  `0x05` for firmware types 0–2, `GetFirmwareVersionReportId`), serial number,
  firmware update in pages and chunks over output reports.
* **Brightness, contrast, flip, rotation and power** go through
  `MonitorControl`, which calls the *DisplayLink Manager* driver over XPC
  (`XPCService::GetDriver()`, `DisplayLinkConnectorV1/V2`). The Prompter's own
  protocol for these is inside DisplayLink's closed software.
* On Linux (unknown, to test): with USB-C DisplayPort Alt Mode
  (`IsPrompterConnectedViaDPAltMode`), standard DDC/CI (`ddcutil`, VCP `0x10`
  brightness, `0x12` contrast) may work. Through DisplayLink on Linux
  (`evdi`), no equivalent API is known; recovering it needs a USB capture of
  the macOS or Windows app changing brightness.

## Cam Link 4K MK.2 (UB700E, Realtek): next step

`CCamLinkSupportUB700E` drives EDID, HDR tone mapping, colour range, picture
settings and audio through `libRTICE_SDK` (`AT_*` functions) and
`libRTK_IO` (`rtk_setUVCExtension`, `rtk_sendATCommand`), i.e. AT commands
carried in a UVC extension unit. The command framing is in `libRTK_IO` and
has not been decompiled yet.
