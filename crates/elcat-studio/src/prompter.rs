//! The Prompter page: a script library (in the window's sidebar), Elgato's
//! script editor, a live preview and the presentation controls, and a
//! presentation window running Elgato's teleprompter renderer.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gtk4 as gtk;
use gtk4::prelude::*;
use gtk4::{gdk, gio, glib};
use prompter_host::bridge::{self, renderer};
use prompter_host::bundle::{self, WebApp};
use prompter_host::view::PrompterView;
use serde_json::Value;
use webkit6::prelude::WebViewExt;

use crate::config::{Config, PrompterPrefs};
use crate::scripts::{self, Script};
use crate::ui::{self, Stepper};

/// How much smaller the preview renders than the presentation.
const PREVIEW_ZOOM: f64 = 0.42;

/// A renderer view and whether its API is ready.
struct Renderer {
    view: Rc<PrompterView>,
    ready: bool,
}

#[derive(Default)]
struct State {
    editor: Option<Rc<PrompterView>>,
    editor_ready: bool,
    preview: Option<Renderer>,
    presentation: Option<(gtk::Window, Renderer)>,
    scripts: Vec<Script>,
    current: Option<PathBuf>,
    markdown: String,
    save_pending: Option<glib::SourceId>,
}

/// Widgets the page's handlers update.
#[derive(Clone)]
struct Ui {
    window: gtk::ApplicationWindow,
    list: gtk::ListBox,
    header: Rc<ui::Header>,
    present: gtk::ToggleButton,
    displays: gtk::DropDown,
    play: gtk::Button,
    progress: gtk::ProgressBar,
    speed: Rc<Stepper>,
    report: Rc<dyn Fn(&str)>,
    config: Rc<RefCell<Config>>,
    state: Rc<RefCell<State>>,
}

/// The page: its content, the library for the window's sidebar, and the
/// handles the main window and tests use.
pub struct PrompterPage {
    pub content: gtk::Stack,
    /// The script library; empty until Elgato Studio is configured.
    pub sidebar: gtk::Box,
    present: Rc<RefCell<Option<gtk::ToggleButton>>>,
    state: Rc<RefCell<State>>,
}

impl PrompterPage {
    pub fn new(window: &gtk::ApplicationWindow, config: Rc<RefCell<Config>>, report: Rc<dyn Fn(&str)>) -> PrompterPage {
        let content = gtk::Stack::new();
        let sidebar = gtk::Box::new(gtk::Orientation::Vertical, 6);
        sidebar.set_vexpand(true);
        let page = PrompterPage {
            content: content.clone(),
            sidebar: sidebar.clone(),
            present: Rc::default(),
            state: Rc::default(),
        };

        let (setup, choose) = setup_page();
        content.add_named(&setup, Some("setup"));

        let build_main = {
            let (content, sidebar, window, config, report, present, state) = (
                content.clone(),
                sidebar.clone(),
                window.clone(),
                config.clone(),
                report.clone(),
                page.present.clone(),
                page.state.clone(),
            );
            move |app: PathBuf| -> Result<(), String> {
                let editor_root =
                    bundle::find_wwwroot(&app, WebApp::Editor).ok_or("no Prompter script editor in that folder")?;
                let renderer_root =
                    bundle::find_wwwroot(&app, WebApp::Renderer).ok_or("no Prompter renderer in that folder")?;
                if content.child_by_name("main").is_none() {
                    let button = main_page(
                        &window,
                        &content,
                        &sidebar,
                        config.clone(),
                        report.clone(),
                        state.clone(),
                        editor_root,
                        renderer_root,
                    );
                    *present.borrow_mut() = Some(button);
                }
                content.set_visible_child_name("main");
                Ok(())
            }
        };

        let configured = config.borrow().elgato_app.clone();
        if let Some(app) = configured {
            if let Err(err) = build_main(app) {
                report(&format!("Prompter: {err}"));
            }
        }

        let (window, config, report) = (window.clone(), config.clone(), report.clone());
        choose.connect_clicked(move |_| {
            let dialog = gtk::FileDialog::builder().title("Choose Elgato Studio.app").modal(true).build();
            let (config, report, build_main) = (config.clone(), report.clone(), build_main.clone());
            dialog.select_folder(Some(&window), None::<&gio::Cancellable>, move |result| {
                let Some(path) = result.ok().and_then(|f| f.path()) else {
                    return;
                };
                match build_main(path.clone()) {
                    Ok(()) => {
                        config.borrow_mut().elgato_app = Some(path);
                        if let Err(err) = config.borrow().save() {
                            report(&format!("Cannot save the preferences: {err}"));
                        }
                    }
                    Err(err) => report(&format!("{}: {err}", path.display())),
                }
            });
        });
        page
    }

