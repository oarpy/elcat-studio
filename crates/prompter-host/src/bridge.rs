//! Messages between the Prompter web apps and the native host.
//!
//! The bundles post JSON objects with a `type` field to
//! `window.webkit.messageHandlers.<handler>.postMessage`, and the host drives
//! them by calling functions on `window.editorAPI`, `window.prompterAPI` and
//! `window.mirrorAPI`. The message types below are the ones found in the
//! shipped JavaScript of Elgato Studio 2.0.0.

use serde_json::Value;

/// A message received from a web app.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    /// The `type` field, or `None` when the payload has none.
    pub kind: Option<String>,
    pub payload: Value,
}

impl Message {
    /// Parses the JSON a message handler received.
    pub fn parse(json: &str) -> Result<Message, serde_json::Error> {
        let payload: Value = serde_json::from_str(json)?;
        let kind = payload.get("type").and_then(Value::as_str).map(str::to_owned);
        Ok(Message { kind, payload })
    }

    pub fn is(&self, kind: &str) -> bool {
        self.kind.as_deref() == Some(kind)
    }

    /// For a `LOG` message: level, tag and text.
    pub fn log_line(&self) -> Option<String> {
        if !self.is("LOG") {
            return None;
        }
        let field = |name| self.payload.get(name).and_then(Value::as_str).unwrap_or("");
        Some(format!("[{}][{}] {}", field("level"), field("tag"), field("message")))
    }
}

/// Message types the script editor posts (handler `editor`).
pub const EDITOR_MESSAGES: &[&str] =
    &["READY", "CONTENT_PATCH", "SELECTION_CHANGED", "SCROLL_CHANGED", "ZOOM_CHANGED", "SHORTCUT", "PRESENT", "LOG"];

/// Message types the renderer posts (handler `prompter`).
pub const RENDERER_MESSAGES: &[&str] = &[
    "API_READY",
    "SCRIPT_READY",
    "STATE_CHANGED",
    "SCROLL_STATE",
    "WORD_CHANGED",
    "VISIBLE_TEXT_CHANGED",
    "AT_START_CHANGED",
    "COUNTDOWN_STATE",
    "OVERLAY_STATE",
    "CHAT_SCROLL_STATE",
    "CHAT_MESSAGE_GENERATED",
    "CHAT_FAKE_VIEWER_COUNTS",
    "MIRROR_ACTION",
    "MIRROR_RENDERER_READY",
    "PAYWALL_SUBSCRIBE_CLICKED",
    "LOG",
];

/// JavaScript that loads Markdown into the editor via `window.editorAPI`.
pub fn editor_load_markdown(markdown: &str) -> String {
    format!("window.editorAPI && window.editorAPI.loadMarkdown({})", Value::String(markdown.to_owned()))
}

/// JavaScript switching the editor between its "dark" and "light" themes.
pub fn editor_set_theme(dark: bool) -> String {
    format!("window.editorAPI && window.editorAPI.setTheme({:?})", if dark { "dark" } else { "light" })
}

/// JavaScript returning the editor's document as Markdown.
pub const EDITOR_GET_MARKDOWN: &str = "window.editorAPI ? window.editorAPI.getMarkdown() : null";

/// Renderer controls, from `window.prompterAPI` in Elgato Studio 2.0.0.
pub mod renderer {
    use serde_json::Value;

    /// Auto-scroll speed range (`getAutoScrollSpeedRange`).
    pub const SPEED_RANGE: (i64, i64, i64) = (10, 480, 5);
    /// Font size range in points (`getFontSizePtRange`).
    pub const FONT_SIZE_RANGE: (i64, i64, i64) = (12, 144, 1);

    fn script(call: &str) -> String {
        format!("window.prompterAPI && window.prompterAPI.script.{call}")
    }

    pub fn play() -> String {
        script("startAutoScroll()")
    }
    pub fn pause() -> String {
        script("stopAutoScroll()")
    }
    pub fn toggle() -> String {
        script("toggleAutoScroll()")
    }
    pub fn restart() -> String {
        script("seekToStart()")
    }
    pub fn next_paragraph() -> String {
        script("scrollToNextParagraph()")
    }
    pub fn previous_paragraph() -> String {
        script("scrollToPreviousParagraph()")
    }
    pub fn set_speed(speed: i64) -> String {
        script(&format!("setAutoScrollSpeed({speed})"))
    }
    pub fn set_font_size(points: i64) -> String {
        script(&format!("setFontSizePt({points})"))
    }
    pub fn set_mirrored(mirrored: bool) -> String {
        format!("window.prompterAPI && window.prompterAPI.setMirrored({mirrored})")
    }
    pub fn set_script(markdown: &str) -> String {
        script(&format!("setScript({})", Value::String(markdown.to_owned())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_typed_and_log_messages() {
        let m = Message::parse(r#"{"type":"LOG","level":"Information","message":"hi","tag":"main"}"#).unwrap();
        assert!(m.is("LOG"));
        assert_eq!(m.log_line().as_deref(), Some("[Information][main] hi"));

        let m = Message::parse(r#"{"type":"API_READY"}"#).unwrap();
        assert_eq!(m.kind.as_deref(), Some("API_READY"));
        assert_eq!(m.log_line(), None);

        assert_eq!(Message::parse("[1,2]").unwrap().kind, None);
        assert!(Message::parse("{").is_err());
    }

    #[test]
    fn builds_renderer_calls() {
        assert_eq!(renderer::set_speed(120), "window.prompterAPI && window.prompterAPI.script.setAutoScrollSpeed(120)");
        assert_eq!(renderer::set_mirrored(true), "window.prompterAPI && window.prompterAPI.setMirrored(true)");
        assert!(renderer::set_script("a\"b").ends_with(r#"setScript("a\"b")"#));
    }

    #[test]
    fn escapes_markdown_for_javascript() {
        let js = editor_load_markdown("# Hola \"mundo\"\n</script>");
        assert_eq!(js, r##"window.editorAPI && window.editorAPI.loadMarkdown("# Hola \"mundo\"\n</script>")"##);
    }
}
