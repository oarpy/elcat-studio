<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/svg/elcat-horizontal-color-dark.svg">
    <img src="assets/logo/svg/elcat-horizontal-color.svg" alt="elcat studio" width="420">
  </picture>
</p>

# Elcat Studio

A Linux port, in Rust, of the device and Prompter features of Elgato Studio
(macOS app, version 2.0.0). Not affiliated with Elgato or Corsair.

The port is built from a static analysis of the macOS app; see
[docs/analysis](docs/analysis). It has been tried with a Facecam 4K
(listing, vendor controls, preview, saving and restoring settings); the
other cameras and the Prompter hardware have not been tested.

## Crates

| Crate | What it does |
|---|---|
| `elgato-devices` | Finds Elgato devices in sysfs (including the Prompter, which enumerates as a DisplayLink device), parses USB descriptors for UVC extension units, reads and writes standard V4L2 controls and vendor controls, and knows the product table and the per-model extension-unit layouts recovered from the app |
| `elgatoctl` | Command-line tool on top of `elgato-devices` |
| `elcat-studio` | GTK 4 app: camera preview, controls (standard and Elgato), recording, and the Prompter; with a demo mode |
| `prompter-host` | Library and tool running the Prompter editor and renderer web apps from your own copy of Elgato Studio in WebKitGTK |

## Build

Requires Rust 1.82+ (1.92+ for `elcat-studio`). The graphical crates need
development files:

* `elcat-studio`: GTK 4.14+, GStreamer 1.24+ and WebKitGTK 6.0
  (`libgtk-4-dev`, `libgstreamer1.0-dev`, `libgstreamer-plugins-base1.0-dev`,
  `libwebkitgtk-6.0-dev`), plus `gstreamer1.0-plugins-good` at run time for
  `v4l2src`.
* `prompter-host`: GTK 4.14+ and WebKitGTK 6.0 (`libwebkitgtk-6.0-dev`).

On Arch-based systems: `gtk4`, `gstreamer`, `gst-plugins-base`,
`gst-plugins-good`, `webkitgtk-6.0`.

Only the command-line tool: `cargo build --release -p elgatoctl`.

## Install

On Arch and derivatives (CachyOS, EndeavourOS…):

```sh
cd packaging/arch && makepkg -si
```

Elsewhere:

```sh
make && sudo make install                        # into /usr/local, udev rule in /etc/udev/rules.d
make install PREFIX=$HOME/.local INSTALL_UDEV=0  # per user, without the udev rule
```

Both install `elcat-studio`, `elgatoctl` and `prompter-host`, a menu entry
with its icon, and a udev rule that gives the logged-in user access to
Elgato video and HID devices (`sudo udevadm control --reload` and replug
the device once after installing it).

```sh
cargo build --release
cargo test
```

## Use

```sh
elcat-studio                                     # preview and controls of connected cameras
elcat-studio --demo                              # also a demo camera, no hardware needed

elgatoctl settings save /dev/video0              # store the camera's current values
elgatoctl settings restore /dev/video0           # apply them again
elgatoctl settings show /dev/video0              # where they are stored, and what they hold
elgatoctl info /dev/video0                       # firmware, video mode, LED

elgatoctl list                                   # devices, video/HID nodes, extension units
elgatoctl controls /dev/video0                   # standard UVC controls
elgatoctl vendor-controls /dev/video0            # Elgato vendor controls for this camera
elgatoctl vendor-get /dev/video0 ae-lock
elgatoctl vendor-set /dev/video0 ae-lock 1

prompter-host --app "/path/to/Elgato Studio.app" --mode editor --markdown script.md
prompter-host --app "/path/to/Elgato Studio.app" --mode renderer --markdown script.md
```

Access to `/dev/video*` needs the `video` group (or a udev rule).

`--page prompter` and `--section image|exposure|elgato|recording` open the
app on a given page; `--screenshot out.png` saves the window three seconds
after start and quits.

### Look

