use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gtk4::gdk::Display;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CssProvider, Label, Orientation,
    ProgressBar, STYLE_PROVIDER_PRIORITY_APPLICATION,
};

use crate::color::{ColorMapping, Rgb};
use crate::scanner::{
    EyecamController, IndicatorLamp, ScanConfig, ScanState, SimulatedFrontCamera,
};

const APP_ID: &str = "id.bengkel.EyecamDroper";

#[derive(Clone)]
struct UiHandles {
    lamp_dot: GtkBox,
    lamp_label: Label,
    sensor_title: Label,
    sensor_hint: Label,
    scan_progress: ProgressBar,
    swatch_css: CssProvider,
    hex_label: Label,
    copy_button: Button,
    rgb_values: [Label; 3],
    cmyk_values: [Label; 4],
    hsl_values: [Label; 3],
    lab_values: [Label; 3],
    palette_box: GtkBox,
    start_scan_button: Button,
    add_color_button: Button,
    finish_button: Button,
}

/// Launches the GTK4 Eyecam Droper application with custom dark styling.
/// Note: Deliberately creates NO camera preview / mirror widget.
pub fn run() -> glib::ExitCode {
    let app = Application::builder().application_id(APP_ID).build();
    app.connect_activate(build_ui);
    app.run()
}

