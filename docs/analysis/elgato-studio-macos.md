# Elgato Studio for macOS: what the app is made of

Analysis of `ElgatoStudio-2.0.0.2230.dmg`
(SHA-256 `7a9735e3a48ec181c704c5e8a1b163272dfd284b6e2c2ca5cbf5739874fb0095`),
done statically: nothing from the app was executed. Tools: REA 7.0.0 (CLI),
7-Zip for the DMG, `llvm-nm`/`llvm-objdump`/`strings`, and Ghidra 12.2 for
decompilation (see [protocols.md](protocols.md) for the device protocols).

Each statement is marked **observed** (read directly from the files),
**inferred** (deduced from observed facts) or **unknown**.

## Bundle

| Item | Value | |
|---|---|---|
| Bundle ID | `com.elgato.studio`, version 2.0.0 (2230) | observed |
| Minimum macOS | 15.6 | observed |
| Architectures | universal: x86_64 + arm64 | observed |
| UI | Swift / SwiftUI, AppKit, WebKit | observed (linked frameworks) |
| URL scheme | `elgato-studio://` | observed |
| Document type | `.elgatostudio` (Marketplace install file) | observed |
| Updates | Sparkle 2.8.0, feed on `gc-updates.elgato.com` | observed |

The `Info.plist` also embeds service keys (`DATA_MASTER_API_KEY`,
`DATA_MASTER_SECRET`, `SENTRY_DSN`). They are Elgato's: this port must not
copy or use them.

## Components

| Component | Role | Port strategy |
|---|---|---|
| `MacOS/Elgato Studio` (33 MB) | Swift app: UI, recording, Prompter, chat, Marketplace, Stream Deck server | Rewrite |
| `EGAVDeviceSupport.framework` 1.1.3.3417 | C/C++ device layer with a flat C API (`Camera_*`, `Prompter_*`, `EGAVDS_*`, `CaptureManager_*`, EDID, firmware). Symbols are **not stripped**: ~6,700 named C++ functions | Reimplement in Rust (`crates/elgato-devices`) |
| `libRTK_IO_x64.dylib`, `libRTICE_SDK_x64.dylib` | Realtek SDK for the Cam Link 4K MK.2 chip (code name UB700E): AT commands over a UVC extension unit, HDMI RX, EDID, HDCP, flashing. Uses Qt | Reimplement only the commands needed |
| `libusb-1.0.0.dylib` | USB access | Use libusb / `nusb` directly |
| `PrompterScriptMarkdownEditor.framework` | Web editor (React + TipTap/ProseMirror) in a WKWebView | Reuse in WebKitGTK |
| `PrompterRendering.framework` | Web teleprompter renderer (React) | Reuse in WebKitGTK |
| Lottie, Sentry, Sparkle, mParticle/Braze | Animation, crash reports, updates, telemetry | Replace or drop |

Third-party Swift packages (from `Licenses.plist`, observed): AnyCodable,
CocoaLumberjack, Foil, RNCryptor, SDWebImage, SFSafeSymbols, Semaphore,
Sparkle, braze-swift-sdk, mparticle, sentry-cocoa, streamdeck-kit-ipad,
swift-argument-parser, swift-collections, swift-log, swift-syntax.

## Features (from Swift source file names, observed)

* **Cameras** (Facecam, Facecam MK.2, Pro, Neo, 4K): exposure, focus and
  focus presets, framing presets, metering, HUD, factory reset, firmware.
* **Capture cards** (Cam Link 4K / 4K MK.2, HD60 S / S+): EDID (including
  custom EDID), HDR tone mapping, colour range, picture settings, line-in gain,
  USB pipe mode, firmware.
* **Prompter**: script library and editor, voice-follow ("Voice Sync",
  Apple `SFSpeechRecognizer` on device), chat overlay for Twitch, YouTube and
  Kick, mirror output, crosshair, paid "Virtual Prompter".
* **Recording** (AVFoundation: `AVCaptureSession`, `AVAssetWriter`, HEVC/H.264)
  and photos.
* **Stream Deck plugin server**: WebSocket JSON-RPC
  (`ElgatoJSONRPCWebsocketServer`) with actions `streamDeck.action.*`
  (`jumpToStart`, `jumpToNextParagraph`, `takeSnapshot`, `triggerAutofocus`…)
  and properties `streamDeck.property.*` (`isRecording`, `focusPreset`,
  `framePreset`, `voiceSyncStatus`…).
* **Marketplace**, account sign-in, promos (Wave Link), telemetry.

## Prompter web bridge (observed in the shipped JavaScript)

Both web apps support two hosts: WebView2 on Windows
(`window.chrome.webview.postMessage`) and WKWebView on macOS
(`window.webkit.messageHandlers.<name>.postMessage`). On Linux, WebKitGTK
offers the same `window.webkit.messageHandlers` API, so the bundles can run
unmodified once handlers named `editor` and `prompter` are registered
(inferred).

| Bundle | Handler | JS → native messages | Native → JS |
|---|---|---|---|
| Script editor | `editor` | `READY`, `CONTENT_PATCH`, `SELECTION_CHANGED`, `SCROLL_CHANGED`, `ZOOM_CHANGED`, `SHORTCUT`, `PRESENT`, `LOG` | `window.editorAPI` (e.g. `loadMarkdown`); `READY_CHECK` message |
| Renderer | `prompter` | `API_READY`, `SCRIPT_READY`, `STATE_CHANGED`, `SCROLL_STATE`, `WORD_CHANGED`, `VISIBLE_TEXT_CHANGED`, `AT_START_CHANGED`, `COUNTDOWN_STATE`, `OVERLAY_STATE`, `CHAT_SCROLL_STATE`, `CHAT_MESSAGE_GENERATED`, `CHAT_FAKE_VIEWER_COUNTS`, `MIRROR_ACTION`, `MIRROR_RENDERER_READY`, `PAYWALL_SUBSCRIBE_CLICKED`, `LOG` | `window.prompterAPI`, `window.mirrorAPI` |

## REA evidence

| Evidence ID | Operation |
|---|---|
| `ev_add00e8cde3856e338a3e0095bf4001730c939593827423f64af02f99f4d12eb` | `inspect_artifact` on the DMG (REA cannot list DMG members on Linux) |
| `ev_b9e15bce018d9d22702921a4830002a860b1822031dd1b9d7cc340ccbcabd7b0` | `inspect_binary_hardening` on the main executable |
| `ev_04e62d9c4e3e8b66a89ca1f366a2f809772d5fec8cd973170c8e080dbe5962d6` | `audit_release_exposure` on the `.app` |
| `ev_081ee242c3cd703d6…` | `analyze_javascript_application`, script editor bundle |
| `ev_8f3eda512cbf6d4a4…` | `analyze_javascript_application`, renderer bundle |

REA's `inspect_plist`, `inspect_macho` and DMG member inventory need a macOS
host and were unavailable.