    /// Opens or closes the presentation window.
    pub fn set_presenting(&self, on: bool) {
        if let Some(button) = self.present.borrow().as_ref() {
            button.set_active(on);
        }
    }

    /// The renderer of the open presentation window, once it is ready.
    pub fn presentation_view(&self) -> Option<webkit6::WebView> {
        let state = self.state.borrow();
        state.presentation.as_ref().filter(|(_, r)| r.ready).map(|(_, r)| r.view.web_view.clone())
    }
}

/// The page shown until the user picks their copy of Elgato Studio.
fn setup_page() -> (gtk::Box, gtk::Button) {
    let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    page.set_valign(gtk::Align::Center);
    page.set_halign(gtk::Align::Center);
    let (card, rows) = ui::card("Prompter");
    card.set_width_request(520);
    let title = ui::label("Uses Elgato Studio's editor and teleprompter", "page-title");
    title.set_wrap(true);
    let text = ui::label(
        "Choose your copy of “Elgato Studio.app” (extract it from the DMG with “7z x”). \
         Nothing is copied: the app reads it where it is.",
        "row-hint",
    );
    text.set_wrap(true);
    let button = ui::pill("Choose Elgato Studio.app…", "filled");
    button.set_halign(gtk::Align::Start);
    rows.append(&title);
    rows.append(&text);
    rows.append(&button);
    page.append(&card);
    (page, button)
}

