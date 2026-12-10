//! The control panel: the camera's controls as Mixtap3-style cards, one
//! page per section (Image, Exposure and framing, Elgato).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk4 as gtk;
use gtk4::prelude::*;

use crate::backend::Backend;
use crate::ui;
use elgato_devices::controls::{Control, ControlKey, Display, Group, Kind, LedField};

/// A page of the camera's settings, chosen in the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Image,
    Exposure,
    Elgato,
    Recording,
}

impl Section {
    pub const ALL: [Section; 4] = [Section::Image, Section::Exposure, Section::Elgato, Section::Recording];

    pub fn name(self) -> &'static str {
        match self {
            Section::Image => "image",
            Section::Exposure => "exposure",
            Section::Elgato => "elgato",
            Section::Recording => "recording",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Section::Image => "Image",
            Section::Exposure => "Exposure & framing",
            Section::Elgato => "Elgato",
            Section::Recording => "Recording",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Section::Image => "Colour, detail and anti-flicker",
            Section::Exposure => "Exposure mode, digital zoom and framing",
            Section::Elgato => "The camera's own processing and status light",
            Section::Recording => "H.264 video in fragmented MP4",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Section::Image => "display-brightness-symbolic",
            Section::Exposure => "camera-photo-symbolic",
            Section::Elgato => "starred-symbolic",
            Section::Recording => "media-record-symbolic",
        }
    }
}

const BRIGHTNESS: u32 = 0x0098_0900;
const CONTRAST: u32 = 0x0098_0901;
const SATURATION: u32 = 0x0098_0902;
const HUE: u32 = 0x0098_0903;
const WB_AUTO: u32 = 0x0098_090c;
const GAMMA: u32 = 0x0098_0910;
const GAIN: u32 = 0x0098_0913;
const POWER_LINE: u32 = 0x0098_0918;
const WB_TEMPERATURE: u32 = 0x0098_091a;
const SHARPNESS: u32 = 0x0098_091b;
const BACKLIGHT: u32 = 0x0098_091c;
const AUTO_EXPOSURE: u32 = 0x009a_0901;
const EXPOSURE_TIME: u32 = 0x009a_0902;
const PAN: u32 = 0x009a_0908;
const TILT: u32 = 0x009a_0909;
const FOCUS: u32 = 0x009a_090a;
const ZOOM: u32 = 0x009a_090d;
const FOCUS_AUTO: u32 = 0x009a_090c;

/// The page and card a control goes in.
pub fn placement(control: &Control) -> (Section, &'static str) {
    match (&control.key, control.group) {
        (ControlKey::Led { .. }, _) => (Section::Elgato, "LED"),
        (_, Group::Elgato) => (Section::Elgato, "Processing"),
        (ControlKey::V4l2(id), Group::Image) => match *id {
            BRIGHTNESS | CONTRAST | SATURATION | HUE | GAMMA | WB_AUTO | WB_TEMPERATURE => (Section::Image, "Colour"),
            _ => (Section::Image, "Detail"),
        },
        (ControlKey::V4l2(PAN | TILT | ZOOM | FOCUS | FOCUS_AUTO), _) => (Section::Exposure, "Framing"),
        (ControlKey::V4l2(_), _) => (Section::Exposure, "Exposure"),
        _ => (Section::Exposure, "Exposure"),
    }
}

/// A short explanation under a control's name.
pub fn hint(control: &Control) -> Option<&'static str> {
    Some(match &control.key {
        ControlKey::V4l2(id) => match *id {
            BRIGHTNESS => "Overall lightness",
            CONTRAST => "Difference between lights and shadows",
            SATURATION => "Colour intensity",
            HUE => "Shifts every colour",
            GAMMA => "Mid-tone lightness",
            WB_AUTO => "Turn off to set the temperature",
            WB_TEMPERATURE => "In kelvin; with automatic white balance off",
            GAIN => "Sensor amplification",
            POWER_LINE => "Mains frequency, against flicker",
            SHARPNESS => "Edge enhancement",
            BACKLIGHT => "Brightens a subject in front of a light",
            AUTO_EXPOSURE => "Aperture priority follows the light",
            EXPOSURE_TIME => "Only in manual mode",
            PAN => "Horizontal, within the zoom",
            TILT => "Vertical, within the zoom",
            ZOOM => "Digital crop",
            FOCUS => "Only with autofocus off",
            FOCUS_AUTO => "Keeps the subject sharp",
            _ => return None,
        },
        ControlKey::Led { field: LedField::Mode, .. } => "The camera's status light",
        ControlKey::Led { field: LedField::Brightness, .. } => "With the light on",
        ControlKey::Vendor { .. } => match control.label.as_str() {
            "Noise reduction (2D)" => "Smooths grain frame by frame",
            "Noise reduction (3D)" => "Uses several frames; best in low light",
            "Exposure metering" => "The area exposure follows",
            _ => return None,
        },
    })
}

