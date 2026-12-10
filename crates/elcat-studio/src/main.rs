//! Elcat Studio: camera preview and controls for Elgato devices on Linux.

mod backend;
mod config;
mod panel;
mod preview;
mod prompter;
mod recording;
mod scripts;
mod theme;
mod ui;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use clap::Parser;
use gtk4 as gtk;
use gtk4::prelude::*;
use gtk4::{gio, glib};

use backend::{Backend, CameraBackend, DemoBackend};
use config::Config;
use elgato_devices::controls::Camera;
use elgato_devices::settings::{self, Settings};
use panel::{Panel, Section};
use preview::Preview;

#[derive(Parser, Debug, Clone)]
#[command(about = "Camera preview and controls for Elgato devices on Linux")]
struct Args {
    /// Add a demo camera (test pattern and in-memory controls).
    #[arg(long)]
    demo: bool,
    /// Save a PNG of the window three seconds after start, then exit.
    #[arg(long)]
    screenshot: Option<PathBuf>,
    /// Initial window size, as WIDTHxHEIGHT.
    #[arg(long, value_parser = parse_size, default_value = "1360x800")]
    window_size: (i32, i32),
    /// Record for this many seconds after start, then exit (for testing).
    #[arg(long, hide = true)]
    record_test: Option<u64>,
    /// Page to show at start: camera or prompter.
    #[arg(long, default_value = "camera")]
    page: String,
    /// Open the Prompter's presentation window at start.
    #[arg(long)]
    present: bool,
    /// Save a PNG of the presentation window, then exit (for testing).
    #[arg(long, hide = true)]
    screenshot_presentation: Option<PathBuf>,
    /// Camera section to show at start: image, exposure, elgato or recording.
    #[arg(long, default_value = "image")]
    section: String,
}

fn parse_size(text: &str) -> Result<(i32, i32), String> {
    let (w, h) = text.split_once('x').ok_or("expected WIDTHxHEIGHT")?;
    Ok((w.parse().map_err(|_| "bad width")?, h.parse().map_err(|_| "bad height")?))
}

/// State of the window.
#[derive(Default)]
struct App {
    backends: Vec<Rc<dyn Backend>>,
    /// Settings IDs of the cameras found last time, to notice hot-plugging.
    known_ids: Vec<String>,
    current: Option<Rc<dyn Backend>>,
    preview: Option<Preview>,
    panel: Option<Rc<Panel>>,
    /// Pending delayed save after a change.
    save_pending: Option<glib::SourceId>,
    recording: Option<Recording>,
    section: Option<Section>,
}

/// Starts a backend's video, with an optional recording branch.
type StartVideo = dyn Fn(&dyn Backend, Option<String>) -> Option<Preview>;

/// A recording in progress.
struct Recording {
    path: PathBuf,
    /// Updates the elapsed time shown on the record button.
    timer: glib::SourceId,
}

/// Sidebar and header widgets that follow the window's state.
#[derive(Clone)]
struct Chrome {
    header: Rc<ui::Header>,
    nav: Vec<(Section, gtk::Button)>,
    recording_pill: gtk::Label,
    prompter_nav: gtk::Button,
    pages: gtk::Stack,
    library: gtk::Box,
    footer: gtk::Box,
    camera_actions: gtk::Box,
}

fn main() -> glib::ExitCode {
    let args = Args::parse();
    if let Err(err) = gstreamer::init() {
        eprintln!("elcat-studio: cannot initialise GStreamer: {err}");
        return glib::ExitCode::FAILURE;
    }
    let application = gtk::Application::builder()
        .application_id("org.elcatstudio.ElcatStudio")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    application.connect_activate(move |application| build_window(application, &args));
    application.run_with_args(&[] as &[&str])
}

fn discover(args: &Args) -> (Vec<Rc<dyn Backend>>, Option<String>) {
    let (mut backends, error): (Vec<Rc<dyn Backend>>, _) = match CameraBackend::discover() {
        Ok(cameras) => (cameras.into_iter().map(|c| Rc::new(c) as Rc<dyn Backend>).collect(), None),
        Err(err) => (Vec::new(), Some(err)),
    };
    if args.demo {
        backends.push(Rc::new(DemoBackend::new()));
    }
    (backends, error)
}