#[allow(clippy::too_many_arguments)]
fn main_page(
    window: &gtk::ApplicationWindow,
    content: &gtk::Stack,
    sidebar: &gtk::Box,
    config: Rc<RefCell<Config>>,
    report: Rc<dyn Fn(&str)>,
    state: Rc<RefCell<State>>,
    editor_root: PathBuf,
    renderer_root: PathBuf,
) -> gtk::ToggleButton {
    let prefs = config.borrow().prompter;

    // Sidebar: the library.
    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::Single);
    list.add_css_class("library");
    let scroller = gtk::ScrolledWindow::new();
    scroller.set_hscrollbar_policy(gtk::PolicyType::Never);
    scroller.set_vexpand(true);
    scroller.set_child(Some(&list));
    let new = ui::pill("+ New script", "outline");
    sidebar.append(&ui::section_label("Library"));
    sidebar.append(&scroller);
    sidebar.append(&new);

    // Header.
    let header = Rc::new(ui::Header::new());
    let delete = ui::pill("Delete", "ghost");
    let present = gtk::ToggleButton::with_label("Present");
    present.add_css_class("pill");
    present.add_css_class("filled");
    present.set_valign(gtk::Align::Center);
    present.set_tooltip_text(Some("Show the script in the teleprompter window"));
    header.actions.append(&delete);
    header.actions.append(&present);

    // Editor.
    let editor_card = gtk::Box::new(gtk::Orientation::Vertical, 0);
    editor_card.add_css_class("editor-card");
    editor_card.set_overflow(gtk::Overflow::Hidden);
    editor_card.set_hexpand(true);

    // Right column: preview, transport, display.
    let preview_frame = gtk::AspectFrame::new(0.5, 0.0, 1024.0 / 600.0, false);
    preview_frame.add_css_class("preview-card");
    preview_frame.set_overflow(gtk::Overflow::Hidden);
    let preview_overlay = gtk::Overlay::new();
    let preview_badge = gtk::Label::new(Some("PREVIEW"));
    preview_badge.add_css_class("status-pill");
    preview_badge.set_halign(gtk::Align::End);
    preview_badge.set_valign(gtk::Align::End);
    preview_badge.set_margin_end(10);
    preview_badge.set_margin_bottom(10);
    preview_overlay.add_overlay(&preview_badge);
    preview_frame.set_child(Some(&preview_overlay));

    let (transport, transport_rows) = ui::card("Transport");
    let restart = gtk::Button::from_icon_name("media-skip-backward-symbolic");
    restart.add_css_class("round");
    restart.add_css_class("small");
    restart.set_tooltip_text(Some("Back to the start (Home)"));
    let play = gtk::Button::from_icon_name("media-playback-start-symbolic");
    play.add_css_class("round");
    play.add_css_class("big");
    play.set_tooltip_text(Some("Start or pause scrolling (Space)"));
    let progress = gtk::ProgressBar::new();
    progress.add_css_class("progress");
    progress.set_hexpand(true);
    progress.set_valign(gtk::Align::Center);
    let transport_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    transport_row.append(&restart);
    transport_row.append(&play);
    transport_row.append(&progress);
    transport_rows.append(&transport_row);

    let (display, display_rows) = ui::card("Display");
    let displays = gtk::DropDown::from_strings(&display_names().iter().map(String::as_str).collect::<Vec<_>>());
    displays.add_css_class("mixtap");
    displays.set_valign(gtk::Align::Center);
    let mirror = ui::switch(prefs.mirrored);

    // Width and height of the preview, at the Prompter's 1024 x 600.
    preview_frame.set_size_request(420, 246);
    let column = gtk::Box::new(gtk::Orientation::Vertical, 12);
    column.set_width_request(420);
    // The progress bar expands; do not let that widen the column.
    column.set_hexpand(false);
    column.append(&preview_frame);
    column.append(&transport);
    column.append(&display);

    let body = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    body.set_margin_top(16);
    body.set_margin_bottom(16);
    body.set_margin_start(20);
    body.set_margin_end(20);
    body.set_vexpand(true);
    body.append(&editor_card);
    body.append(&column);
    let main = gtk::Box::new(gtk::Orientation::Vertical, 0);
    main.append(&header.widget);
    main.append(&body);
    content.add_named(&main, Some("main"));

    // The steppers need the shared state, so they come after it.
    let ui_cell: Rc<RefCell<Option<Ui>>> = Rc::default();
    let speed = {
        let ui_cell = ui_cell.clone();
        let (min, max, step) = renderer::SPEED_RANGE;
        Rc::new(Stepper::new(
            prefs.speed as f64,
            (min as f64, max as f64, step as f64),
            |v| format!("{v:.0}"),
            move |v| {
                if let Some(ui) = ui_cell.borrow().as_ref() {
                    set_speed(ui, v as i64);
                }
            },
        ))
    };
    let font_size = {
        let ui_cell = ui_cell.clone();
        let (min, max, step) = renderer::FONT_SIZE_RANGE;
        Stepper::new(
            prefs.font_size as f64,
            (min as f64, max as f64, step as f64),
            |v| format!("{v:.0} pt"),
            move |v| {
                if let Some(ui) = ui_cell.borrow().as_ref() {
                    send_all(ui, &renderer::set_font_size(v as i64));
                    update_prefs(ui, |p| p.font_size = v as i64);
                }
            },
        )
    };
    let rows = [
        (
            ui::setting_row("Speed", Some("10 – 480 · Up and Down while presenting")),
            speed.widget.clone().upcast::<gtk::Widget>(),
        ),
        (ui::setting_row("Size", Some("Text size in points")), font_size.widget.clone().upcast()),
        (ui::setting_row("Mirror", Some("For a beam-splitter teleprompter")), mirror.clone().upcast()),
        (ui::setting_row("Destination", None), displays.clone().upcast()),
    ];
    for (row, control) in rows {
        row.append(&control);
        display_rows.append(&row);
    }

    let ui = Ui {
        window: window.clone(),
        list: list.clone(),
        header: header.clone(),
        present: present.clone(),
        displays,
        play: play.clone(),
        progress,
        speed,
        report,
        config,
        state: state.clone(),
    };
    *ui_cell.borrow_mut() = Some(ui.clone());

    let editor = {
        let ui = ui.clone();
        Rc::new(PrompterView::new(WebApp::Editor, editor_root, move |message, _| on_editor_message(&ui, message)))
    };
    editor.web_view.set_hexpand(true);
    editor.web_view.set_vexpand(true);
    editor_card.append(&editor.web_view);
    state.borrow_mut().editor = Some(editor);

    let preview = {
        let ui = ui.clone();
        Rc::new(PrompterView::new(WebApp::Renderer, renderer_root.clone(), move |message, _| {
            if message.is("API_READY") {
                if let Some(preview) = ui.state.borrow_mut().preview.as_mut() {
                    preview.ready = true;
                }
                let markdown = ui.state.borrow().markdown.clone();
                configure_renderer(&ui, false, &markdown);
            }
        }))
    };
    preview.web_view.set_zoom_level(PREVIEW_ZOOM);
    preview.web_view.set_can_target(false);
    preview_overlay.set_child(Some(&preview.web_view));
    state.borrow_mut().preview = Some(Renderer { view: preview, ready: false });

    {
        let ui = ui.clone();
        list.connect_row_selected(move |_, row| {
            let Some(row) = row else { return };
            let path = ui.state.borrow().scripts.get(row.index() as usize).map(|s| s.path.clone());
            if let Some(path) = path {
                open_script(&ui, path);
            }
        });
    }
    {
        let ui = ui.clone();
        new.connect_clicked(move |_| match scripts::create(&scripts::default_dir(), &stamp(), scripts::TEMPLATE) {
            Ok(path) => reload_list(&ui, Some(path)),
            Err(err) => (ui.report)(&format!("Cannot create a script: {err}")),
        });
    }
    {
        let ui = ui.clone();
        delete.connect_clicked(move |_| confirm_delete(&ui));
    }
    {
        let ui = ui.clone();
        present.connect_toggled(move |button| {
            if button.is_active() {
                button.set_label("Stop presenting");
                open_presentation(&ui, renderer_root.clone());
            } else {
                button.set_label("Present");
                let presentation = ui.state.borrow_mut().presentation.take();
                if let Some((window, _)) = presentation {
                    window.destroy();
                }
                set_playing(&ui, false);
            }
        });
    }
    {
        let ui = ui.clone();
        play.connect_clicked(move |_| send_presentation(&ui, &renderer::toggle()));
    }
    {
        let ui = ui.clone();
        restart.connect_clicked(move |_| {
            send_presentation(&ui, &renderer::restart());
            ui.progress.set_fraction(0.0);
        });
    }
    {
        let ui = ui.clone();
        mirror.connect_active_notify(move |switch| {
            let on = switch.is_active();
            send_all(&ui, &renderer::set_mirrored(on));
            update_prefs(&ui, |p| p.mirrored = on);
        });
    }

    reload_list(&ui, None);
    present
}

