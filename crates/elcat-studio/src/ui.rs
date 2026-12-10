//! Building blocks in the style of Mixtap3's `Core/Components`: cards,
//! setting rows, sidebar navigation, segmented controls, steppers and pill
//! buttons. Their look is in `style.css`.

use std::cell::Cell;
use std::rc::Rc;

use gtk4 as gtk;
use gtk4::prelude::*;

pub fn label(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class(class);
    label.set_xalign(0.0);
    label
}

/// An uppercase section label (`SidebarSectionLabel`).
pub fn section_label(text: &str) -> gtk::Label {
    label(&text.to_uppercase(), "section-label")
}

/// A card (`Card`) with an uppercase title; returns the card and the box
/// its rows go in.
pub fn card(title: &str) -> (gtk::Box, gtk::Box) {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 12);
    card.add_css_class("card");
    card.append(&label(&title.to_uppercase(), "card-title"));
    let rows = gtk::Box::new(gtk::Orientation::Vertical, 12);
    card.append(&rows);
    (card, rows)
}

/// A setting row (`SettingRowTemplate`): title and hint on the left, the
/// control on the right.
pub fn setting_row(title: &str, hint: Option<&str>) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    let title = label(title, "row-title");
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    text.append(&title);
    if let Some(hint) = hint {
        let hint = label(hint, "row-hint");
        hint.set_wrap(true);
        hint.set_max_width_chars(40);
        text.append(&hint);
    }
    row.append(&text);
    row
}

/// A pill button (`ThemedButton`): `outline`, `filled` or `ghost`.
pub fn pill(text: &str, kind: &str) -> gtk::Button {
    let button = gtk::Button::with_label(text);
    button.add_css_class("pill");
    button.add_css_class(kind);
    button.set_valign(gtk::Align::Center);
    button
}

/// A small pill showing a status, such as LIVE or REC.
pub fn status_pill(text: &str) -> gtk::Label {
    let pill = gtk::Label::new(Some(text));
    pill.add_css_class("status-pill");
    pill.set_valign(gtk::Align::Center);
    pill
}

/// A sidebar navigation row (`SidebarNavRow`) with an icon, a label and an
/// optional status pill; returns the button and the pill.
pub fn nav_row(icon: &str, text: &str) -> (gtk::Button, gtk::Label) {
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    content.append(&gtk::Image::from_icon_name(icon));
    let label = gtk::Label::new(Some(text));
    label.set_xalign(0.0);
    label.set_hexpand(true);
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    content.append(&label);
    let pill = status_pill("");
    pill.set_visible(false);
    content.append(&pill);
    let button = gtk::Button::new();
    button.set_child(Some(&content));
    button.add_css_class("nav-row");
    (button, pill)
}

pub fn set_active(button: &impl IsA<gtk::Widget>, active: bool) {
    if active {
        button.add_css_class("active");
    } else {
        button.remove_css_class("active");
    }
}

/// A Mixtap3 slider (`ThemedSlider`): a scale with a vertical handle.
pub fn slider(value: f64, min: f64, max: f64, step: f64) -> gtk::Scale {
    let adjustment = gtk::Adjustment::new(value, min, max, step, step * 10.0, 0.0);
    let scale = gtk::Scale::new(gtk::Orientation::Horizontal, Some(&adjustment));
    scale.add_css_class("mixtap");
    scale.set_draw_value(false);
    scale.set_width_request(150);
    scale.set_valign(gtk::Align::Center);
    scale
}

/// A switch styled like Mixtap3's `SettingToggle`.
pub fn switch(active: bool) -> gtk::Switch {
    let switch = gtk::Switch::new();
    switch.add_css_class("mixtap");
    switch.set_active(active);
    switch.set_valign(gtk::Align::Center);
    switch
}

/// A segmented control (`SettingSegmented`): linked toggle buttons, one
/// active. Returns the box and the buttons in order.
pub fn segmented(labels: &[String]) -> (gtk::Box, Vec<gtk::ToggleButton>) {
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    bar.add_css_class("segmented");
    bar.set_valign(gtk::Align::Center);
    let mut buttons: Vec<gtk::ToggleButton> = Vec::new();
    for text in labels {
        let button = gtk::ToggleButton::with_label(text);
        if let Some(first) = buttons.first() {
            button.set_group(Some(first));
        }
        bar.append(&button);
        buttons.push(button);
    }
    (bar, buttons)
}

/// A stepper (`SettingSpinBox`): `[-] value [+]`.
pub struct Stepper {
    pub widget: gtk::Box,
    value: Rc<Cell<f64>>,
    label: gtk::Label,
    format: Rc<dyn Fn(f64) -> String>,
}

impl Stepper {
    pub fn new(
        value: f64,
        (min, max, step): (f64, f64, f64),
        format: impl Fn(f64) -> String + 'static,
        changed: impl Fn(f64) + 'static,
    ) -> Stepper {
        let widget = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        widget.add_css_class("stepper");
        widget.set_valign(gtk::Align::Center);
        let minus = gtk::Button::with_label("−");
        minus.set_tooltip_text(Some("Less"));
        let plus = gtk::Button::with_label("+");
        plus.set_tooltip_text(Some("More"));
        let format: Rc<dyn Fn(f64) -> String> = Rc::new(format);
        let label = gtk::Label::new(Some(&format(value)));
        label.add_css_class("stepper-value");
        widget.append(&minus);
        widget.append(&label);
        widget.append(&plus);
        let value = Rc::new(Cell::new(value));
        let changed: Rc<dyn Fn(f64)> = Rc::new(changed);
        for (button, direction) in [(&minus, -1.0), (&plus, 1.0)] {
            let (value, label, format, changed) = (value.clone(), label.clone(), format.clone(), changed.clone());
            button.connect_clicked(move |_| {
                let next = (value.get() + direction * step).clamp(min, max);
                if next != value.get() {
                    value.set(next);
                    label.set_text(&format(next));
                    changed(next);
                }
            });
        }
        Stepper { widget, value, label, format }
    }