fn load_stylesheet(display: &Display) {
    let provider = CssProvider::new();
    provider.load_from_data(include_str!("style.css"));
    gtk4::style_context_add_provider_for_display(
        display,
        &provider,
        STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}

fn build_ui(app: &Application) {
    if let Some(display) = Display::default() {
        load_stylesheet(&display);
    }

    let swatch_css = CssProvider::new();
    if let Some(display) = Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &swatch_css,
            STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
        );
    }

    let controller = Rc::new(RefCell::new(EyecamController::new(
        SimulatedFrontCamera::new(Rgb::new(56, 189, 248)),
        ScanConfig::default(),
    )));

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Eyecam Droper")
        .default_width(720)
        .default_height(560)
        .build();
    window.add_css_class("eyecam-window");

    let root = GtkBox::new(Orientation::Vertical, 18);
    root.add_css_class("app-container");

    // --- Header + Indicator Lamp ---
    let header = GtkBox::new(Orientation::Horizontal, 12);
    header.add_css_class("header-bar");

    let title_col = GtkBox::new(Orientation::Vertical, 2);
    title_col.set_hexpand(true);
    let title = Label::new(Some("Eyecam Droper"));
    title.set_halign(Align::Start);
    title.add_css_class("app-title");
    let subtitle = Label::new(Some("Kamera depan headless tanpa tampilan mirror"));
    subtitle.set_halign(Align::Start);
    subtitle.add_css_class("app-subtitle");
    title_col.append(&title);
    title_col.append(&subtitle);

    let lamp_pill = GtkBox::new(Orientation::Horizontal, 8);
    lamp_pill.add_css_class("lamp-pill");
    lamp_pill.set_valign(Align::Center);
    let lamp_dot = GtkBox::new(Orientation::Horizontal, 0);
    lamp_dot.add_css_class("lamp-dot");
    lamp_dot.add_css_class("lamp-off");
    lamp_dot.set_valign(Align::Center);
    let lamp_label = Label::new(Some("Lampu Mati"));
    lamp_label.add_css_class("lamp-label");
    lamp_pill.append(&lamp_dot);
    lamp_pill.append(&lamp_label);

    header.append(&title_col);
    header.append(&lamp_pill);
    root.append(&header);

    // --- Sensor Status Banner (NO camera mirror widget) ---
    let sensor_banner = GtkBox::new(Orientation::Vertical, 8);
    sensor_banner.add_css_class("sensor-banner");
    let sensor_title = Label::new(Some("Siap menerima benda berwarna"));
    sensor_title.set_halign(Align::Start);
    sensor_title.add_css_class("sensor-title");
    let sensor_hint = Label::new(Some(
        "Tekan tombol mulai untuk menghidupkan kamera depan dan indikator lampu.",
    ));
    sensor_hint.set_halign(Align::Start);
    sensor_hint.set_wrap(true);
    sensor_hint.add_css_class("sensor-hint");

    let scan_progress = ProgressBar::new();
    scan_progress.add_css_class("scan-progress");
    scan_progress.set_fraction(0.0);

    sensor_banner.append(&sensor_title);
    sensor_banner.append(&sensor_hint);
    sensor_banner.append(&scan_progress);
    root.append(&sensor_banner);

    // --- Main "Warna Dipetakan" Card ---
    let mapped_card = GtkBox::new(Orientation::Vertical, 18);
    mapped_card.add_css_class("mapped-card");

    let mapped_caption = Label::new(Some("WARNA DIPETAKAN"));
    mapped_caption.set_halign(Align::Center);
    mapped_caption.add_css_class("section-caption");
    mapped_card.append(&mapped_caption);

    let hex_row = GtkBox::new(Orientation::Horizontal, 16);
    hex_row.set_halign(Align::Center);
    hex_row.set_valign(Align::Center);

    let swatch_box = GtkBox::new(Orientation::Horizontal, 0);
    swatch_box.set_widget_name("eyecam-swatch");
    swatch_box.add_css_class("color-swatch");

    let hex_label = Label::new(Some("#------"));
    hex_label.add_css_class("hex-value");
    hex_label.set_selectable(true);

    let copy_button = Button::with_label("Copy");
    copy_button.add_css_class("copy-button");
    copy_button.set_sensitive(false);

    hex_row.append(&swatch_box);
    hex_row.append(&hex_label);
    hex_row.append(&copy_button);
    mapped_card.append(&hex_row);

    // 4-column breakdown: 1. RGB, 3. CMYK, 4. HSL, 5. LAB
    let spaces_row = GtkBox::new(Orientation::Horizontal, 12);
    spaces_row.set_homogeneous(true);

    let (rgb_card, rgb_values) = build_space_card("1. RGB", &["Red =", "Green =", "Blue ="]);
    let (cmyk_card, cmyk_values) =
        build_space_card("3. CMYK", &["Cyan =", "Magenta =", "Yellow =", "Black ="]);
    let (hsl_card, hsl_values) =
        build_space_card("4. HSL", &["Hue =", "Saturation =", "Lightness ="]);
    let (lab_card, lab_values) =
        build_space_card("5. LAB", &["Lightness =", "A =", "B ="]);

    spaces_row.append(&rgb_card);
    spaces_row.append(&cmyk_card);
    spaces_row.append(&hsl_card);
    spaces_row.append(&lab_card);
    mapped_card.append(&spaces_row);

    root.append(&mapped_card);

    // --- Saved Palette Strip ---
    let palette_box = GtkBox::new(Orientation::Horizontal, 8);
    palette_box.set_halign(Align::Start);
    root.append(&palette_box);

    // --- Decision & Control Bar ("Tambah Warna ?" -> Ya / Selesai) ---
    let actions_row = GtkBox::new(Orientation::Horizontal, 12);
    actions_row.set_halign(Align::End);

    let start_scan_button = Button::with_label("Nyalakan Kamera & Scan");
    start_scan_button.add_css_class("primary-action");

    let add_color_button = Button::with_label("Tambah Warna");
    add_color_button.add_css_class("secondary-action");
    add_color_button.set_sensitive(false);

    let finish_button = Button::with_label("Selesai");
    finish_button.add_css_class("finish-action");
    finish_button.set_sensitive(false);

    actions_row.append(&start_scan_button);
    actions_row.append(&add_color_button);
    actions_row.append(&finish_button);
    root.append(&actions_row);

    let handles = UiHandles {
        lamp_dot,
        lamp_label,
        sensor_title,
        sensor_hint,
        scan_progress,
        swatch_css,
        hex_label,
        copy_button: copy_button.clone(),
        rgb_values: rgb_values.try_into().expect("3 RGB labels"),
        cmyk_values: cmyk_values.try_into().expect("4 CMYK labels"),
        hsl_values: hsl_values.try_into().expect("3 HSL labels"),
        lab_values: lab_values.try_into().expect("3 LAB labels"),
        palette_box,
        start_scan_button: start_scan_button.clone(),
        add_color_button: add_color_button.clone(),
        finish_button: finish_button.clone(),
    };

    // Copy #HEX to clipboard
    {
        let controller = Rc::clone(&controller);
        let handles_copy = handles.clone();
        copy_button.connect_clicked(move |btn| {
            if let ScanState::ColorMapped { current, .. } = controller.borrow().state() {
                btn.display().clipboard().set_text(&current.hex);
                handles_copy.copy_button.set_label("Copied!");
            }
        });
    }

    // Start headless camera & scan
    {
        let controller = Rc::clone(&controller);
        let handles_start = handles.clone();
        start_scan_button.connect_clicked(move |_| {
            {
                let mut ctrl = controller.borrow_mut();
                if ctrl.start_camera().is_ok() {
                    let _ = ctrl.begin_scanning();
                }
            }
            sync_ui(&controller.borrow(), &handles_start);
        });
    }

    // "Tambah Warna ?" -> Yes (loop back to scanning without preview)
    {
        let controller = Rc::clone(&controller);
        let handles_add = handles.clone();
        add_color_button.connect_clicked(move |_| {
            {
                let mut ctrl = controller.borrow_mut();
                // Rotate demo sample color so each loop visibly scans a fresh shade in simulation.
                let next_idx = ctrl.saved_colors().len() + 1;
                let demo_palette = [
                    Rgb::new(56, 189, 248),
                    Rgb::new(244, 63, 94),
                    Rgb::new(34, 197, 94),
                    Rgb::new(250, 204, 21),
                ];
                ctrl.backend_mut()
                    .set_object_color(demo_palette[next_idx % demo_palette.len()]);
                let _ = ctrl.add_another_color();
            }
            sync_ui(&controller.borrow(), &handles_add);
        });
    }

    // "Tambah Warna ?" -> No (Selesai)
    {
        let controller = Rc::clone(&controller);
        let handles_finish = handles.clone();
        finish_button.connect_clicked(move |_| {
            let _ = controller.borrow_mut().finish();
            sync_ui(&controller.borrow(), &handles_finish);
        });
    }

    // Background polling loop while scanning
    {
        let controller = Rc::clone(&controller);
        let handles_timer = handles.clone();
        glib::timeout_add_local(Duration::from_millis(250), move || {
            let should_poll = matches!(controller.borrow().state(), ScanState::Scanning { .. });
            if should_poll {
                let _ = controller.borrow_mut().poll_once();
                sync_ui(&controller.borrow(), &handles_timer);
            }
            glib::ControlFlow::Continue
        });
    }

    sync_ui(&controller.borrow(), &handles);
    window.set_child(Some(&root));
    window.present();
}