fn stamp() -> String {
    glib::DateTime::now_local()
        .and_then(|now| now.format("%Y-%m-%d %H-%M-%S"))
        .map(|s| s.to_string())
        .unwrap_or_else(|_| "new".into())
}

/// "Window", then one entry per connected display.
fn display_names() -> Vec<String> {
    let mut names = vec!["Window".to_string()];
    for monitor in monitors() {
        let geometry = monitor.geometry();
        let name = monitor
            .description()
            .or_else(|| monitor.model())
            .or_else(|| monitor.connector())
            .map(|s| s.to_string())
            .unwrap_or_else(|| "Display".into());
        names.push(format!("{name} ({}×{})", geometry.width(), geometry.height()));
    }
    names
}

fn monitors() -> Vec<gdk::Monitor> {
    let Some(display) = gdk::Display::default() else {
        return Vec::new();
    };
    let model = display.monitors();
    (0..model.n_items()).filter_map(|i| model.item(i).and_downcast::<gdk::Monitor>()).collect()
}

/// A library row: the title over its length and reading time.
fn library_row(script: &Script) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let title = ui::label(&script.title, "row-title");
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    row.append(&title);
    row.append(&ui::label(&scripts::describe(script.words), "row-hint"));
    row
}

/// Rebuilds the script list, creating a first script if there is none, and
/// selects `select` (or the first script).
fn reload_list(ui: &Ui, select: Option<PathBuf>) {
    let dir = scripts::default_dir();
    let mut found = scripts::list(&dir);
    if found.is_empty() {
        match scripts::create(&dir, &stamp(), scripts::TEMPLATE) {
            Ok(_) => found = scripts::list(&dir),
            Err(err) => (ui.report)(&format!("Cannot create a script: {err}")),
        }
    }
    while let Some(row) = ui.list.row_at_index(0) {
        ui.list.remove(&row);
    }
    for script in &found {
        ui.list.append(&library_row(script));
    }
    let index = select.and_then(|path| found.iter().position(|s| s.path == path)).unwrap_or(0);
    ui.state.borrow_mut().scripts = found;
    if let Some(row) = ui.list.row_at_index(index as i32) {
        ui.list.select_row(Some(&row));
    }
}