/// Shorter menu labels: "Aperture Priority Mode" → "Aperture Priority".
fn short_label(text: &str) -> String {
    text.strip_suffix(" Mode").unwrap_or(text).to_string()
}

/// The widget that edits one control.
enum Editor {
    /// A slider and the label showing its value.
    Scale(gtk::Scale, gtk::Label, Display),
    Switch(gtk::Switch),
    /// Segmented buttons and the menu index of each.
    Segmented(Vec<gtk::ToggleButton>, Vec<u32>),
    /// A drop-down and the menu index of each of its entries.
    Menu(gtk::DropDown, Vec<u32>),
}

struct Row {
    key: ControlKey,
    editor: Editor,
    reset: gtk::Button,
    container: gtk::Box,
}

/// The settings pages for one backend.
pub struct Panel {
    /// One scrolled page per section, named by [`Section::name`]
    /// (Recording is added by the window).
    pub stack: gtk::Stack,
    rows: Rc<RefCell<Vec<Row>>>,
    /// Set while widgets are updated from the device, to ignore their signals.
    updating: Rc<Cell<bool>>,
    backend: Rc<dyn Backend>,
    report: Rc<dyn Fn(&str)>,
}

impl Panel {
    /// `report` shows a status or error line; `changed` runs after every
    /// value the user sets.
    pub fn new(backend: Rc<dyn Backend>, report: Rc<dyn Fn(&str)>, changed: Rc<dyn Fn()>) -> Panel {
        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        let panel = Panel {
            stack,
            rows: Rc::default(),
            updating: Rc::new(Cell::new(false)),
            backend: backend.clone(),
            report: report.clone(),
        };
        let controls = match backend.controls() {
            Ok(controls) => controls,
            Err(err) => {
                report(&format!("Cannot read the camera's controls: {err}"));
                Vec::new()
            }
        };

        for section in [Section::Image, Section::Exposure, Section::Elgato] {
            let page = gtk::Box::new(gtk::Orientation::Vertical, 12);
            // Cards in order of their first control.
            let mut cards: Vec<(&'static str, gtk::Box)> = Vec::new();
            for control in controls.iter().filter(|c| placement(c).0 == section) {
                let title = placement(control).1;
                let rows_box = match cards.iter().find(|(t, _)| *t == title) {
                    Some((_, rows)) => rows.clone(),
                    None => {
                        let (card, rows) = ui::card(title);
                        page.append(&card);
                        cards.push((title, rows.clone()));
                        rows
                    }
                };
                let row = panel.row(control, &backend, &report, &changed);
                rows_box.append(&row.container);
                panel.rows.borrow_mut().push(row);
            }
            if cards.is_empty() {
                let empty = ui::label("This camera has no controls here.", "row-hint");
                empty.set_margin_top(8);
                page.append(&empty);
            }
            panel.stack.add_named(&scrolled(&page), Some(section.name()));
        }
        panel
    }

    /// Shows the device's current values, after changes made elsewhere.
    pub fn refresh(&self) {
        match self.backend.controls() {
            Ok(controls) => refresh(&self.rows.borrow(), &self.updating, &controls),
            Err(err) => (self.report)(&format!("Cannot read the camera's controls: {err}")),
        }
    }

    fn row(
        &self,
        control: &Control,
        backend: &Rc<dyn Backend>,
        report: &Rc<dyn Fn(&str)>,
        changed: &Rc<dyn Fn()>,
    ) -> Row {
        let container = ui::setting_row(&control.label, hint(control));

        // Applies a value, then re-reads every control: one can enable another.
        let apply: Rc<dyn Fn(i64)> = {
            let (backend, report, key) = (backend.clone(), report.clone(), control.key.clone());
            let (rows, updating, changed) = (self.rows.clone(), self.updating.clone(), changed.clone());
            Rc::new(move |value| {
                if updating.get() {
                    return;
                }
                match backend.set(&key, value) {
                    Ok(()) => changed(),
                    Err(err) => report(&format!("Cannot set the control: {err}")),
                }
                match backend.controls() {
                    Ok(controls) => refresh(&rows.borrow(), &updating, &controls),
                    Err(err) => report(&format!("Cannot read the camera's controls: {err}")),
                }
            })
        };

        let editor = match &control.kind {
            Kind::Integer { min, max, step } => {
                let scale = ui::slider(control.value as f64, *min as f64, *max as f64, *step as f64);
                let value = ui::label(&control.display.format(control.value), "value");
                value.set_width_chars(6);
                value.set_xalign(1.0);
                let (min, step, apply, display, value_label) =
                    (*min, *step, apply.clone(), control.display, value.clone());
                scale.connect_value_changed(move |scale| {
                    let snapped = min + ((scale.value() - min as f64) / step as f64).round() as i64 * step;
                    value_label.set_text(&display.format(snapped));
                    apply(snapped);
                });
                container.append(&scale);
                container.append(&value);
                Editor::Scale(scale, value, control.display)
            }
            Kind::Boolean => {
                let switch = ui::switch(control.value != 0);
                let apply = apply.clone();
                switch.connect_active_notify(move |switch| apply(i64::from(switch.is_active())));
                container.append(&switch);
                Editor::Switch(switch)
            }
            Kind::Menu(items) if (2..=4).contains(&items.len()) => {
                let labels: Vec<String> = items.iter().map(|i| short_label(&i.label)).collect();
                let (bar, buttons) = ui::segmented(&labels);
                let indices: Vec<u32> = items.iter().map(|i| i.index).collect();
                for (button, index) in buttons.iter().zip(&indices) {
                    let (apply, index) = (apply.clone(), *index);
                    button.connect_toggled(move |button| {
                        if button.is_active() {
                            apply(i64::from(index));
                        }
                    });
                }
                container.append(&bar);
                Editor::Segmented(buttons, indices)
            }
            Kind::Menu(items) => {
                let labels: Vec<String> = items.iter().map(|i| short_label(&i.label)).collect();
                let dropdown = gtk::DropDown::from_strings(&labels.iter().map(String::as_str).collect::<Vec<_>>());
                dropdown.add_css_class("mixtap");
                dropdown.set_valign(gtk::Align::Center);
                let indices: Vec<u32> = items.iter().map(|i| i.index).collect();
                let (apply, map) = (apply.clone(), indices.clone());
                dropdown.connect_selected_notify(move |dropdown| {
                    if let Some(index) = map.get(dropdown.selected() as usize) {
                        apply(i64::from(*index));
                    }
                });
                container.append(&dropdown);
                Editor::Menu(dropdown, indices)
            }
        };

        let reset = gtk::Button::from_icon_name("edit-undo-symbolic");
        reset.add_css_class("icon-flat");
        reset.add_css_class("reset");
        reset.set_valign(gtk::Align::Center);
        reset.set_tooltip_text(Some("Reset to default"));
        let default = control.default;
        reset.connect_clicked(move |_| apply(default));
        container.append(&reset);

        let row = Row { key: control.key.clone(), editor, reset, container };
        self.updating.set(true);
        update(&row, control);
        self.updating.set(false);
        row
    }
}

/// Wraps a settings page so it scrolls.
pub fn scrolled(page: &gtk::Box) -> gtk::ScrolledWindow {
    let scroller = gtk::ScrolledWindow::new();
    scroller.add_css_class("settings");
    scroller.set_hscrollbar_policy(gtk::PolicyType::Never);
    scroller.set_vexpand(true);
    scroller.set_child(Some(page));
    scroller
}

/// Shows `controls`' current values and states without firing handlers.
fn refresh(rows: &[Row], updating: &Cell<bool>, controls: &[Control]) {
    updating.set(true);
    for row in rows {
        if let Some(control) = controls.iter().find(|c| c.key == row.key) {
            update(row, control);
        }
    }
    updating.set(false);
}

fn update(row: &Row, control: &Control) {
    match &row.editor {
        Editor::Scale(scale, label, display) => {
            scale.set_value(control.value as f64);
            label.set_text(&display.format(control.value));
        }
        Editor::Switch(switch) => switch.set_active(control.value != 0),
        Editor::Segmented(buttons, indices) => {
            if let Some(pos) = indices.iter().position(|i| i64::from(*i) == control.value) {
                buttons[pos].set_active(true);
            }
        }
        Editor::Menu(dropdown, indices) => {
            if let Some(pos) = indices.iter().position(|i| i64::from(*i) == control.value) {
                dropdown.set_selected(pos as u32);
            }
        }
    }
    row.container.set_sensitive(!control.inactive);
    row.reset.set_sensitive(control.value != control.default);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn control(key: ControlKey, group: Group, label: &str) -> Control {
        Control {
            key,
            group,
            label: label.into(),
            kind: Kind::Boolean,
            default: 0,
            value: 0,
            inactive: false,
            display: Display::Plain,
        }
    }

    #[test]
    fn places_controls_in_sections_and_cards() {
        let colour = control(ControlKey::V4l2(BRIGHTNESS), Group::Image, "Brightness");
        assert_eq!(placement(&colour), (Section::Image, "Colour"));
        let detail = control(ControlKey::V4l2(SHARPNESS), Group::Image, "Sharpness");
        assert_eq!(placement(&detail), (Section::Image, "Detail"));
        let zoom = control(ControlKey::V4l2(ZOOM), Group::Camera, "Zoom, Absolute");
        assert_eq!(placement(&zoom), (Section::Exposure, "Framing"));
        let led = control(ControlKey::Led { xu2: 7, field: LedField::Mode }, Group::Elgato, "LED");
        assert_eq!(placement(&led), (Section::Elgato, "LED"));
        assert_eq!(hint(&zoom), Some("Digital crop"));
        assert_eq!(short_label("Aperture Priority Mode"), "Aperture Priority");
    }
}