fn build_space_card(title: &str, rows: &[&str]) -> (GtkBox, Vec<Label>) {
    let card = GtkBox::new(Orientation::Vertical, 6);
    card.add_css_class("space-card");

    let heading = Label::new(Some(title));
    heading.set_halign(Align::Start);
    heading.add_css_class("space-title");
    card.append(&heading);

    let mut value_labels = Vec::with_capacity(rows.len());
    for field in rows {
        let row = GtkBox::new(Orientation::Horizontal, 6);
        let name = Label::new(Some(field));
        name.set_halign(Align::Start);
        name.set_hexpand(true);
        name.add_css_class("channel-label");

        let val = Label::new(Some("-"));
        val.set_halign(Align::End);
        val.add_css_class("channel-value");

        row.append(&name);
        row.append(&val);
        card.append(&row);
        value_labels.push(val);
    }

    (card, value_labels)
}

fn sync_ui(controller: &EyecamController<SimulatedFrontCamera>, ui: &UiHandles) {
    update_lamp_badge(controller.indicator_lamp(), ui);

    match controller.state() {
        ScanState::Idle => {
            ui.sensor_title.set_text("Benda Berwarna — Siap Memulai");
            ui.sensor_hint.set_text(
                "Kamera depan masih mati. Klik 'Nyalakan Kamera & Scan' untuk mengaktifkan sensor tanpa tampilan mirror.",
            );
            ui.scan_progress.set_fraction(0.0);
            ui.start_scan_button.set_sensitive(true);
            ui.add_color_button.set_sensitive(false);
            ui.finish_button.set_sensitive(false);
            ui.copy_button.set_sensitive(false);
            ui.copy_button.set_label("Copy");
        }
        ScanState::CameraActive => {
            ui.sensor_title
                .set_text("Kamera Depan Hidup (Tanpa Preview/Mirror)");
            ui.sensor_hint
                .set_text("Indikator lampu menyala. Tempelkan benda berwarna ke kamera depan.");
            ui.scan_progress.set_fraction(0.05);
            ui.start_scan_button.set_sensitive(false);
            ui.add_color_button.set_sensitive(false);
            ui.finish_button.set_sensitive(true);
        }
        ScanState::Scanning {
            stability_progress, ..
        } => {
            ui.sensor_title
                .set_text("Tempelkan Benda ke Kamera Depan + System Menscan Warna");
            ui.sensor_hint.set_text(
                "Kamera depan membaca frame di latar belakang tanpa tampilan mirror hingga warna stabil...",
            );
            ui.scan_progress.set_fraction(*stability_progress);
            ui.start_scan_button.set_sensitive(false);
            ui.add_color_button.set_sensitive(false);
            ui.finish_button.set_sensitive(true);
            ui.copy_button.set_sensitive(false);
            ui.copy_button.set_label("Copy");
        }
        ScanState::ColorMapped { current, .. } => {
            ui.sensor_title.set_text("System Membaca Warna -> Warna Dipetakan");
            ui.sensor_hint
                .set_text("Pilih 'Tambah Warna' untuk memindai ulang, atau 'Selesai' untuk mematikan kamera.");
            ui.scan_progress.set_fraction(1.0);
            apply_mapping(current, ui);
            ui.start_scan_button.set_sensitive(false);
            ui.add_color_button.set_sensitive(true);
            ui.finish_button.set_sensitive(true);
            ui.copy_button.set_sensitive(true);
        }
        ScanState::Finished => {
            ui.sensor_title.set_text("Selesai");
            ui.sensor_hint.set_text(
                "Kamera depan dan indikator lampu dimatikan. Klik 'Nyalakan Kamera & Scan' untuk sesi baru.",
            );
            ui.scan_progress.set_fraction(0.0);
            ui.start_scan_button.set_sensitive(true);
            ui.add_color_button.set_sensitive(false);
            ui.finish_button.set_sensitive(false);
        }
    }

    rebuild_palette_chips(controller.saved_colors(), &ui.palette_box);
}