fn show_header(ui: &Ui, saved: bool) {
    let state = ui.state.borrow();
    let title = state
        .current
        .as_ref()
        .and_then(|p| state.scripts.iter().find(|s| &s.path == p))
        .map(|s| s.title.clone())
        .unwrap_or_else(|| "Script".into());
    let words = scripts::describe(scripts::word_count(&state.markdown));
    ui.header.set(
        &title,
        if saved { "Script · saved" } else { "Script · editing" },
        &format!("{words} · {}", crate::ui::tilde(&scripts::default_dir())),
    );
}

fn open_script(ui: &Ui, path: PathBuf) {
    flush_save(ui);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) => return (ui.report)(&format!("Cannot read {}: {err}", path.display())),
    };
    let (editor, ready) = {
        let mut state = ui.state.borrow_mut();
        state.current = Some(path);
        state.markdown = text.clone();
        (state.editor.clone(), state.editor_ready)
    };
    if let (Some(editor), true) = (editor, ready) {
        editor.eval(&bridge::editor_load_markdown(&text));
    }
    send_all(ui, &renderer::set_script(&text));
    ui.progress.set_fraction(0.0);
    show_header(ui, true);
}

fn confirm_delete(ui: &Ui) {
    let Some(path) = ui.state.borrow().current.clone() else {
        return;
    };
    let title = ui.state.borrow().scripts.iter().find(|s| s.path == path).map(|s| s.title.clone()).unwrap_or_default();
    let dialog = gtk::AlertDialog::builder()
        .message(format!("Delete “{title}”?"))
        .detail("The script file is removed.")
        .buttons(["Cancel", "Delete"])
        .cancel_button(0)
        .default_button(0)
        .build();
    let ui = ui.clone();
    dialog.choose(Some(&ui.window.clone()), None::<&gio::Cancellable>, move |choice| {
        if choice != Ok(1) {
            return;
        }
        if let Err(err) = std::fs::remove_file(&path) {
            return (ui.report)(&format!("Cannot delete {}: {err}", path.display()));
        }
        ui.state.borrow_mut().current = None;
        reload_list(&ui, None);
    });
}