/// Settings IDs of the connected cameras (cheap: a sysfs scan).
fn camera_ids() -> Vec<String> {
    Camera::discover().map(|cs| cs.iter().map(Camera::settings_id).collect()).unwrap_or_default()
}

/// Restores the saved settings of `backend`, if it has any; returns a status line.
fn restore(backend: &dyn Backend) -> Option<String> {
    let path = settings::settings_path(&backend.settings_id()?)?;
    match settings::load(&path) {
        Ok(Some(saved)) => Some(match settings::apply(&saved, || backend.controls(), |k, v| backend.set(k, v)) {
            Ok(report) => format!("{}: {}", backend.title(), report.summary()),
            Err(err) => format!("Cannot restore the settings: {err}"),
        }),
        Ok(None) => None,
        Err(err) => Some(format!("Cannot read the saved settings: {err}")),
    }
}

/// Saves the current values of `backend`; returns an error line on failure.
fn save_now(backend: &dyn Backend) -> Result<(), String> {
    let (Some(id), Some(product)) = (backend.settings_id(), Some(backend.title())) else {
        return Ok(());
    };
    let path = settings::settings_path(&id).ok_or("no configuration directory ($HOME is not set)")?;
    let controls = backend.controls()?;
    settings::save(&path, &Settings::capture(&product, &controls))
}

