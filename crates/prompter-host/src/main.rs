//! `prompter-host`: runs the Prompter web apps of Elgato Studio on Linux.
//!
//! The bundles are served from the user's copy of the app through a custom
//! `elgato-prompter://` scheme, and the `window.webkit.messageHandlers`
//! entries they expect (`editor`, `prompter`) are registered on WebKitGTK.
//! Every message they post is printed on stdout as one JSON line.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use clap::{Parser, ValueEnum};
use webkit6::prelude::*;
use webkit6::{gio, glib, gtk};

use prompter_host::bridge;
use prompter_host::bundle::{self, WebApp};
use prompter_host::view::PrompterView;

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Mode {
    Editor,
    Renderer,
}

impl From<Mode> for WebApp {
    fn from(mode: Mode) -> WebApp {
        match mode {
            Mode::Editor => WebApp::Editor,
            Mode::Renderer => WebApp::Renderer,
        }
    }
}

#[derive(Parser, Debug)]
#[command(about = "Run Elgato Studio's Prompter web apps on Linux")]
struct Args {
    /// Path to `Elgato Studio.app` (or its `Contents`, or a `wwwroot`).
    #[arg(long)]
    app: PathBuf,
    /// Which web app to run.
    #[arg(long, value_enum, default_value = "renderer")]
    mode: Mode,
    /// Markdown file to load once the web app is ready: the editor's
    /// document, or the renderer's script.
    #[arg(long)]
    markdown: Option<PathBuf>,
    /// Save a PNG of the page two seconds after it is ready, then exit.
    #[arg(long)]
    screenshot: Option<PathBuf>,
    /// Exit with status 0 as soon as the web app reports it is ready
    /// (used to check the bridge without a person watching).
    #[arg(long)]
    exit_on_ready: bool,
    /// With --exit-on-ready or --screenshot: give up after this many
    /// seconds (status 1).
    #[arg(long, default_value_t = 30)]
    timeout_secs: u32,
}

fn main() -> glib::ExitCode {
    let args = Args::parse();
    let app_kind = WebApp::from(args.mode);
    let Some(root) = bundle::find_wwwroot(&args.app, app_kind) else {
        eprintln!("prompter-host: no {app_kind} bundle (wwwroot/index.html) under {}", args.app.display());
        return glib::ExitCode::FAILURE;
    };
    let markdown = match &args.markdown {
        Some(path) => match std::fs::read_to_string(path) {
            Ok(text) => Some(text),
            Err(err) => {
                eprintln!("prompter-host: cannot read {}: {err}", path.display());
                return glib::ExitCode::FAILURE;
            }
        },
        None => None,
    };

    let status = Rc::new(Cell::new(0u8));
    let application = gtk::Application::builder()
        .application_id("org.elcatstudio.PrompterHost")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();

    let status_in_app = status.clone();
    application.connect_activate(move |application| {
        let view: Rc<std::cell::OnceCell<PrompterView>> = Rc::default();
        let ready_sent = Rc::new(Cell::new(false));
        let (view_in_handler, application_in_handler, status_in_handler) =
            (view.clone(), application.clone(), status_in_app.clone());
        let (markdown, screenshot, exit_on_ready) = (markdown.clone(), args.screenshot.clone(), args.exit_on_ready);
        let prompter = PrompterView::new(app_kind, root.clone(), move |message, json| {
            println!("{{\"handler\":\"{}\",\"message\":{json}}}", app_kind.handler());
            let known = match app_kind {
                WebApp::Editor => bridge::EDITOR_MESSAGES,
                WebApp::Renderer => bridge::RENDERER_MESSAGES,
            };
            if !message.kind.as_deref().is_some_and(|kind| known.contains(&kind)) {
                eprintln!("prompter-host: message type not seen in Elgato Studio 2.0.0: {:?}", message.kind);
            }
            if let Some(line) = message.log_line() {
                eprintln!("{line}");
            }
            if !message.is(app_kind.ready_message()) || ready_sent.replace(true) {
                return;
            }
            let Some(view) = view_in_handler.get() else { return };
            if let Some(text) = &markdown {
                view.eval(&match app_kind {
                    WebApp::Editor => bridge::editor_load_markdown(text),
                    WebApp::Renderer => bridge::renderer::set_script(text),
                });
            }
            if let Some(path) = screenshot.clone() {
                let (web_view, app, status) =
                    (view.web_view.clone(), application_in_handler.clone(), status_in_handler.clone());
                glib::timeout_add_seconds_local_once(2, move || save_screenshot(&web_view, path, app, status));
            } else if exit_on_ready {
                status_in_handler.set(0);
                application_in_handler.quit();
            }
        });
        let window = gtk::ApplicationWindow::builder()
            .application(application)
            .title(format!("Prompter ({app_kind})"))
            .default_width(1280)
            .default_height(720)
            .child(&prompter.web_view)
            .build();
        let _ = view.set(prompter);

        if args.exit_on_ready || args.screenshot.is_some() {
            status_in_app.set(1);
            let app_for_timeout = application.clone();
            glib::timeout_add_seconds_local_once(args.timeout_secs, move || {
                eprintln!("prompter-host: no {} message within the timeout", app_kind.ready_message());
                app_for_timeout.quit();
            });
        }
        window.present();
    });

    application.run_with_args(&[] as &[&str]);
    glib::ExitCode::from(status.get())
}

/// Saves the visible page as a PNG, then quits with status 0 on success.
fn save_screenshot(view: &webkit6::WebView, path: PathBuf, app: gtk::Application, status: Rc<Cell<u8>>) {
    view.snapshot(
        webkit6::SnapshotRegion::Visible,
        webkit6::SnapshotOptions::NONE,
        None::<&gio::Cancellable>,
        move |result| {
            match result.map(|texture| texture.save_to_png(&path)) {
                Ok(Ok(())) => {
                    eprintln!("prompter-host: saved {}", path.display());
                    status.set(0);
                }
                Ok(Err(err)) => eprintln!("prompter-host: cannot write {}: {err}", path.display()),
                Err(err) => eprintln!("prompter-host: snapshot failed: {err}"),
            }
            app.quit();
        },
    );
}