fn on_editor_message(ui: &Ui, message: &bridge::Message) {
    match message.kind.as_deref() {
        Some("READY") => {
            let (editor, text) = {
                let mut state = ui.state.borrow_mut();
                state.editor_ready = true;
                (state.editor.clone(), state.markdown.clone())
            };
            if let Some(editor) = editor {
                editor.eval(&bridge::editor_set_theme(crate::theme::is_dark()));
                editor.eval(&bridge::editor_load_markdown(&text));
            }
        }
        Some("CONTENT_PATCH") => {
            let Some(content) = message.payload.get("content").and_then(Value::as_str) else {
                return;
            };
            let changed = ui.state.borrow().markdown != content;
            if changed {
                ui.state.borrow_mut().markdown = content.to_string();
                show_header(ui, false);
                schedule_save(ui);
            }
        }
        Some("PRESENT") => ui.present.set_active(true),
        _ => {}
    }
}

/// Saves the current script, and updates the renderers, shortly after the
/// last edit.
fn schedule_save(ui: &Ui) {
    let mut state = ui.state.borrow_mut();
    if let Some(pending) = state.save_pending.take() {
        pending.remove();
    }
    let ui_later = ui.clone();
    state.save_pending = Some(glib::timeout_add_local_once(Duration::from_millis(800), move || {
        ui_later.state.borrow_mut().save_pending = None;
        save_current(&ui_later);
    }));
}

fn flush_save(ui: &Ui) {
    let pending = ui.state.borrow_mut().save_pending.take();
    if let Some(pending) = pending {
        pending.remove();
        save_current(ui);
    }
}

fn save_current(ui: &Ui) {
    let (path, markdown) = {
        let state = ui.state.borrow();
        (state.current.clone(), state.markdown.clone())
    };
    let Some(path) = path else { return };
    if let Err(err) = scripts::save(&path, &markdown) {
        return (ui.report)(&format!("Cannot save the script: {err}"));
    }
    // Keep the library row in step with the text.
    let index = ui.state.borrow().scripts.iter().position(|s| s.path == path);
    if let Some(index) = index {
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let script = Script { title: scripts::title(&markdown, &stem), words: scripts::word_count(&markdown), path };
        if let Some(row) = ui.list.row_at_index(index as i32) {
            row.set_child(Some(&library_row(&script)));
        }
        ui.state.borrow_mut().scripts[index] = script;
    }
    send_all(ui, &renderer::set_script(&markdown));
    show_header(ui, true);
}

/// Sends JavaScript to the preview and to the presentation, when ready.
fn send_all(ui: &Ui, script: &str) {
    let views: Vec<Rc<PrompterView>> = {
        let state = ui.state.borrow();
        state
            .preview
            .iter()
            .chain(state.presentation.iter().map(|(_, r)| r))
            .filter(|r| r.ready)
            .map(|r| r.view.clone())
            .collect()
    };
    for view in views {
        view.eval(script);
    }
}

/// Sends JavaScript to the presentation only (playback).
fn send_presentation(ui: &Ui, script: &str) {
    let view = {
        let state = ui.state.borrow();
        state.presentation.as_ref().filter(|(_, r)| r.ready).map(|(_, r)| r.view.clone())
    };
    if let Some(view) = view {
        view.eval(script);
    }
}

/// Applies the script and preferences to a renderer that just became ready.
fn configure_renderer(ui: &Ui, presentation: bool, markdown: &str) {
    let prefs: PrompterPrefs = ui.config.borrow().prompter;
    let calls = [
        renderer::set_script(markdown),
        renderer::set_speed(prefs.speed),
        renderer::set_font_size(prefs.font_size),
        renderer::set_mirrored(prefs.mirrored),
    ];
    let view = {
        let state = ui.state.borrow();
        if presentation {
            state.presentation.as_ref().map(|(_, r)| r.view.clone())
        } else {
            state.preview.as_ref().map(|r| r.view.clone())
        }
    };
    if let Some(view) = view {
        for call in calls {
            view.eval(&call);
        }
    }
}