The window follows the look of Mixtap3's settings: a sidebar with the
device, the camera sections and the Prompter, and settings grouped in cards.
Colours come from `~/.cache/quickshell/colorscheme.json` when Mixtap3 (or
anything else writing that file) has saved a scheme, and change live with it;
without it the app uses Mixtap3's dark background with the logo's mandarin
(#FF7A1A) as accent. The font is Geist when it is
installed. The styles are in `crates/elcat-studio/src/style.css`.

### Logo

The logo and the app icon are in [`assets/logo`](assets/logo), with a usage
guide ([`GUIA-DE-USO.md`](assets/logo/GUIA-DE-USO.md)): `color` versions for
light backgrounds, `color-dark` for dark ones, and a simplified `small`
symbol for sizes under 32 px. `make install` installs the icon (scalable,
plus the small version at 16, 24 and 32 px) from `packaging/linux/icons`;
a debug build run from the source tree finds it there too.

### Recording

The record button saves the camera's video, at the resolution the camera
delivers, as H.264 in fragmented MP4 (still playable if the app stops
abruptly) to `~/Videos/Elcat Studio` or the folder chosen in the folder
menu. The encoder is picked from what GStreamer offers: VA-API or NVENC
first, then x264 (`gst-plugins-ugly`) or OpenH264 (`gst-plugins-bad`).
Video only for now: no audio track.

### Prompter

The Prompter page keeps a library of Markdown scripts in
`~/.local/share/elcat-studio/scripts`, edits them in Elgato's own script
editor, and presents them with Elgato's teleprompter renderer in a window or
full screen on any display (the Elgato Prompter shows up as one). Speed,
text size and mirroring are remembered. In the presentation: Space plays or
pauses, Home goes back to the start, Up/Down change the speed, Page Up/Down
jump between paragraphs, Escape closes it.

It needs your copy of `Elgato Studio.app` (extract it from the DMG with
`7z x`); the page asks for it once. Nothing is copied into this project.
Brightness, flip and power of the Prompter hardware are not controlled yet
(see `docs/analysis/protocols.md`).

### Saved settings

UVC cameras forget their settings when unplugged, and Linux does not keep
them. `elcat-studio` saves each camera's values (keyed by USB IDs and serial
number) to `~/.config/elcat-studio/cameras/<id>.json` shortly after every
change, and applies them again when it opens the camera, including when the
camera is plugged back in while the app runs. Modes (automatic exposure,
automatic white balance…) are applied before the values they enable. "Reset
all" returns every control to the camera's defaults. `elgatoctl settings`
uses the same files, so a script can restore them without the app.

`prompter-host` does not ship Elgato's web bundles: point `--app` at the
`Elgato Studio.app` you have (for example extracted from the DMG with
`7z x`).

## Status

| Area | State |
|---|---|
| Device discovery, product table | Done; checked with a Facecam 4K |
| Standard UVC controls | Done |
| Vendor controls: Facecam MK.2 / Neo / 4K (XU1, XU2), Facecam, Facecam Pro | Selectors and lengths known; Facecam 4K layout, GUIDs and a write checked; value meanings partly known |
| LED mode and brightness (Facecam 4K, MK.2 Rev.2) | Done in the app and `elgatoctl`; not yet checked on hardware |
| Firmware version, video mode identification | `elgatoctl info`; video modes read-only |
| Graphical app: preview, standard and Elgato controls | First version; preview checked with a Facecam 4K on CachyOS |
| Recording (video, H.264 MP4) | Done; tested with the demo camera and x264 |
| Saving and restoring settings | Done (app and `elgatoctl`); checked with a Facecam 4K, including reconnecting it |
| Prompter: script library, editor, presentation | Done in `elcat-studio`; tested with Elgato Studio 2.0.0's web apps under Xvfb |
| Prompter brightness / flip | Open: done through DisplayLink's closed driver on macOS |
| Cam Link 4K MK.2 (Realtek) | Next: AT-command framing in `libRTK_IO` |
| Audio in recordings, Stream Deck server, chat, Voice Sync | Not started |

Firmware update and reboot commands are deliberately not exposed.

## License

Licensed under either of

* Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
* MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in the work by you, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms or
conditions.

Elgato, Facecam, Cam Link and Elgato Studio are trademarks of Corsair. This
project does not include or redistribute any of Elgato's software.