fn build_window(application: &gtk::Application, args: &Args) {
    theme::install();
    ui::add_icon_search_path();
    gtk::Window::set_default_icon_name("org.elcatstudio.ElcatStudio");
    let window = gtk::ApplicationWindow::builder()
        .application(application)
        .title("Elcat Studio")
        .default_width(args.window_size.0)
        .default_height(args.window_size.1)
        .build();
    window.add_css_class("elcat");
    // No header bar: each page draws its own header, as Mixtap3's windows do.
    window.set_titlebar(Some(&gtk::Box::new(gtk::Orientation::Horizontal, 0)));

    let status = ui::label("", "status-line");
    status.set_ellipsize(gtk::pango::EllipsizeMode::End);
    status.set_margin_start(20);
    status.set_margin_end(20);
    status.set_margin_bottom(10);
    let report: Rc<dyn Fn(&str)> = {
        let status = status.clone();
        Rc::new(move |text: &str| status.set_text(text))
    };
    let app = Rc::new(RefCell::new(App::default()));
    // Preferences are shared by the camera and Prompter pages.
    let config = Rc::new(RefCell::new(Config::load()));

    // ---------------------------------------------------------------- sidebar
    let sidebar = gtk::Box::new(gtk::Orientation::Vertical, 0);
    sidebar.add_css_class("elcat-sidebar");
    sidebar.set_width_request(250);
    {
        let brand = gtk::Box::new(gtk::Orientation::Vertical, 4);
        brand.set_margin_start(16);
        brand.set_margin_end(16);
        brand.set_margin_top(4);
        brand.set_margin_bottom(16);
        brand.append(&ui::logo(theme::is_dark()));
        brand.append(&ui::label("CAMERA, RECORDING & PROMPTER", "app-subtitle"));
        let handle = gtk::WindowHandle::new();
        handle.set_child(Some(&brand));
        sidebar.append(&handle);
    }
    let refresh = ui::icon_button("view-refresh-symbolic", "Look for cameras again");
    {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        row.set_margin_start(16);
        row.set_margin_end(12);
        row.set_margin_top(4);
        row.set_margin_bottom(4);
        let label = ui::section_label("Device");
        label.set_hexpand(true);
        row.append(&label);
        row.append(&refresh);
        sidebar.append(&row);
    }
    let devices_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
    devices_box.set_margin_start(12);
    devices_box.set_margin_end(12);
    sidebar.append(&devices_box);

    let camera_label = ui::section_label("Camera");
    camera_label.set_margin_start(16);
    camera_label.set_margin_top(14);
    camera_label.set_margin_bottom(6);
    sidebar.append(&camera_label);
    let nav_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
    nav_box.set_margin_start(12);
    nav_box.set_margin_end(12);
    let mut nav = Vec::new();
    let mut recording_pill = None;
    for section in Section::ALL {
        let (button, pill) = ui::nav_row(section.icon(), section.title());
        if section == Section::Recording {
            pill.set_text("REC");
            pill.add_css_class("rec");
            recording_pill = Some(pill);
        }
        nav_box.append(&button);
        nav.push((section, button));
    }
    sidebar.append(&nav_box);

    let prompter_label = ui::section_label("Prompter");
    prompter_label.set_margin_start(16);
    prompter_label.set_margin_top(14);
    prompter_label.set_margin_bottom(6);
    sidebar.append(&prompter_label);
    let (prompter_nav, _) = ui::nav_row("x-office-document-symbolic", "Scripts");
    prompter_nav.set_margin_start(12);
    prompter_nav.set_margin_end(12);
    sidebar.append(&prompter_nav);

    let prompter_page = Rc::new(prompter::PrompterPage::new(&window, config.clone(), report.clone()));
    let library = prompter_page.sidebar.clone();
    library.set_margin_start(12);
    library.set_margin_end(12);
    library.set_margin_top(18);
    library.set_visible(false);
    sidebar.append(&library);

    let footer = gtk::Box::new(gtk::Orientation::Vertical, 4);
    footer.set_vexpand(true);
    footer.set_valign(gtk::Align::End);
    footer.set_margin_start(16);
    footer.set_margin_end(16);
    footer.append(&ui::section_label("Saved settings"));
    let footer_text = ui::label("Restored when the camera connects · ~/.config/elcat-studio", "row-hint");
    footer_text.set_wrap(true);
    footer.append(&footer_text);
    sidebar.append(&footer);

    // ----------------------------------------------------------- camera page
    let header = Rc::new(ui::Header::new());
    let camera_actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let reset_all = ui::pill("Reset all", "ghost");
    reset_all.set_tooltip_text(Some("Set every control back to the camera's default"));
    let record = gtk::ToggleButton::new();
    record.add_css_class("pill");
    record.add_css_class("outline");
    record.set_valign(gtk::Align::Center);
    record.set_tooltip_text(Some("Record video from the camera"));
    let record_label = gtk::Label::new(Some("Record"));
    {
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        content.append(&gtk::Image::from_icon_name("media-record-symbolic"));
        content.append(&record_label);
        record.set_child(Some(&content));
    }
    camera_actions.append(&reset_all);
    camera_actions.append(&record);
    header.actions.append(&camera_actions);
    let close = ui::icon_button("window-close-symbolic", "Close");
    header.actions.append(&close);
    {
        let window = window.clone();
        close.connect_clicked(move |_| window.close());
    }

    let picture = gtk::Picture::new();
    picture.set_content_fit(gtk::ContentFit::Cover);
    let placeholder = ui::label("", "placeholder");
    placeholder.set_wrap(true);
    placeholder.set_justify(gtk::Justification::Center);
    placeholder.set_halign(gtk::Align::Center);
    placeholder.set_valign(gtk::Align::Center);
    let live_chip = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    live_chip.add_css_class("overlay-chip");
    live_chip.append(&ui::label("●", "live-dot"));
    live_chip.append(&gtk::Label::new(Some("Live")));
    let rec_chip = gtk::Label::new(Some("● 0:00"));
    rec_chip.add_css_class("overlay-chip");
    rec_chip.add_css_class("rec");
    rec_chip.set_visible(false);
    let chips_top = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    chips_top.set_halign(gtk::Align::Start);
    chips_top.set_valign(gtk::Align::Start);
    chips_top.set_margin_start(12);
    chips_top.set_margin_top(12);
    chips_top.append(&live_chip);
    chips_top.append(&rec_chip);
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&picture));
    overlay.add_overlay(&placeholder);
    overlay.add_overlay(&chips_top);
    let preview_frame = gtk::AspectFrame::new(0.5, 0.0, 16.0 / 9.0, false);
    preview_frame.add_css_class("preview-card");
    preview_frame.set_overflow(gtk::Overflow::Hidden);
    preview_frame.set_child(Some(&overlay));

    let format_chip = ui::chip("Waiting for video");
    let encoder_chip = ui::chip(&match recording::choose_encoder(preview::has_element) {
        Some(e) => format!("H.264 · {} ({})", e.factory, if e.hardware { "hardware" } else { "software" }),
        None => "No H.264 encoder".to_string(),
    });
    let folder_chip = ui::chip(&ui::tilde(&config.borrow().recordings_dir()));
    folder_chip.set_ellipsize(gtk::pango::EllipsizeMode::Start);
    folder_chip.set_max_width_chars(36);
    let chips = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    chips.append(&format_chip);
    chips.append(&encoder_chip);
    chips.append(&folder_chip);

    let preview_column = gtk::Box::new(gtk::Orientation::Vertical, 12);
    preview_column.set_hexpand(true);
    preview_column.append(&preview_frame);
    preview_column.append(&chips);

    let settings_holder = gtk::Box::new(gtk::Orientation::Vertical, 0);
    settings_holder.set_width_request(500);
    settings_holder.set_vexpand(true);

    let body = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    body.set_margin_top(16);
    body.set_margin_bottom(16);
    body.set_margin_start(20);
    body.set_margin_end(20);
    body.set_vexpand(true);
    body.append(&preview_column);
    body.append(&settings_holder);
    let camera_page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    camera_page.append(&header.widget);
    camera_page.append(&body);

    let pages = gtk::Stack::new();
    pages.set_transition_type(gtk::StackTransitionType::Crossfade);
    pages.set_vexpand(true);
    pages.add_named(&camera_page, Some("camera"));
    pages.add_named(&prompter_page.content, Some("prompter"));
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.set_hexpand(true);
    content.append(&pages);
    content.append(&status);

    let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    root.append(&sidebar);
    root.append(&content);
    window.set_child(Some(&root));

    let chrome = Chrome {
        header: header.clone(),
        nav,
        recording_pill: recording_pill.expect("recording section"),
        prompter_nav: prompter_nav.clone(),
        pages: pages.clone(),
        library: library.clone(),
        footer: footer.clone(),
        camera_actions: camera_actions.clone(),
    };

    // Shows a camera section, or the Prompter (None).
    let show: Rc<dyn Fn(Option<Section>)> = {
        let (app, chrome) = (app.clone(), chrome.clone());
        Rc::new(move |section| {
            let mut state = app.borrow_mut();
            state.section = section;
            let on_camera = section.is_some();
            chrome.pages.set_visible_child_name(if on_camera { "camera" } else { "prompter" });
            chrome.library.set_visible(!on_camera);
            chrome.footer.set_visible(on_camera);
            chrome.camera_actions.set_visible(on_camera);
            ui::set_active(&chrome.prompter_nav, !on_camera);
            for (s, button) in &chrome.nav {
                ui::set_active(button, Some(*s) == section);
            }
            if let Some(section) = section {
                if let Some(panel) = &state.panel {
                    panel.stack.set_visible_child_name(section.name());
                }
                let kicker = state.current.as_ref().map(|b| b.kicker()).unwrap_or_else(|| "No camera".into());
                chrome.header.set(section.title(), &kicker, section.subtitle());
            }
        })
    };
    for (section, button) in &chrome.nav {
        let (show, section) = (show.clone(), *section);
        button.connect_clicked(move |_| show(Some(section)));
    }
    {
        let show = show.clone();
        prompter_nav.connect_clicked(move |_| show(None));
    }

    // Starts the video of `backend`, recording through `record` when given.
    let start_video: Rc<StartVideo> = {
        let (picture, placeholder, report, format_chip) =
            (picture.clone(), placeholder.clone(), report.clone(), format_chip.clone());
        Rc::new(move |backend, record| {
            let source = backend.video()?;
            let (placeholder_err, report_err) = (placeholder.clone(), report.clone());
            match Preview::start(&source, record.as_deref(), &picture, move |err| {
                placeholder_err.set_text(&err);
                placeholder_err.set_visible(true);
                report_err(&err);
            }) {
                Ok(preview) => {
                    placeholder.set_visible(false);
                    format_chip.set_text("Waiting for video");
                    Some(preview)
                }
                Err(err) => {
                    placeholder.set_text(&err);
                    placeholder.set_visible(true);
                    None
                }
            }
        })
    };
    {
        // Shows the negotiated format once frames flow.
        let (app, format_chip) = (Rc::downgrade(&app), format_chip.clone());
        glib::timeout_add_seconds_local(1, move || {
            let Some(state) = app.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if let Some(text) = state.borrow().preview.as_ref().and_then(Preview::source_description) {
                format_chip.set_text(&text);
            }
            glib::ControlFlow::Continue
        });
    }

    // Saves the current device's values shortly after the last change.
    let schedule_save: Rc<dyn Fn()> = {
        let (app, report) = (Rc::downgrade(&app), report.clone());
        Rc::new(move || {
            let Some(state) = app.upgrade() else { return };
            let mut state = state.borrow_mut();
            if let Some(pending) = state.save_pending.take() {
                pending.remove();
            }
            let Some(backend) = state.current.clone() else {
                return;
            };
            let (app, report) = (app.clone(), report.clone());
            state.save_pending = Some(glib::timeout_add_local_once(Duration::from_millis(600), move || {
                if let Some(state) = app.upgrade() {
                    state.borrow_mut().save_pending = None;
                }
                if let Err(err) = save_now(backend.as_ref()) {
                    report(&format!("Cannot save the settings: {err}"));
                }
            }));
        })
    };

    // The Recording section's card, rebuilt with each panel.
    let recording_page: Rc<dyn Fn() -> gtk::ScrolledWindow> = {
        let (config, window, report, folder_chip) =
            (config.clone(), window.clone(), report.clone(), folder_chip.clone());
        Rc::new(move || {
            let page = gtk::Box::new(gtk::Orientation::Vertical, 12);
            let (card, rows) = ui::card("Recording");
            let folder_row = ui::setting_row("Folder", Some(&ui::tilde(&config.borrow().recordings_dir())));
            let change = ui::pill("Change…", "outline");
            let open = ui::pill("Open", "ghost");
            folder_row.append(&change);
            folder_row.append(&open);
            let encoder = recording::choose_encoder(preview::has_element);
            let encoder_row = ui::setting_row(
                "Encoder",
                Some(if encoder.as_ref().is_some_and(|e| e.hardware) {
                    "Hardware, picked from what GStreamer offers"
                } else {
                    "Software; VA-API or NVENC are used when available"
                }),
            );
            encoder_row.append(&ui::label(
                &encoder.map(|e| format!("{} · 16 Mb/s", e.factory)).unwrap_or_else(|| "None installed".into()),
                "value",
            ));
            let format_row = ui::setting_row("Format", Some("Playable even if the app stops abruptly"));
            format_row.append(&ui::label("H.264 · fragmented MP4", "value"));
            rows.append(&folder_row);
            rows.append(&encoder_row);
            rows.append(&format_row);
            page.append(&card);

            let hint = folder_row.first_child().and_then(|t| t.last_child()).and_downcast::<gtk::Label>();
            {
                let (config, window, report, hint, folder_chip) =
                    (config.clone(), window.clone(), report.clone(), hint.clone(), folder_chip.clone());
                change.connect_clicked(move |_| {
                    let dialog = gtk::FileDialog::builder().title("Recordings folder").modal(true).build();
                    dialog.set_initial_folder(Some(&gio::File::for_path(config.borrow().recordings_dir())));
                    let (config, report, hint, folder_chip) =
                        (config.clone(), report.clone(), hint.clone(), folder_chip.clone());
                    dialog.select_folder(Some(&window), None::<&gio::Cancellable>, move |result| {
                        let Some(path) = result.ok().and_then(|f| f.path()) else {
                            return;
                        };
                        let mut config = config.borrow_mut();
                        config.recordings_dir = Some(path.clone());
                        let text = ui::tilde(&path);
                        if let Some(hint) = &hint {
                            hint.set_text(&text);
                        }
                        folder_chip.set_text(&text);
                        if let Err(err) = config.save() {
                            report(&format!("Cannot save the preferences: {err}"));
                        }
                    });
                });
            }
            {
                let (config, window, report) = (config.clone(), window.clone(), report.clone());
                open.connect_clicked(move |_| {
                    let dir = config.borrow().recordings_dir();
                    if let Err(err) = std::fs::create_dir_all(&dir) {
                        return report(&format!("Cannot create {}: {err}", dir.display()));
                    }
                    let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(&dir)));
                    let report = report.clone();
                    launcher.launch(Some(&window), None::<&gio::Cancellable>, move |result| {
                        if let Err(err) = result {
                            report(&format!("Cannot open the folder: {err}"));
                        }
                    });
                });
            }
            panel::scrolled(&page)
        })
    };

    // Shows the device at `index`: restores its settings, starts its preview
    // and builds its panel.
    let select: Rc<dyn Fn(usize)> = {
        let (
            app,
            placeholder,
            picture,
            settings_holder,
            report,
            schedule_save,
            start_video,
            recording_page,
            show,
            devices_box,
        ) = (
            app.clone(),
            placeholder.clone(),
            picture.clone(),
            settings_holder.clone(),
            report.clone(),
            schedule_save.clone(),
            start_video.clone(),
            recording_page.clone(),
            show.clone(),
            devices_box.clone(),
        );
        Rc::new(move |index| {
            let section = {
                let mut state = app.borrow_mut();
                state.preview = None;
                state.panel = None;
                state.current = state.backends.get(index).cloned();
                state.section
            };
            picture.set_paintable(None::<&gtk::gdk::Paintable>);
            while let Some(child) = settings_holder.first_child() {
                settings_holder.remove(&child);
            }
            // Highlight the chosen device.
            let mut row = devices_box.first_child();
            let mut i = 0;
            while let Some(widget) = row {
                ui::set_active(&widget, i == index);
                if let Some(pill) = widget.first_child().and_then(|c| c.last_child()) {
                    pill.set_visible(i == index);
                }
                row = widget.next_sibling();
                i += 1;
            }
            let backend = app.borrow().current.clone();
            let Some(backend) = backend else {
                placeholder.set_text("No Elgato camera found.\nConnect one, or start with --demo.");
                placeholder.set_visible(true);
                if section.is_some() {
                    show(section);
                }
                return;
            };
            report(&restore(backend.as_ref()).unwrap_or_else(|| backend.title()));
            placeholder.set_visible(false);
            let preview = start_video(backend.as_ref(), None);
            let panel = Rc::new(Panel::new(backend, report.clone(), schedule_save.clone()));
            panel.stack.add_named(&recording_page(), Some(Section::Recording.name()));
            settings_holder.append(&panel.stack);
            {
                let mut state = app.borrow_mut();
                state.preview = preview;
                state.panel = Some(panel);
            }
            // Refresh the header, unless the Prompter page is showing.
            if section.is_some() {
                show(section);
            }
        })
    };

    // Rebuilds the device list, keeping the selected camera when it is still there.
    let load: Rc<dyn Fn()> = {
        let (app, devices_box, select, report, args) =
            (app.clone(), devices_box.clone(), select.clone(), report.clone(), args.clone());
        Rc::new(move || {
            let (backends, error) = discover(&args);
            let index = {
                let mut state = app.borrow_mut();
                let previous = state.current.as_ref().and_then(|b| b.settings_id());
                let index = previous
                    .and_then(|id| backends.iter().position(|b| b.settings_id().as_deref() == Some(id.as_str())))
                    .unwrap_or(0);
                state.known_ids = backends.iter().filter_map(|b| b.settings_id()).collect();
                state.backends = backends.clone();
                index
            };
            while let Some(child) = devices_box.first_child() {
                devices_box.remove(&child);
            }
            for (i, backend) in backends.iter().enumerate() {
                let (button, pill) = ui::nav_row("camera-web-symbolic", &backend.name());
                pill.set_text("LIVE");
                let select = select.clone();
                button.connect_clicked(move |_| select(i));
                devices_box.append(&button);
            }
            if backends.is_empty() {
                let none = ui::label("No camera connected", "row-hint");
                none.set_margin_start(12);
                none.set_margin_top(4);
                devices_box.append(&none);
            }
            select(index);
            if let Some(err) = error {
                report(&err);
            }
        })
    };

    {
        let load = load.clone();
        refresh.connect_clicked(move |_| load());
    }
    {
        let (app, report) = (app.clone(), report.clone());
        reset_all.connect_clicked(move |_| {
            let (backend, panel) = {
                let state = app.borrow();
                (state.current.clone(), state.panel.clone())
            };
            let Some(backend) = backend else { return };
            let defaults = match backend.controls() {
                Ok(controls) => Settings {
                    product: backend.title(),
                    values: controls.iter().map(|c| (settings::key_id(&c.key), c.default)).collect(),
                },
                Err(err) => return report(&format!("Cannot read the camera's controls: {err}")),
            };
            match settings::apply(&defaults, || backend.controls(), |k, v| backend.set(k, v)) {
                Ok(result) if result.failed.is_empty() => report("All controls set to the camera's defaults"),
                Ok(result) => report(&format!("Defaults set, except: {}", result.summary())),
                Err(err) => report(&format!("Cannot reset the controls: {err}")),
            }
            if let Some(panel) = panel {
                panel.refresh();
            }
            if let Err(err) = save_now(backend.as_ref()) {
                report(&format!("Cannot save the settings: {err}"));
            }
        });
    }
    {
        // Notices cameras being plugged in or out; a camera coming back gets
        // its settings restored by `select`.
        let (app, load) = (Rc::downgrade(&app), load.clone());
        glib::timeout_add_seconds_local(2, move || {
            let Some(state) = app.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if state.borrow().recording.is_some() {
                return glib::ControlFlow::Continue;
            }
            let changed = state.borrow().known_ids != camera_ids();
            if changed {
                load();
            }
            glib::ControlFlow::Continue
        });
    }
    {
        let app = app.clone();
        window.connect_close_request(move |window| {
            let mut state = app.borrow_mut();
            if let Some(pending) = state.save_pending.take() {
                pending.remove();
                if let Some(backend) = &state.current {
                    let _ = save_now(backend.as_ref());
                }
            }
            if let Some(recording) = state.recording.take() {
                // Complete the file before closing.
                recording.timer.remove();
                if let Some(preview) = state.preview.take() {
                    let window = window.clone();
                    preview.finish(move || window.destroy());
                    return glib::Propagation::Stop;
                }
            }
            state.preview = None;
            glib::Propagation::Proceed
        });
    }

    // Recording: restart the video with a recording branch; to stop, end the
    // stream so the file is completed, then restart the plain preview.
    {
        let (app, config, report, start_video, record_label, devices_box, refresh, rec_chip, pill) = (
            app.clone(),
            config.clone(),
            report.clone(),
            start_video.clone(),
            record_label.clone(),
            devices_box.clone(),
            refresh.clone(),
            rec_chip.clone(),
            chrome.recording_pill.clone(),
        );
        record.connect_toggled(move |button| {
            let mut state = app.borrow_mut();
            if button.is_active() == state.recording.is_some() {
                return;
            }
            let Some(backend) = state.current.clone() else {
                drop(state);
                button.set_active(false);
                return report("No camera to record from");
            };
            if button.is_active() {
                let Some(encoder) = recording::choose_encoder(preview::has_element) else {
                    drop(state);
                    button.set_active(false);
                    return report(
                        "No H.264 encoder found: install gst-plugins-ugly (x264) or gst-plugins-bad (VA-API, OpenH264)",
                    );
                };
                let dir = config.borrow().recordings_dir();
                if let Err(err) = std::fs::create_dir_all(&dir) {
                    drop(state);
                    button.set_active(false);
                    return report(&format!("Cannot create {}: {err}", dir.display()));
                }
                let stamp = glib::DateTime::now_local()
                    .and_then(|now| now.format("%Y-%m-%d %H-%M-%S"))
                    .map(|s| s.to_string())
                    .unwrap_or_else(|_| "recording".into());
                let path = recording::file_name(&dir, &stamp);
                let branch = recording::branch(&encoder, preview::has_element("h264parse"), &path);
                state.preview = None;
                state.preview = start_video(backend.as_ref(), Some(branch));
                if state.preview.is_none() {
                    state.preview = start_video(backend.as_ref(), None);
                    drop(state);
                    button.set_active(false);
                    return;
                }
                let started = Instant::now();
                record_label.set_text("Stop · 0:00");
                rec_chip.set_text("● 0:00");
                rec_chip.set_visible(true);
                pill.set_visible(true);
                let (label, chip) = (record_label.clone(), rec_chip.clone());
                let timer = glib::timeout_add_seconds_local(1, move || {
                    let elapsed = recording::format_duration(started.elapsed().as_secs());
                    label.set_text(&format!("Stop · {elapsed}"));
                    chip.set_text(&format!("● {elapsed}"));
                    glib::ControlFlow::Continue
                });
                report(&format!(
                    "Recording to {} ({}, {})",
                    path.display(),
                    encoder.factory,
                    if encoder.hardware { "hardware" } else { "software" }
                ));
                state.recording = Some(Recording { path, timer });
                button.add_css_class("rec");
                devices_box.set_sensitive(false);
                refresh.set_sensitive(false);
            } else {
                let recording = state.recording.take().expect("checked above");
                recording.timer.remove();
                button.remove_css_class("rec");
                button.set_sensitive(false);
                record_label.set_text("Saving…");
                let Some(preview) = state.preview.take() else { return };
                let (app, report, start_video, button, record_label, devices_box, refresh, rec_chip, pill) = (
                    app.clone(),
                    report.clone(),
                    start_video.clone(),
                    button.clone(),
                    record_label.clone(),
                    devices_box.clone(),
                    refresh.clone(),
                    rec_chip.clone(),
                    pill.clone(),
                );
                preview.finish(move || {
                    report(&format!("Saved {}", recording.path.display()));
                    let mut state = app.borrow_mut();
                    if let Some(backend) = state.current.clone() {
                        state.preview = start_video(backend.as_ref(), None);
                    }
                    record_label.set_text("Record");
                    rec_chip.set_visible(false);
                    pill.set_visible(false);
                    button.set_sensitive(true);
                    devices_box.set_sensitive(true);
                    refresh.set_sensitive(true);
                });
            }
        });
    }

    let start_section = match args.section.as_str() {
        "exposure" => Section::Exposure,
        "elgato" => Section::Elgato,
        "recording" => Section::Recording,
        _ => Section::Image,
    };
    app.borrow_mut().section = Some(start_section);
    load();
    show(if args.page == "prompter" { None } else { Some(start_section) });
    window.present();

    if args.present || args.screenshot_presentation.is_some() {
        let page = prompter_page.clone();
        glib::timeout_add_seconds_local_once(2, move || page.set_presenting(true));
    }
    if let Some(path) = args.screenshot_presentation.clone() {
        let (page, application) = (prompter_page.clone(), application.clone());
        glib::timeout_add_seconds_local_once(6, move || match page.presentation_view() {
            Some(view) => webkit6::prelude::WebViewExt::snapshot(
                &view,
                webkit6::SnapshotRegion::Visible,
                webkit6::SnapshotOptions::NONE,
                None::<&gio::Cancellable>,
                move |result| {
                    match result.map(|texture| texture.save_to_png(&path)) {
                        Ok(Ok(())) => eprintln!("elcat-studio: saved {}", path.display()),
                        _ => eprintln!("elcat-studio: presentation screenshot failed"),
                    }
                    application.quit();
                },
            ),
            None => {
                eprintln!("elcat-studio: no presentation window (is Elgato Studio.app configured?)");
                application.quit();
            }
        });
    }

    if let Some(seconds) = args.record_test {
        let (record, application, app) = (record.clone(), application.clone(), app.clone());
        glib::timeout_add_seconds_local_once(1, move || {
            record.set_active(true);
            let record = record.clone();
            glib::timeout_add_seconds_local_once(seconds as u32, move || {
                record.set_active(false);
                // Quit once the recording is saved and the button is usable again.
                glib::timeout_add_local(Duration::from_millis(100), move || {
                    if record.is_sensitive() && app.borrow().recording.is_none() {
                        application.quit();
                        return glib::ControlFlow::Break;
                    }
                    glib::ControlFlow::Continue
                });
            });
        });
    }

    if let Some(path) = args.screenshot.clone() {
        // Watch the window from the start: a paintable made later has no
        // frame of the widget to give back.
        let paintable = gtk::WidgetPaintable::new(Some(&window));
        let (window, application) = (window.clone(), application.clone());
        glib::timeout_add_seconds_local_once(3, move || {
            match save_screenshot(&window, &paintable, &path) {
                Ok(()) => eprintln!("elcat-studio: saved {}", path.display()),
                Err(err) => eprintln!("elcat-studio: screenshot failed: {err}"),
            }
            application.quit();
        });
    }
}

/// Renders the window into a PNG.
fn save_screenshot(
    window: &gtk::ApplicationWindow,
    paintable: &gtk::WidgetPaintable,
    path: &std::path::Path,
) -> Result<(), String> {
    let (width, height) = (window.width() as f64, window.height() as f64);
    let snapshot = gtk::Snapshot::new();
    paintable.snapshot(&snapshot, width, height);
    let node = snapshot.to_node().ok_or("nothing to render")?;
    let renderer = window.renderer().ok_or("no renderer")?;
    let texture = renderer.render_texture(node, None);
    texture.save_to_png(path).map_err(|e| e.to_string())
}
