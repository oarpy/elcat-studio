//! Locating the Prompter web bundles inside a user's copy of Elgato Studio.
//!
//! The bundles are Elgato's and are not redistributed with this project: the
//! host reads them from the app the user already has, given as the `.app`
//! directory (or its `Contents`), or directly as a `wwwroot` directory.

use std::fmt;
use std::path::{Component, Path, PathBuf};

/// The two web apps Elgato Studio embeds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebApp {
    /// Script editor (`PrompterScriptMarkdownEditor.framework`), handler `editor`.
    Editor,
    /// Teleprompter renderer (`PrompterRendering.framework`), handler `prompter`.
    Renderer,
}

impl WebApp {
    /// Name of the `window.webkit.messageHandlers` entry the bundle posts to.
    pub fn handler(self) -> &'static str {
        match self {
            WebApp::Editor => "editor",
            WebApp::Renderer => "prompter",
        }
    }

    /// Message the bundle posts once its native API is usable.
    pub fn ready_message(self) -> &'static str {
        match self {
            WebApp::Editor => "READY",
            WebApp::Renderer => "API_READY",
        }
    }

    fn bundle_dir(self) -> &'static str {
        match self {
            WebApp::Editor => {
                "PrompterScriptMarkdownEditor.framework/Versions/A/Resources/\
                 PrompterScriptMarkdownEditor_PrompterScriptMarkdownEditor.bundle/Contents/Resources/wwwroot"
            }
            WebApp::Renderer => {
                "PrompterRendering.framework/Versions/A/Resources/\
                 PrompterRendering_PrompterRendering.bundle/Contents/Resources/wwwroot"
            }
        }
    }
}

impl fmt::Display for WebApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            WebApp::Editor => "editor",
            WebApp::Renderer => "renderer",
        })
    }
}

/// Finds the `wwwroot` of `app` from `path`: a `wwwroot` holding
/// `index.html`, an `Elgato Studio.app`, its `Contents`, or its `Frameworks`.
pub fn find_wwwroot(path: &Path, app: WebApp) -> Option<PathBuf> {
    if path.join("index.html").is_file() {
        return Some(path.to_path_buf());
    }
    [path.join("Contents/Frameworks"), path.join("Frameworks"), path.to_path_buf()]
        .into_iter()
        .map(|frameworks| frameworks.join(app.bundle_dir()))
        .find(|root| root.join("index.html").is_file())
}

/// Maps a request path to a file under `root`, refusing anything that would
/// leave it. An empty path or `/` means `index.html`.
pub fn resolve(root: &Path, request_path: &str) -> Option<PathBuf> {
    let relative = request_path.trim_start_matches('/');
    let relative = if relative.is_empty() { "index.html" } else { relative };
    let mut resolved = root.to_path_buf();
    for component in Path::new(relative).components() {
        match component {
            Component::Normal(part) => resolved.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    resolved.is_file().then_some(resolved)
}

/// Content type for the files the bundles ship.
pub fn mime_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or_default() {
        "html" => "text/html",
        "js" | "mjs" => "text/javascript",
        "css" => "text/css",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "txt" => "text/plain",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fake_app() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Elgato Studio.app/Contents/Frameworks").join(WebApp::Renderer.bundle_dir());
        fs::create_dir_all(root.join("assets")).unwrap();
        fs::write(root.join("index.html"), "<html></html>").unwrap();
        fs::write(root.join("assets/index.js"), "").unwrap();
        dir
    }

    #[test]
    fn finds_bundles_from_app_contents_or_wwwroot() {
        let dir = fake_app();
        let app = dir.path().join("Elgato Studio.app");
        let root = find_wwwroot(&app, WebApp::Renderer).unwrap();
        assert!(root.ends_with("wwwroot"));
        assert_eq!(find_wwwroot(&app.join("Contents"), WebApp::Renderer).unwrap(), root);
        assert_eq!(find_wwwroot(&root, WebApp::Renderer).unwrap(), root);
        assert!(find_wwwroot(&app, WebApp::Editor).is_none());
    }

    #[test]
    fn resolves_only_files_inside_root() {
        let dir = fake_app();
        let root = find_wwwroot(&dir.path().join("Elgato Studio.app"), WebApp::Renderer).unwrap();
        assert_eq!(resolve(&root, "/"), Some(root.join("index.html")));
        assert_eq!(resolve(&root, "/assets/index.js"), Some(root.join("assets/index.js")));
        assert_eq!(resolve(&root, "/../index.html"), None);
        assert_eq!(resolve(&root, "/missing.js"), None);
        assert_eq!(mime_type(Path::new("a/b.woff2")), "font/woff2");
    }
}
