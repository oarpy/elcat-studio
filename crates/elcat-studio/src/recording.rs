//! Recording: choosing an encoder, naming files, and the recording branch of
//! the preview pipeline.

use std::path::{Path, PathBuf};

/// Target bitrate, in kbit/s. Generous for 1080p, adequate for 4K.
const BITRATE_KBPS: u32 = 16_000;

/// An H.264 encoder element and how to configure it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Encoder {
    pub factory: &'static str,
    /// The element with its properties, in gst-launch syntax.
    pub description: String,
    pub hardware: bool,
    /// Raw format fed to the encoder: 8-bit 4:2:0, which every player and
    /// hardware decoder handles. Left to negotiation, x264 picks 4:4:4 10-bit.
    pub input_format: &'static str,
}

/// Picks the first available encoder: hardware (VA-API, NVENC) first, then
/// software (x264, OpenH264). `available` tells whether a GStreamer element
/// factory exists.
pub fn choose_encoder(available: impl Fn(&str) -> bool) -> Option<Encoder> {
    let candidates: [(&'static str, String, bool); 5] = [
        ("vah264enc", format!("vah264enc bitrate={BITRATE_KBPS}"), true),
        ("vaapih264enc", format!("vaapih264enc bitrate={BITRATE_KBPS}"), true),
        ("nvh264enc", format!("nvh264enc bitrate={BITRATE_KBPS}"), true),
        ("x264enc", format!("x264enc bitrate={BITRATE_KBPS} speed-preset=veryfast tune=zerolatency"), false),
        ("openh264enc", format!("openh264enc bitrate={}", BITRATE_KBPS * 1000), false),
    ];
    candidates
        .into_iter()
        .find(|(factory, _, _)| available(factory))
        .map(|(factory, description, hardware)| Encoder {
            factory,
            description,
            hardware,
            input_format: if hardware { "NV12" } else { "I420" },
        })
}

/// The pipeline branch that encodes the tee's video into `path`, starting
/// with the tee pad (`t.`). `parser` adds `h264parse` when available.
pub fn branch(encoder: &Encoder, parser: bool, path: &Path) -> String {
    let location = path.display().to_string().replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "t. ! queue max-size-buffers=0 max-size-time=0 max-size-bytes=0 ! videoconvert \
         ! video/x-raw,format={} ! {} ! {}mp4mux fragment-duration=1000 ! filesink location=\"{location}\"",
        encoder.input_format,
        encoder.description,
        if parser { "h264parse ! " } else { "" },
    )
}

/// `<dir>/Elcat Studio <date> <time>.mp4`, from a `YYYY-MM-DD HH-MM-SS` stamp.
pub fn file_name(dir: &Path, stamp: &str) -> PathBuf {
    dir.join(format!("Elcat Studio {stamp}.mp4"))
}

/// `H:MM:SS` or `M:SS`.
pub fn format_duration(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_hardware_encoders() {
        let only = |names: &'static [&'static str]| move |f: &str| names.contains(&f);
        assert_eq!(choose_encoder(only(&["x264enc", "vah264enc"])).unwrap().factory, "vah264enc");
        let soft = choose_encoder(only(&["openh264enc", "x264enc"])).unwrap();
        assert_eq!(soft.factory, "x264enc");
        assert!(!soft.hardware);
        assert_eq!(soft.input_format, "I420");
        assert_eq!(choose_encoder(only(&["vah264enc"])).unwrap().input_format, "NV12");
        assert_eq!(choose_encoder(only(&["openh264enc"])).unwrap().description, "openh264enc bitrate=16000000");
        assert!(choose_encoder(only(&[])).is_none());
    }

    #[test]
    fn builds_the_recording_branch() {
        let encoder = choose_encoder(|f| f == "x264enc").unwrap();
        let b = branch(&encoder, true, Path::new("/home/u/Vídeos/Elcat Studio/a \"b\".mp4"));
        assert!(b.starts_with("t. ! queue"));
        assert!(b.contains("videoconvert ! video/x-raw,format=I420 ! x264enc bitrate=16000"));
        assert!(b.contains("tune=zerolatency ! h264parse ! mp4mux"));
        assert!(b.ends_with(r#"filesink location="/home/u/Vídeos/Elcat Studio/a \"b\".mp4""#));
        assert!(!branch(&encoder, false, Path::new("/x.mp4")).contains("h264parse"));
    }

    #[test]
    fn names_files_and_formats_durations() {
        assert_eq!(
            file_name(Path::new("/v"), "2026-12-09 10-30-00"),
            PathBuf::from("/v/Elcat Studio 2026-12-09 10-30-00.mp4")
        );
        assert_eq!(format_duration(65), "1:05");
        assert_eq!(format_duration(3725), "1:02:05");
    }
}
