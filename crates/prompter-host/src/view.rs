//! A WebKitGTK view running one of the Prompter web apps.

use std::path::{Path, PathBuf};

use webkit6::prelude::*;
use webkit6::{gio, glib, UserContentManager, WebContext, WebView};

use crate::bridge::Message;
use crate::bundle::{self, WebApp};

/// Custom URI scheme the bundles are served from.
pub const SCHEME: &str = "elgato-prompter";

/// A web view showing `app`, served from `root` (its `wwwroot`).
pub struct PrompterView {
    pub web_view: WebView,
    pub app: WebApp,
}

impl PrompterView {
    /// Builds the view and starts loading the app. `on_message` receives
    /// every message the app posts, with its raw JSON.
    pub fn new(app: WebApp, root: PathBuf, on_message: impl Fn(&Message, &str) + 'static) -> PrompterView {
        let context = WebContext::new();
        if let Some(security) = context.security_manager() {
            security.register_uri_scheme_as_secure(SCHEME);
            security.register_uri_scheme_as_cors_enabled(SCHEME);
        }
        context.register_uri_scheme(SCHEME, move |request| serve(&root, request));

        let content = UserContentManager::new();
        content.register_script_message_handler(app.handler(), None);
        content.connect_script_message_received(Some(app.handler()), move |_, value| {
            let json = value.to_json(0).map(|s| s.to_string()).unwrap_or_else(|| "null".into());
            if let Ok(message) = Message::parse(&json) {
                on_message(&message, &json);
            }
        });

        let web_view = WebView::builder().web_context(&context).user_content_manager(&content).build();
        web_view.load_uri(&format!("{SCHEME}://{app}/index.html"));
        PrompterView { web_view, app }
    }

    /// Runs JavaScript in the page, reporting errors on stderr.
    pub fn eval(&self, script: &str) {
        self.eval_with(script, |_| {});
    }

    /// Runs JavaScript and passes its result, as JSON, to `done`
    /// (`None` on error).
    pub fn eval_with(&self, script: &str, done: impl FnOnce(Option<String>) + 'static) {
        self.web_view.evaluate_javascript(script, None, None, None::<&gio::Cancellable>, move |result| match result {
            Ok(value) => done(value.to_json(0).map(|s| s.to_string())),
            Err(err) => {
                eprintln!("prompter: script failed: {err}");
                done(None);
            }
        });
    }
}

/// Answers one `elgato-prompter://` request from the bundle directory.
fn serve(root: &Path, request: &webkit6::URISchemeRequest) {
    let path = request.path().map(|p| p.to_string()).unwrap_or_default();
    match bundle::resolve(root, &path).and_then(|file| Some((std::fs::read(&file).ok()?, file))) {
        Some((data, file)) => {
            let length = data.len() as i64;
            let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(data));
            request.finish(&stream, length, Some(bundle::mime_type(&file)));
        }
        None => {
            let mut error = glib::Error::new(gio::IOErrorEnum::NotFound, &format!("not found: {path}"));
            request.finish_error(&mut error);
        }
    }
}