fn apply_mapping(mapping: &ColorMapping, ui: &UiHandles) {
    ui.hex_label.set_text(&mapping.hex);
    ui.swatch_css.load_from_data(&format!(
        "#eyecam-swatch {{ background-color: {}; }}",
        mapping.hex
    ));

    ui.rgb_values[0].set_text(&mapping.rgb.red.to_string());
    ui.rgb_values[1].set_text(&mapping.rgb.green.to_string());
    ui.rgb_values[2].set_text(&mapping.rgb.blue.to_string());

    ui.cmyk_values[0].set_text(&format!("{:.1}%", mapping.cmyk.cyan));
    ui.cmyk_values[1].set_text(&format!("{:.1}%", mapping.cmyk.magenta));
    ui.cmyk_values[2].set_text(&format!("{:.1}%", mapping.cmyk.yellow));
    ui.cmyk_values[3].set_text(&format!("{:.1}%", mapping.cmyk.black));

    ui.hsl_values[0].set_text(&format!("{:.1}°", mapping.hsl.hue));
    ui.hsl_values[1].set_text(&format!("{:.1}%", mapping.hsl.saturation));
    ui.hsl_values[2].set_text(&format!("{:.1}%", mapping.hsl.lightness));

    ui.lab_values[0].set_text(&format!("{:.1}", mapping.lab.lightness));
    ui.lab_values[1].set_text(&format!("{:.1}", mapping.lab.a));
    ui.lab_values[2].set_text(&format!("{:.1}", mapping.lab.b));
}

fn update_lamp_badge(lamp: IndicatorLamp, ui: &UiHandles) {
    for class_name in ["lamp-off", "lamp-ready", "lamp-scanning", "lamp-locked"] {
        ui.lamp_dot.remove_css_class(class_name);
    }

    let (class_name, text) = match lamp {
        IndicatorLamp::Off => ("lamp-off", "Lampu Mati"),
        IndicatorLamp::CameraReady => ("lamp-ready", "Kamera Siap"),
        IndicatorLamp::Scanning => ("lamp-scanning", "Menscan Warna"),
        IndicatorLamp::ColorLocked => ("lamp-locked", "Warna Terbaca"),
    };

    ui.lamp_dot.add_css_class(class_name);
    ui.lamp_label.set_text(text);
}

fn rebuild_palette_chips(colors: &[ColorMapping], container: &GtkBox) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }

    for color in colors {
        let chip = Label::new(Some(&color.hex));
        chip.add_css_class("palette-chip");
        container.append(&chip);
    }
}