    pub fn value(&self) -> f64 {
        self.value.get()
    }

    /// Sets the value without calling the change handler.
    pub fn set_value(&self, value: f64) {
        self.value.set(value);
        self.label.set_text(&(self.format)(value));
    }
}

/// A flat icon-only button with a tooltip.
pub fn icon_button(icon: &str, tooltip: &str) -> gtk::Button {
    let button = gtk::Button::from_icon_name(icon);
    button.add_css_class("icon-flat");
    button.set_tooltip_text(Some(tooltip));
    button.set_valign(gtk::Align::Center);
    button
}

/// A page header (`AppHeader`): `Title • KICKER` over a subtitle, with a
/// slot on the right. Returns the header and its title, kicker and subtitle
/// labels and the slot.
pub struct Header {
    pub widget: gtk::WindowHandle,
    pub title: gtk::Label,
    pub kicker: gtk::Label,
    pub subtitle: gtk::Label,
    pub actions: gtk::Box,
}

impl Header {
    pub fn new() -> Header {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        row.add_css_class("content-header");
        let text = gtk::Box::new(gtk::Orientation::Vertical, 4);
        text.set_hexpand(true);
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let title = label("", "page-title");
        let dot = label("•", "title-dot");
        let kicker = label("", "page-kicker");
        kicker.set_ellipsize(gtk::pango::EllipsizeMode::End);
        kicker.set_hexpand(true);
        line.append(&title);
        line.append(&dot);
        line.append(&kicker);
        let subtitle = label("", "page-subtitle");
        subtitle.set_ellipsize(gtk::pango::EllipsizeMode::End);
        text.append(&line);
        text.append(&subtitle);
        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        actions.set_valign(gtk::Align::Center);
        row.append(&text);
        row.append(&actions);
        let widget = gtk::WindowHandle::new();
        widget.set_child(Some(&row));
        Header { widget, title, kicker, subtitle, actions }
    }

    pub fn set(&self, title: &str, kicker: &str, subtitle: &str) {
        self.title.set_text(title);
        self.kicker.set_text(&kicker.to_uppercase());
        self.subtitle.set_text(subtitle);
    }
}

/// A rounded chip with a short fact, under the preview.
pub fn chip(text: &str) -> gtk::Label {
    let chip = gtk::Label::new(Some(text));
    chip.add_css_class("chip");
    chip
}

/// A path with the home folder written as `~`.
pub fn tilde(path: &std::path::Path) -> String {
    let home = gtk4::glib::home_dir();
    match path.strip_prefix(&home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// The horizontal "elcat studio" logo: the `color-dark` version on a dark
/// theme, `color` on a light one.
const LOGO_DARK: &[u8] =
    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/logo/svg/elcat-horizontal-color-dark.svg"));
const LOGO_LIGHT: &[u8] =
    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/logo/svg/elcat-horizontal-color.svg"));
/// Shown width of the logo, in pixels.
const LOGO_WIDTH: i32 = 156;

/// The app's logo for the sidebar; the name as text if the SVG cannot be
/// loaded (no SVG loader for gdk-pixbuf).
pub fn logo(dark: bool) -> gtk::Widget {
    let bytes = gtk4::glib::Bytes::from_static(if dark { LOGO_DARK } else { LOGO_LIGHT });
    let stream = gtk4::gio::MemoryInputStream::from_bytes(&bytes);
    // Rendered at three times the shown size, to stay sharp on HiDPI screens.
    let pixbuf = gtk4::gdk_pixbuf::Pixbuf::from_stream_at_scale(
        &stream,
        LOGO_WIDTH * 3,
        -1,
        true,
        None::<&gtk4::gio::Cancellable>,
    );
    match pixbuf {
        Ok(pixbuf) => {
            // A Picture would take the size of the (larger) pixbuf: draw it
            // scaled down into an area of the shown size instead.
            let height = LOGO_WIDTH * pixbuf.height() / pixbuf.width();
            let area = gtk::DrawingArea::new();
            area.set_content_width(LOGO_WIDTH);
            area.set_content_height(height);
            area.set_halign(gtk::Align::Start);
            area.set_accessible_role(gtk::AccessibleRole::Img);
            area.update_property(&[gtk::accessible::Property::Label("elcat studio")]);
            area.add_css_class("app-logo");
            area.set_draw_func(move |_, cr, width, height| {
                use gtk4::gdk::prelude::GdkCairoContextExt;
                cr.scale(width as f64 / pixbuf.width() as f64, height as f64 / pixbuf.height() as f64);
                cr.set_source_pixbuf(&pixbuf, 0.0, 0.0);
                cr.source().set_filter(gtk4::cairo::Filter::Best);
                let _ = cr.paint();
            });
            area.upcast()
        }
        Err(_) => label("ELCAT STUDIO", "app-title").upcast(),
    }
}

/// In a build run from the source tree, finds the app icon there when it is
/// not installed.
pub fn add_icon_search_path() {
    if cfg!(debug_assertions) {
        if let Some(display) = gtk4::gdk::Display::default() {
            let icons = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packaging/linux/icons");
            gtk::IconTheme::for_display(&display).add_search_path(icons);
        }
    }
}