fn set_speed(ui: &Ui, speed: i64) {
    send_all(ui, &renderer::set_speed(speed));
    update_prefs(ui, |p| p.speed = speed);
}

fn set_playing(ui: &Ui, playing: bool) {
    ui.play.set_icon_name(if playing { "media-playback-pause-symbolic" } else { "media-playback-start-symbolic" });
}

fn update_prefs(ui: &Ui, change: impl FnOnce(&mut PrompterPrefs)) {
    change(&mut ui.config.borrow_mut().prompter);
    if let Err(err) = ui.config.borrow().save() {
        (ui.report)(&format!("Cannot save the preferences: {err}"));
    }
}

fn open_presentation(ui: &Ui, root: PathBuf) {
    if ui.state.borrow().presentation.is_some() {
        return;
    }
    let ui_messages = ui.clone();
    let view = Rc::new(PrompterView::new(WebApp::Renderer, root, move |message, _| {
        let ui = &ui_messages;
        match message.kind.as_deref() {
            Some("API_READY") => {
                if let Some((_, renderer)) = ui.state.borrow_mut().presentation.as_mut() {
                    renderer.ready = true;
                }
                let markdown = ui.state.borrow().markdown.clone();
                configure_renderer(ui, true, &markdown);
            }
            Some("STATE_CHANGED") => {
                set_playing(ui, message.payload.get("playing").and_then(Value::as_bool).unwrap_or(false));
            }
            Some("SCROLL_STATE") => {
                let number = |key| message.payload.get(key).and_then(Value::as_f64).unwrap_or(0.0);
                let travel = number("contentHeight") - number("viewportHeight");
                if travel > 0.0 {
                    ui.progress.set_fraction((number("translateY").abs() / travel).clamp(0.0, 1.0));
                }
            }
            _ => {}
        }
    }));

    let window =
        gtk::Window::builder().title("Prompter").default_width(1024).default_height(600).child(&view.web_view).build();
    window.add_css_class("elcat");
    window.add_css_class("presentation");

    let keys = gtk::EventControllerKey::new();
    {
        let ui = ui.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            let step = renderer::SPEED_RANGE.2 as f64;
            let (min, max, _) = renderer::SPEED_RANGE;
            let nudge = |delta: f64| {
                let speed = (ui.speed.value() + delta).clamp(min as f64, max as f64);
                ui.speed.set_value(speed);
                set_speed(&ui, speed as i64);
            };
            match key {
                gdk::Key::space => send_presentation(&ui, &renderer::toggle()),
                gdk::Key::Home => send_presentation(&ui, &renderer::restart()),
                gdk::Key::Page_Down => send_presentation(&ui, &renderer::next_paragraph()),
                gdk::Key::Page_Up => send_presentation(&ui, &renderer::previous_paragraph()),
                gdk::Key::Up => nudge(step),
                gdk::Key::Down => nudge(-step),
                gdk::Key::Escape => ui.present.set_active(false),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
    }
    window.add_controller(keys);
    {
        let ui = ui.clone();
        window.connect_close_request(move |_| {
            ui.state.borrow_mut().presentation = None;
            ui.present.set_active(false);
            set_playing(&ui, false);
            glib::Propagation::Proceed
        });
    }

    let selected = ui.displays.selected() as usize;
    if selected > 0 {
        if let Some(monitor) = monitors().get(selected - 1) {
            window.fullscreen_on_monitor(monitor);
        }
    }
    ui.state.borrow_mut().presentation = Some((window.clone(), Renderer { view, ready: false }));
    window.present();
}
