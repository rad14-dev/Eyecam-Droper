mod picker;

use std::cell::{Cell, RefCell};
use std::fs;
use std::rc::Rc;
use std::time::Duration;

use gtk4::gdk::Display;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CssProvider, Entry,
    EventControllerFocus, FileChooserAction, FileChooserNative, FileFilter, GestureClick,
    HeaderBar, Label, MenuButton, Orientation, Overlay, PolicyType, Popover, ProgressBar,
    ResponseType, Scale, ScrolledWindow, Stack, StackTransitionType,
    STYLE_PROVIDER_PRIORITY_APPLICATION,
};

use crate::color::{Cmyk, ColorMapping, Hsl, Lab, Rgb};
use crate::export::{export_palette, ExportFormat};
use crate::scanner::IndicatorLamp;
use self::picker::{capture_front_camera_async, pick_screen_color, ScreenPickResult};

const APP_ID: &str = "id.bengkel.EyecamDroper";
const DEFAULT_PALETTE_NAME: &str = "Eye Dropper Palette";

/// Initial wireframe swatches: Red, Blue, Forest Green (active), Yellow-Green.
const INITIAL_SWATCHES: [Rgb; 4] = [
    Rgb::new(201, 30, 30),  // #C91E1E
    Rgb::new(25, 103, 210), // #1967D2
    Rgb::new(47, 116, 39),  // #2F7427 (wireframe default active)
    Rgb::new(197, 209, 34), // #C5D122
];
const INITIAL_ACTIVE_INDEX: usize = 2;

#[derive(Clone)]
struct ChannelControl {
    scale: Scale,
    entry: Entry,
    decimals: usize,
    suffix: &'static str,
    min: f64,
    max: f64,
}

impl ChannelControl {
    fn set_display_value(&self, value: f64) {
        let clamped = value.clamp(self.min, self.max);
        self.scale.set_value(clamped);
        let text = if self.decimals == 0 {
            format!("{:.0}{}", clamped.round(), self.suffix)
        } else {
            format!("{:.prec$}{}", clamped, self.suffix, prec = self.decimals)
        };
        self.entry.set_text(&text);
    }

    fn parse_entry_value(&self) -> Option<f64> {
        let raw = self.entry.text();
        let cleaned = raw
            .trim()
            .trim_end_matches(self.suffix)
            .trim_end_matches('%')
            .trim_end_matches('°')
            .trim()
            .replace(',', ".");
        cleaned.parse::<f64>().ok().map(|v| v.clamp(self.min, self.max))
    }
}

#[derive(Clone)]
struct AppState {
    current_color: Rc<RefCell<ColorMapping>>,
    swatches: Rc<RefCell<Vec<ColorMapping>>>,
    active_swatch_idx: Rc<Cell<Option<usize>>>,
    is_updating: Rc<Cell<bool>>,
    toast_seq: Rc<Cell<u64>>,
    copy_seq: Rc<Cell<u64>>,
    lamp_seq: Rc<Cell<u64>>,
    scan_seq: Rc<Cell<u64>>,
    scan_capturing: Rc<Cell<bool>>,
    active_dialog: Rc<RefCell<Option<FileChooserNative>>>,
}

#[derive(Clone)]
struct UiHandles {
    window: ApplicationWindow,
    header_bar: HeaderBar,
    lamp_dot: GtkBox,
    eyedropper_button: Button,
    camera_button: Button,
    fill_light_overlay: GtkBox,
    fill_light_title: Label,
    fill_light_hint: Label,
    fill_light_progress: ProgressBar,
    fill_light_capture_btn: Button,
    hero_css: CssProvider,
    swatches_css: CssProvider,
    color_name_label: Label,
    hex_label: Label,
    swatch_list_box: GtkBox,
    toast_label: Label,
    rgb: [ChannelControl; 3],
    cmyk: [ChannelControl; 4],
    hsl: [ChannelControl; 3],
    lab: [ChannelControl; 3],
}

/// Launches the GTK4 Eye Dropper Cam application matching the wireframe.
/// Headless camera rule: Deliberately creates NO camera preview / mirror widget.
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
    let hero_css = CssProvider::new();
    let swatches_css = CssProvider::new();

    if let Some(display) = Display::default() {
        load_stylesheet(&display);
        gtk4::style_context_add_provider_for_display(
            &display,
            &hero_css,
            STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
        );
        gtk4::style_context_add_provider_for_display(
            &display,
            &swatches_css,
            STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
        );
    }

    let initial_swatches: Vec<ColorMapping> = INITIAL_SWATCHES
        .iter()
        .copied()
        .map(ColorMapping::from_rgb)
        .collect();
    let initial_color = initial_swatches[INITIAL_ACTIVE_INDEX].clone();

    let state = AppState {
        current_color: Rc::new(RefCell::new(initial_color)),
        swatches: Rc::new(RefCell::new(initial_swatches)),
        active_swatch_idx: Rc::new(Cell::new(Some(INITIAL_ACTIVE_INDEX))),
        is_updating: Rc::new(Cell::new(false)),
        toast_seq: Rc::new(Cell::new(0)),
        copy_seq: Rc::new(Cell::new(0)),
        lamp_seq: Rc::new(Cell::new(0)),
        scan_seq: Rc::new(Cell::new(0)),
        scan_capturing: Rc::new(Cell::new(false)),
        active_dialog: Rc::new(RefCell::new(None)),
    };

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Eye Dropper Cam")
        .default_width(520)
        .default_height(620)
        .build();
    window.add_css_class("eyecam-window");

    // --- Native GTK4 HeaderBar ---
    let header_bar = HeaderBar::new();
    header_bar.add_css_class("eyecam-headerbar");
    header_bar.set_show_title_buttons(true);

    let title_label = Label::new(Some("Eye Dropper Cam"));
    title_label.add_css_class("header-title");
    header_bar.set_title_widget(Some(&title_label));

    // On-screen Eyedropper & Headless Front Camera buttons on left side of HeaderBar
    let eyedropper_button = Button::from_icon_name("color-select-symbolic");
    eyedropper_button.add_css_class("tool-pill-btn");
    eyedropper_button.set_tooltip_text(Some("Ambil warna dari layar (Eyedropper)"));

    let camera_button = Button::new();
    camera_button.add_css_class("tool-pill-btn");
    camera_button.set_tooltip_text(Some(
        "Ambil warna dari kamera depan laptop (headless, tanpa preview/mirror)",
    ));
    let cam_btn_content = GtkBox::new(Orientation::Horizontal, 6);
    let lamp_dot = GtkBox::new(Orientation::Horizontal, 0);
    lamp_dot.add_css_class("lamp-dot");
    lamp_dot.add_css_class("lamp-off");
    lamp_dot.set_valign(Align::Center);
    let cam_icon = gtk4::Image::from_icon_name("camera-web-symbolic");
    cam_btn_content.append(&lamp_dot);
    cam_btn_content.append(&cam_icon);
    camera_button.set_child(Some(&cam_btn_content));

    let source_tools = GtkBox::new(Orientation::Horizontal, 6);
    source_tools.append(&eyedropper_button);
    source_tools.append(&camera_button);
    header_bar.pack_start(&source_tools);

    // Blue pill "Export" MenuButton with Popover
    let export_popover = Popover::new();
    export_popover.add_css_class("export-popover");
    let export_box = GtkBox::new(Orientation::Vertical, 2);
    export_box.set_width_request(290);

    let popover_heading = Label::new(Some("EKSPOR PALET WARNA"));
    popover_heading.set_halign(Align::Start);
    popover_heading.add_css_class("popover-heading");
    export_box.append(&popover_heading);

    let mut export_buttons = Vec::with_capacity(ExportFormat::ALL.len());
    for format in ExportFormat::ALL {
        let btn = Button::new();
        btn.add_css_class("export-format-btn");

        let row = GtkBox::new(Orientation::Horizontal, 10);
        let ext_badge = Label::new(Some(&format!(".{}", format.extension())));
        ext_badge.add_css_class("export-ext-badge");
        ext_badge.set_valign(Align::Center);

        let text_col = GtkBox::new(Orientation::Vertical, 1);
        text_col.set_hexpand(true);
        let fmt_title = Label::new(Some(format.label()));
        fmt_title.set_halign(Align::Start);
        fmt_title.add_css_class("export-format-title");
        let fmt_desc = Label::new(Some(format.description()));
        fmt_desc.set_halign(Align::Start);
        fmt_desc.add_css_class("export-format-desc");
        text_col.append(&fmt_title);
        text_col.append(&fmt_desc);

        row.append(&ext_badge);
        row.append(&text_col);
        btn.set_child(Some(&row));
        export_box.append(&btn);
        export_buttons.push((format, btn));
    }

    export_popover.set_child(Some(&export_box));

    let export_menu_button = MenuButton::builder()
        .label("Export")
        .popover(&export_popover)
        .build();
    export_menu_button.add_css_class("export-menu-btn");
    export_menu_button.set_tooltip_text(Some("Ekspor palet ke ASE, ACO, AI, CLR, CSS, JSON, atau TXT"));
    header_bar.pack_end(&export_menu_button);

    window.set_titlebar(Some(&header_bar));

    // --- Main Vertical Layout ---
    let root = GtkBox::new(Orientation::Vertical, 0);

    // 1. Hero Color Display Area
    let hero_box = GtkBox::new(Orientation::Vertical, 8);
    hero_box.set_widget_name("color-hero");
    hero_box.set_vexpand(true);
    hero_box.set_hexpand(true);
    hero_box.set_valign(Align::Fill);

    let hero_center = GtkBox::new(Orientation::Vertical, 6);
    hero_center.set_valign(Align::Center);
    hero_center.set_halign(Align::Center);
    hero_center.set_vexpand(true);

    let color_name_label = Label::new(Some("Forest Green"));
    color_name_label.add_css_class("hero-color-name");
    color_name_label.set_halign(Align::Center);

    let hex_row = GtkBox::new(Orientation::Horizontal, 10);
    hex_row.set_halign(Align::Center);
    hex_row.set_valign(Align::Center);

    let hex_label = Label::new(Some("# 2F7427"));
    hex_label.add_css_class("hero-hex-label");
    hex_label.set_selectable(true);

    let copy_button = Button::from_icon_name("edit-copy-symbolic");
    copy_button.add_css_class("copy-icon-btn");
    copy_button.set_valign(Align::Center);
    copy_button.set_tooltip_text(Some("Salin kode HEX"));

    hex_row.append(&hex_label);
    hex_row.append(&copy_button);

    hero_center.append(&color_name_label);
    hero_center.append(&hex_row);
    hero_box.append(&hero_center);
    root.append(&hero_box);

    // 2. Swatch Palette Strip
    let swatch_strip = GtkBox::new(Orientation::Horizontal, 10);
    swatch_strip.add_css_class("swatch-strip");

    let scroller = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Automatic)
        .vscrollbar_policy(PolicyType::Never)
        .hexpand(true)
        .build();
    scroller.add_css_class("swatch-scroller");

    let swatch_list_box = GtkBox::new(Orientation::Horizontal, 12);
    swatch_list_box.set_valign(Align::Center);

    let add_swatch_button = Button::from_icon_name("list-add-symbolic");
    add_swatch_button.add_css_class("add-swatch-btn");
    add_swatch_button.set_valign(Align::Center);
    add_swatch_button.set_tooltip_text(Some("Tambahkan warna saat ini ke palet"));

    let strip_inner = GtkBox::new(Orientation::Horizontal, 12);
    strip_inner.set_valign(Align::Center);
    strip_inner.append(&swatch_list_box);
    strip_inner.append(&add_swatch_button);

    scroller.set_child(Some(&strip_inner));
    swatch_strip.append(&scroller);
    root.append(&swatch_strip);

    // 3. Bottom Color Space Tabs + Sliders Panel
    let editor_panel = GtkBox::new(Orientation::Horizontal, 8);
    editor_panel.add_css_class("editor-panel");

    let tabs_box = GtkBox::new(Orientation::Vertical, 4);
    tabs_box.add_css_class("space-tabs");
    tabs_box.set_valign(Align::Center);

    let tab_specs = [
        ("rgb", "RGB"),
        ("cmyk", "CMYK"),
        ("hsl", "HSL"),
        ("lab", "LAB"),
    ];
    let mut tab_buttons: Vec<(&'static str, Button)> = Vec::with_capacity(4);
    for (id, label_text) in tab_specs {
        let btn = Button::with_label(label_text);
        btn.add_css_class("space-tab-btn");
        if id == "rgb" {
            btn.add_css_class("tab-active");
        }
        tabs_box.append(&btn);
        tab_buttons.push((id, btn));
    }

    let stack = Stack::new();
    stack.set_transition_type(StackTransitionType::Crossfade);
    stack.set_transition_duration(150);
    stack.set_hexpand(true);

    // Build RGB page (3 sliders)
    let rgb_page = GtkBox::new(Orientation::Horizontal, 12);
    rgb_page.set_homogeneous(true);
    let r_ctrl = build_channel_card("R", 0.0, 255.0, 1.0, 0, "", "track-red");
    let g_ctrl = build_channel_card("G", 0.0, 255.0, 1.0, 0, "", "track-green");
    let b_ctrl = build_channel_card("B", 0.0, 255.0, 1.0, 0, "", "track-blue");
    rgb_page.append(&r_ctrl.0);
    rgb_page.append(&g_ctrl.0);
    rgb_page.append(&b_ctrl.0);
    stack.add_named(&rgb_page, Some("rgb"));

    // Build CMYK page (4 sliders)
    let cmyk_page = GtkBox::new(Orientation::Horizontal, 10);
    cmyk_page.set_homogeneous(true);
    let c_ctrl = build_channel_card("C", 0.0, 100.0, 0.1, 1, "%", "track-cyan");
    let m_ctrl = build_channel_card("M", 0.0, 100.0, 0.1, 1, "%", "track-magenta");
    let y_ctrl = build_channel_card("Y", 0.0, 100.0, 0.1, 1, "%", "track-yellow");
    let k_ctrl = build_channel_card("K", 0.0, 100.0, 0.1, 1, "%", "track-black");
    cmyk_page.append(&c_ctrl.0);
    cmyk_page.append(&m_ctrl.0);
    cmyk_page.append(&y_ctrl.0);
    cmyk_page.append(&k_ctrl.0);
    stack.add_named(&cmyk_page, Some("cmyk"));

    // Build HSL page (3 sliders)
    let hsl_page = GtkBox::new(Orientation::Horizontal, 12);
    hsl_page.set_homogeneous(true);
    let h_ctrl = build_channel_card("H", 0.0, 360.0, 0.5, 1, "°", "track-neutral");
    let s_ctrl = build_channel_card("S", 0.0, 100.0, 0.1, 1, "%", "track-neutral");
    let l_ctrl = build_channel_card("L", 0.0, 100.0, 0.1, 1, "%", "track-neutral");
    hsl_page.append(&h_ctrl.0);
    hsl_page.append(&s_ctrl.0);
    hsl_page.append(&l_ctrl.0);
    stack.add_named(&hsl_page, Some("hsl"));

    // Build LAB page (3 sliders)
    let lab_page = GtkBox::new(Orientation::Horizontal, 12);
    lab_page.set_homogeneous(true);
    let lab_l_ctrl = build_channel_card("L*", 0.0, 100.0, 0.1, 1, "", "track-neutral");
    let lab_a_ctrl = build_channel_card("a*", -128.0, 127.0, 0.5, 1, "", "track-neutral");
    let lab_b_ctrl = build_channel_card("b*", -128.0, 127.0, 0.5, 1, "", "track-neutral");
    lab_page.append(&lab_l_ctrl.0);
    lab_page.append(&lab_a_ctrl.0);
    lab_page.append(&lab_b_ctrl.0);
    stack.add_named(&lab_page, Some("lab"));

    stack.set_visible_child_name("rgb");

    editor_panel.append(&tabs_box);
    editor_panel.append(&stack);
    root.append(&editor_panel);

    // Floating Toast Overlay
    let overlay = Overlay::new();
    overlay.set_child(Some(&root));

    // Pure White Fill-Light Overlay (illuminates object near laptop front camera BEFORE scanning)
    let fill_light_overlay = GtkBox::new(Orientation::Vertical, 0);
    fill_light_overlay.add_css_class("fill-light-overlay");
    fill_light_overlay.set_hexpand(true);
    fill_light_overlay.set_vexpand(true);
    fill_light_overlay.set_visible(false);

    // Top spacer stays pure #FFFFFF right below the laptop front webcam bezel
    let light_spacer = GtkBox::new(Orientation::Vertical, 0);
    light_spacer.set_vexpand(true);
    fill_light_overlay.append(&light_spacer);

    let fill_light_panel = GtkBox::new(Orientation::Vertical, 8);
    fill_light_panel.add_css_class("fill-light-panel");
    fill_light_panel.set_halign(Align::Fill);

    let fill_light_title = Label::new(Some("Lampu putih menyala"));
    fill_light_title.add_css_class("fill-light-title");
    fill_light_title.set_halign(Align::Center);

    let fill_light_hint = Label::new(Some("Arahkan benda ke kamera depan laptop"));
    fill_light_hint.add_css_class("fill-light-hint");
    fill_light_hint.set_halign(Align::Center);

    let fill_light_progress = ProgressBar::new();
    fill_light_progress.add_css_class("fill-light-progress");
    fill_light_progress.set_fraction(0.0);

    let fill_light_actions = GtkBox::new(Orientation::Horizontal, 8);
    fill_light_actions.set_halign(Align::Center);

    let fill_light_capture_btn = Button::with_label("Ambil Sekarang");
    fill_light_capture_btn.add_css_class("fill-light-action-btn");

    let fill_light_cancel_btn = Button::with_label("Batal");
    fill_light_cancel_btn.add_css_class("fill-light-cancel-btn");

    fill_light_actions.append(&fill_light_capture_btn);
    fill_light_actions.append(&fill_light_cancel_btn);

    fill_light_panel.append(&fill_light_title);
    fill_light_panel.append(&fill_light_hint);
    fill_light_panel.append(&fill_light_progress);
    fill_light_panel.append(&fill_light_actions);
    fill_light_overlay.append(&fill_light_panel);

    overlay.add_overlay(&fill_light_overlay);

    let toast_label = Label::new(None);
    toast_label.add_css_class("toast-pill");
    toast_label.set_halign(Align::Center);
    toast_label.set_valign(Align::End);
    toast_label.set_visible(false);
    toast_label.set_can_target(false);
    overlay.add_overlay(&toast_label);

    let ui = UiHandles {
        window: window.clone(),
        header_bar,
        lamp_dot,
        eyedropper_button: eyedropper_button.clone(),
        camera_button: camera_button.clone(),
        fill_light_overlay,
        fill_light_title,
        fill_light_hint,
        fill_light_progress,
        fill_light_capture_btn: fill_light_capture_btn.clone(),
        hero_css,
        swatches_css,
        color_name_label,
        hex_label,
        swatch_list_box,
        toast_label,
        rgb: [r_ctrl.1, g_ctrl.1, b_ctrl.1],
        cmyk: [c_ctrl.1, m_ctrl.1, y_ctrl.1, k_ctrl.1],
        hsl: [h_ctrl.1, s_ctrl.1, l_ctrl.1],
        lab: [lab_l_ctrl.1, lab_a_ctrl.1, lab_b_ctrl.1],
    };

    // --- Wire Left Space Tabs ---
    {
        let all_tabs: Vec<(&'static str, Button)> = tab_buttons.clone();
        for (target_id, btn) in tab_buttons {
            let stack_ref = stack.clone();
            let tabs_ref = all_tabs.clone();
            btn.connect_clicked(move |_| {
                stack_ref.set_visible_child_name(target_id);
                for (id, tab_btn) in &tabs_ref {
                    if *id == target_id {
                        tab_btn.add_css_class("tab-active");
                    } else {
                        tab_btn.remove_css_class("tab-active");
                    }
                }
            });
        }
    }

    // --- Wire Copy Icon beside Hex Code ---
    {
        let state_copy = state.clone();
        let ui_copy = ui.clone();
        copy_button.connect_clicked(move |btn| {
            let hex = state_copy.current_color.borrow().hex.clone();
            btn.display().clipboard().set_text(&hex);
            btn.set_icon_name("emblem-ok-symbolic");
            show_toast(&state_copy, &ui_copy, &format!("Tersalin: {hex}"));

            let seq = state_copy.copy_seq.get().wrapping_add(1);
            state_copy.copy_seq.set(seq);
            let seq_cell = Rc::clone(&state_copy.copy_seq);
            let btn_reset = btn.clone();
            glib::timeout_add_local_once(Duration::from_millis(1400), move || {
                if seq_cell.get() == seq {
                    btn_reset.set_icon_name("edit-copy-symbolic");
                }
            });
        });
    }

    // --- Wire Add Swatch (+) Button ---
    {
        let state_add = state.clone();
        let ui_add = ui.clone();
        add_swatch_button.connect_clicked(move |_| {
            let current = state_add.current_color.borrow().clone();
            add_color_to_palette(&state_add, &ui_add, current, None);
        });
    }

    // --- Wire Export Format Buttons ---
    for (format, btn) in export_buttons {
        let state_exp = state.clone();
        let ui_exp = ui.clone();
        let popover_ref = export_popover.clone();
        btn.connect_clicked(move |_| {
            popover_ref.popdown();
            open_export_dialog(&state_exp, &ui_exp, format);
        });
    }

    // --- Wire Sliders & Text Entries (Two-Way Sync) ---
    wire_rgb_controls(&state, &ui);
    wire_cmyk_controls(&state, &ui);
    wire_hsl_controls(&state, &ui);
    wire_lab_controls(&state, &ui);

    // --- Wire On-Screen Eyedropper (XDG Desktop Portal PickColor) ---
    {
        let state_pick = state.clone();
        let ui_pick = ui.clone();
        eyedropper_button.connect_clicked(move |_| {
            ui_pick.eyedropper_button.set_sensitive(false);
            show_toast(&state_pick, &ui_pick, "Klik warna di layar...");

            let state_done = state_pick.clone();
            let ui_done = ui_pick.clone();
            pick_screen_color(move |result| {
                ui_done.eyedropper_button.set_sensitive(true);
                match result {
                    ScreenPickResult::Picked(rgb) => {
                        let mapped = ColorMapping::from_rgb(rgb);
                        add_color_to_palette(&state_done, &ui_done, mapped, Some("Eyedropper"));
                    }
                    ScreenPickResult::Cancelled => {
                        show_toast(&state_done, &ui_done, "Eyedropper dibatalkan");
                    }
                    ScreenPickResult::Error(msg) => {
                        show_toast_with_duration(&state_done, &ui_done, &msg, 4500);
                    }
                }
            });
        });
    }

    // --- Wire Real Laptop Front Camera with White Fill-Light Indicator ---
    {
        let state_cam = state.clone();
        let ui_cam = ui.clone();
        camera_button.connect_clicked(move |_| {
            start_fill_light_scan(&state_cam, &ui_cam);
        });
    }

    // Immediate capture trigger while white fill-light is ON
    {
        let state_now = state.clone();
        let ui_now = ui.clone();
        fill_light_capture_btn.connect_clicked(move |_| {
            let seq = state_now.scan_seq.get();
            trigger_camera_capture(&state_now, &ui_now, seq);
        });
    }

    // Cancel fill-light scan and turn light off cleanly
    {
        let state_cancel = state.clone();
        let ui_cancel = ui.clone();
        fill_light_cancel_btn.connect_clicked(move |_| {
            state_cancel.scan_seq.set(state_cancel.scan_seq.get().wrapping_add(1));
            state_cancel.scan_capturing.set(false);
            hide_fill_light(&ui_cancel);
            update_lamp_dot(IndicatorLamp::Off, &ui_cancel.lamp_dot);
            show_toast(&state_cancel, &ui_cancel, "Pemindaian kamera dibatalkan");
        });
    }

    // Initial render matching wireframe (#2F7427)
    rebuild_swatches(&state, &ui);
    let initial = state.current_color.borrow().clone();
    apply_color(&state, &ui, initial, Some(INITIAL_ACTIVE_INDEX));

    window.set_child(Some(&overlay));
    window.present();
}

fn build_channel_card(
    title: &str,
    min: f64,
    max: f64,
    step: f64,
    decimals: usize,
    suffix: &'static str,
    track_class: &str,
) -> (GtkBox, ChannelControl) {
    let card = GtkBox::new(Orientation::Vertical, 8);
    card.add_css_class("channel-card");

    let label = Label::new(Some(title));
    label.add_css_class("channel-title");
    label.set_halign(Align::Center);

    let scale = Scale::with_range(Orientation::Vertical, min, max, step);
    scale.set_inverted(true); // Max at top, 0/min at bottom
    scale.set_draw_value(false);
    scale.set_vexpand(true);
    scale.set_halign(Align::Center);
    scale.add_css_class("channel-scale");
    scale.add_css_class(track_class);

    let entry = Entry::new();
    entry.add_css_class("channel-value-entry");
    gtk4::prelude::EditableExt::set_alignment(&entry, 0.5);
    entry.set_width_chars(6);
    entry.set_max_width_chars(7);
    entry.set_halign(Align::Center);

    card.append(&label);
    card.append(&scale);
    card.append(&entry);

    (
        card,
        ChannelControl {
            scale,
            entry,
            decimals,
            suffix,
            min,
            max,
        },
    )
}

fn wire_rgb_controls(state: &AppState, ui: &UiHandles) {
    for control in &ui.rgb {
        let state_s = state.clone();
        let ui_s = ui.clone();
        control.scale.connect_value_changed(move |_| {
            if state_s.is_updating.get() {
                return;
            }
            let r = ui_s.rgb[0].scale.value().round().clamp(0.0, 255.0) as u8;
            let g = ui_s.rgb[1].scale.value().round().clamp(0.0, 255.0) as u8;
            let b = ui_s.rgb[2].scale.value().round().clamp(0.0, 255.0) as u8;
            apply_color(&state_s, &ui_s, ColorMapping::from_rgb(Rgb::new(r, g, b)), None);
        });

        wire_entry_commit(control, state, ui, |s, u| {
            let r = u.rgb[0].parse_entry_value().unwrap_or_else(|| u.rgb[0].scale.value());
            let g = u.rgb[1].parse_entry_value().unwrap_or_else(|| u.rgb[1].scale.value());
            let b = u.rgb[2].parse_entry_value().unwrap_or_else(|| u.rgb[2].scale.value());
            let rgb = Rgb::new(
                r.round().clamp(0.0, 255.0) as u8,
                g.round().clamp(0.0, 255.0) as u8,
                b.round().clamp(0.0, 255.0) as u8,
            );
            apply_color(s, u, ColorMapping::from_rgb(rgb), None);
        });
    }
}

fn wire_cmyk_controls(state: &AppState, ui: &UiHandles) {
    for control in &ui.cmyk {
        let state_s = state.clone();
        let ui_s = ui.clone();
        control.scale.connect_value_changed(move |_| {
            if state_s.is_updating.get() {
                return;
            }
            let cmyk = Cmyk::new(
                ui_s.cmyk[0].scale.value(),
                ui_s.cmyk[1].scale.value(),
                ui_s.cmyk[2].scale.value(),
                ui_s.cmyk[3].scale.value(),
            );
            apply_color(&state_s, &ui_s, ColorMapping::from_rgb(cmyk.to_rgb()), None);
        });

        wire_entry_commit(control, state, ui, |s, u| {
            let cmyk = Cmyk::new(
                u.cmyk[0].parse_entry_value().unwrap_or_else(|| u.cmyk[0].scale.value()),
                u.cmyk[1].parse_entry_value().unwrap_or_else(|| u.cmyk[1].scale.value()),
                u.cmyk[2].parse_entry_value().unwrap_or_else(|| u.cmyk[2].scale.value()),
                u.cmyk[3].parse_entry_value().unwrap_or_else(|| u.cmyk[3].scale.value()),
            );
            apply_color(s, u, ColorMapping::from_rgb(cmyk.to_rgb()), None);
        });
    }
}

fn wire_hsl_controls(state: &AppState, ui: &UiHandles) {
    for control in &ui.hsl {
        let state_s = state.clone();
        let ui_s = ui.clone();
        control.scale.connect_value_changed(move |_| {
            if state_s.is_updating.get() {
                return;
            }
            let hsl = Hsl::new(
                ui_s.hsl[0].scale.value(),
                ui_s.hsl[1].scale.value(),
                ui_s.hsl[2].scale.value(),
            );
            apply_color(&state_s, &ui_s, ColorMapping::from_rgb(hsl.to_rgb()), None);
        });

        wire_entry_commit(control, state, ui, |s, u| {
            let hsl = Hsl::new(
                u.hsl[0].parse_entry_value().unwrap_or_else(|| u.hsl[0].scale.value()),
                u.hsl[1].parse_entry_value().unwrap_or_else(|| u.hsl[1].scale.value()),
                u.hsl[2].parse_entry_value().unwrap_or_else(|| u.hsl[2].scale.value()),
            );
            apply_color(s, u, ColorMapping::from_rgb(hsl.to_rgb()), None);
        });
    }
}

fn wire_lab_controls(state: &AppState, ui: &UiHandles) {
    for control in &ui.lab {
        let state_s = state.clone();
        let ui_s = ui.clone();
        control.scale.connect_value_changed(move |_| {
            if state_s.is_updating.get() {
                return;
            }
            let lab = Lab::new(
                ui_s.lab[0].scale.value(),
                ui_s.lab[1].scale.value(),
                ui_s.lab[2].scale.value(),
            );
            apply_color(&state_s, &ui_s, ColorMapping::from_rgb(lab.to_rgb()), None);
        });

        wire_entry_commit(control, state, ui, |s, u| {
            let lab = Lab::new(
                u.lab[0].parse_entry_value().unwrap_or_else(|| u.lab[0].scale.value()),
                u.lab[1].parse_entry_value().unwrap_or_else(|| u.lab[1].scale.value()),
                u.lab[2].parse_entry_value().unwrap_or_else(|| u.lab[2].scale.value()),
            );
            apply_color(s, u, ColorMapping::from_rgb(lab.to_rgb()), None);
        });
    }
}

fn wire_entry_commit<F>(control: &ChannelControl, state: &AppState, ui: &UiHandles, on_commit: F)
where
    F: Fn(&AppState, &UiHandles) + Clone + 'static,
{
    {
        let s = state.clone();
        let u = ui.clone();
        let cb = on_commit.clone();
        control.entry.connect_activate(move |_| {
            if s.is_updating.get() {
                return;
            }
            cb(&s, &u);
        });
    }

    let focus = EventControllerFocus::new();
    {
        let s = state.clone();
        let u = ui.clone();
        let ctrl = control.clone();
        focus.connect_leave(move |_| {
            if s.is_updating.get() {
                return;
            }
            let current = ctrl.scale.value();
            match ctrl.parse_entry_value() {
                Some(parsed) if (parsed - current).abs() > 0.05 => on_commit(&s, &u),
                Some(_) => {
                    s.is_updating.set(true);
                    ctrl.set_display_value(current);
                    s.is_updating.set(false);
                }
                None => {
                    s.is_updating.set(true);
                    ctrl.set_display_value(current);
                    s.is_updating.set(false);
                }
            }
        });
    }
    control.entry.add_controller(focus);
}

fn apply_color(
    state: &AppState,
    ui: &UiHandles,
    mapping: ColorMapping,
    explicit_swatch_idx: Option<usize>,
) {
    state.is_updating.set(true);

    // Match active swatch border automatically if color matches an existing swatch
    let matched_idx = explicit_swatch_idx.or_else(|| {
        state
            .swatches
            .borrow()
            .iter()
            .position(|c| c.hex == mapping.hex)
    });
    state.active_swatch_idx.set(matched_idx);

    let hex_digits = mapping.hex.trim_start_matches('#');
    ui.color_name_label.set_text(mapping.name());
    ui.hex_label.set_text(&format!("# {hex_digits}"));

    let fg = if mapping.rgb.prefers_light_text() {
        "#FFFFFF"
    } else {
        "#111827"
    };
    ui.hero_css.load_from_data(&format!(
        "#color-hero {{ background-color: {}; color: {fg}; }}\n\
         #color-hero label {{ color: {fg}; }}\n\
         #color-hero button.copy-icon-btn {{ color: {fg}; }}",
        mapping.hex
    ));

    // RGB sliders
    ui.rgb[0].set_display_value(f64::from(mapping.rgb.red));
    ui.rgb[1].set_display_value(f64::from(mapping.rgb.green));
    ui.rgb[2].set_display_value(f64::from(mapping.rgb.blue));

    // CMYK sliders
    ui.cmyk[0].set_display_value(mapping.cmyk.cyan);
    ui.cmyk[1].set_display_value(mapping.cmyk.magenta);
    ui.cmyk[2].set_display_value(mapping.cmyk.yellow);
    ui.cmyk[3].set_display_value(mapping.cmyk.black);

    // HSL sliders
    ui.hsl[0].set_display_value(mapping.hsl.hue);
    ui.hsl[1].set_display_value(mapping.hsl.saturation);
    ui.hsl[2].set_display_value(mapping.hsl.lightness);

    // LAB sliders
    ui.lab[0].set_display_value(mapping.lab.lightness);
    ui.lab[1].set_display_value(mapping.lab.a);
    ui.lab[2].set_display_value(mapping.lab.b);

    *state.current_color.borrow_mut() = mapping;
    update_active_swatch_class(ui, matched_idx);

    state.is_updating.set(false);
}

fn update_active_swatch_class(ui: &UiHandles, active_idx: Option<usize>) {
    let mut child = ui.swatch_list_box.first_child();
    let mut idx = 0usize;
    while let Some(widget) = child {
        if active_idx == Some(idx) {
            widget.add_css_class("swatch-active");
        } else {
            widget.remove_css_class("swatch-active");
        }
        child = widget.next_sibling();
        idx += 1;
    }
}

fn rebuild_swatches(state: &AppState, ui: &UiHandles) {
    while let Some(child) = ui.swatch_list_box.first_child() {
        ui.swatch_list_box.remove(&child);
    }

    let colors = state.swatches.borrow().clone();
    let active_idx = state.active_swatch_idx.get();

    let mut css = String::new();
    for (idx, color) in colors.iter().enumerate() {
        let widget_name = format!("swatch-item-{idx}");
        css.push_str(&format!(
            "#{widget_name} {{ background-color: {}; }}\n",
            color.hex
        ));

        let btn = Button::new();
        btn.set_widget_name(&widget_name);
        btn.add_css_class("swatch-tile");
        if active_idx == Some(idx) {
            btn.add_css_class("swatch-active");
        }
        btn.set_tooltip_text(Some(&format!(
            "{} ({})\nKlik kanan untuk hapus",
            color.name(),
            color.hex
        )));

        // Left-click: select swatch
        {
            let state_click = state.clone();
            let ui_click = ui.clone();
            let chosen = color.clone();
            btn.connect_clicked(move |_| {
                apply_color(&state_click, &ui_click, chosen.clone(), Some(idx));
            });
        }

        // Right-click: remove swatch if more than 1 remains (deferred out of gesture dispatch)
        let right_click = GestureClick::new();
        right_click.set_button(3);
        {
            let state_rm = state.clone();
            let ui_rm = ui.clone();
            right_click.connect_released(move |_, _, _, _| {
                let state_idle = state_rm.clone();
                let ui_idle = ui_rm.clone();
                glib::idle_add_local_once(move || {
                    let mut list = state_idle.swatches.borrow_mut();
                    if list.len() <= 1 {
                        drop(list);
                        show_toast(&state_idle, &ui_idle, "Minimal 1 warna harus tersisa");
                        return;
                    }
                    if idx >= list.len() {
                        return;
                    }
                    let removed = list.remove(idx);
                    let next_active = state_idle.active_swatch_idx.get().and_then(|active| {
                        if active == idx {
                            Some(idx.min(list.len() - 1))
                        } else if active > idx {
                            Some(active - 1)
                        } else {
                            Some(active)
                        }
                    });
                    let next_color = next_active.map(|i| list[i].clone());
                    drop(list);

                    if let Some(c) = next_color {
                        rebuild_swatches(&state_idle, &ui_idle);
                        apply_color(&state_idle, &ui_idle, c, next_active);
                    } else {
                        rebuild_swatches(&state_idle, &ui_idle);
                    }
                    show_toast(&state_idle, &ui_idle, &format!("Dihapus: {}", removed.hex));
                });
            });
        }
        btn.add_controller(right_click);

        ui.swatch_list_box.append(&btn);
    }

    ui.swatches_css.load_from_data(&css);
}

fn open_export_dialog(state: &AppState, ui: &UiHandles, format: ExportFormat) {
    let ext = format.extension();
    let default_name = format!("palette.{ext}");

    let filter = FileFilter::new();
    filter.set_name(Some(format.label()));
    filter.add_pattern(&format!("*.{ext}"));

    let dialog = FileChooserNative::builder()
        .title(&format!("Ekspor sebagai {}", format.label()))
        .transient_for(&ui.window)
        .action(FileChooserAction::Save)
        .modal(true)
        .accept_label("Simpan")
        .cancel_label("Batal")
        .build();
    dialog.set_current_name(&default_name);
    dialog.add_filter(&filter);

    let state_resp = state.clone();
    let ui_resp = ui.clone();
    dialog.connect_response(move |dlg, response| {
        if response == ResponseType::Accept {
            if let Some(file) = dlg.file() {
                if let Some(mut path) = file.path() {
                    let has_matching_ext = path
                        .extension()
                        .and_then(|s| s.to_str())
                        .map(|s| s.eq_ignore_ascii_case(ext))
                        .unwrap_or(false);
                    if !has_matching_ext {
                        path.set_extension(ext);
                    }

                    let mut palette = state_resp.swatches.borrow().clone();
                    if palette.is_empty() {
                        palette.push(state_resp.current_color.borrow().clone());
                    }
                    let bytes = export_palette(DEFAULT_PALETTE_NAME, &palette, format);

                    let display_name = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or(&default_name)
                        .to_string();

                    match fs::write(&path, bytes) {
                        Ok(()) => {
                            show_toast(
                                &state_resp,
                                &ui_resp,
                                &format!("Berhasil diekspor: {display_name}"),
                            );
                        }
                        Err(err) => {
                            show_toast(
                                &state_resp,
                                &ui_resp,
                                &format!("Gagal ekspor: {err}"),
                            );
                        }
                    }
                }
            }
        }
        // Release dialog reference once finished
        state_resp.active_dialog.borrow_mut().take();
    });

    // Keep dialog alive until response callback runs
    *state.active_dialog.borrow_mut() = Some(dialog.clone());
    dialog.show();
}

fn update_lamp_dot(lamp: IndicatorLamp, dot: &GtkBox) {
    for cls in ["lamp-off", "lamp-ready", "lamp-scanning", "lamp-locked"] {
        dot.remove_css_class(cls);
    }
    let cls = match lamp {
        IndicatorLamp::Off => "lamp-off",
        IndicatorLamp::CameraReady => "lamp-ready",
        IndicatorLamp::Scanning => "lamp-scanning",
        IndicatorLamp::ColorLocked => "lamp-locked",
    };
    dot.add_css_class(cls);
}

fn add_color_to_palette(
    state: &AppState,
    ui: &UiHandles,
    color: ColorMapping,
    source_label: Option<&str>,
) {
    let mut list = state.swatches.borrow_mut();
    let (idx, already_exists) = match list.iter().position(|c| c.hex == color.hex) {
        Some(existing) => (existing, true),
        None => {
            list.push(color.clone());
            (list.len() - 1, false)
        }
    };
    drop(list);

    if !already_exists {
        rebuild_swatches(state, ui);
    }
    apply_color(state, ui, color.clone(), Some(idx));

    let msg = match (source_label, already_exists) {
        (Some(src), false) => format!("{src}: {} ditambahkan", color.hex),
        (Some(src), true) => format!("{src}: {} sudah ada di palet", color.hex),
        (None, false) => format!("Ditambahkan: {}", color.hex),
        (None, true) => format!("{} sudah ada di palet", color.hex),
    };
    show_toast(state, ui, &msg);
}

fn start_fill_light_scan(state: &AppState, ui: &UiHandles) {
    let seq = state.scan_seq.get().wrapping_add(1);
    state.scan_seq.set(seq);
    state.scan_capturing.set(false);

    // Turn ON bright pure white fill-light indicator BEFORE capturing color
    ui.camera_button.set_sensitive(false);
    ui.eyedropper_button.set_sensitive(false);
    ui.header_bar.add_css_class("fill-light-header");
    ui.fill_light_overlay.set_visible(true);
    ui.fill_light_title.set_text("Lampu putih menyala");
    ui.fill_light_hint
        .set_text("Arahkan benda ke kamera depan laptop");
    ui.fill_light_progress.set_fraction(0.0);
    ui.fill_light_capture_btn.set_sensitive(true);
    update_lamp_dot(IndicatorLamp::Scanning, &ui.lamp_dot);

    // 1.2s white illumination warm-up before auto-capturing (12 ticks x 100ms)
    let total_ticks: u32 = 12;
    let tick = Rc::new(Cell::new(0u32));
    let state_timer = state.clone();
    let ui_timer = ui.clone();
    glib::timeout_add_local(Duration::from_millis(100), move || {
        if state_timer.scan_seq.get() != seq || state_timer.scan_capturing.get() {
            return glib::ControlFlow::Break;
        }
        let next = tick.get() + 1;
        tick.set(next);
        ui_timer
            .fill_light_progress
            .set_fraction((next as f64 / total_ticks as f64).clamp(0.0, 1.0));

        if next >= total_ticks {
            trigger_camera_capture(&state_timer, &ui_timer, seq);
            glib::ControlFlow::Break
        } else {
            glib::ControlFlow::Continue
        }
    });
}

fn trigger_camera_capture(state: &AppState, ui: &UiHandles, seq: u64) {
    if state.scan_seq.get() != seq || state.scan_capturing.get() {
        return;
    }
    state.scan_capturing.set(true);
    ui.fill_light_capture_btn.set_sensitive(false);
    ui.fill_light_progress.set_fraction(1.0);
    ui.fill_light_title.set_text("Memindai warna...");
    ui.fill_light_hint
        .set_text("Tahan benda tetap di depan kamera, lampu putih tetap menyala");

    let state_done = state.clone();
    let ui_done = ui.clone();
    capture_front_camera_async(move |result| {
        if state_done.scan_seq.get() != seq {
            return;
        }
        state_done.scan_capturing.set(false);
        hide_fill_light(&ui_done);

        match result {
            Ok(mapped) => {
                update_lamp_dot(IndicatorLamp::ColorLocked, &ui_done.lamp_dot);
                add_color_to_palette(&state_done, &ui_done, mapped, Some("Kamera"));

                // Turn indicator lamp off shortly after lock
                let lamp_seq = state_done.lamp_seq.get().wrapping_add(1);
                state_done.lamp_seq.set(lamp_seq);
                let seq_cell = Rc::clone(&state_done.lamp_seq);
                let dot_ref = ui_done.lamp_dot.clone();
                glib::timeout_add_local_once(Duration::from_millis(1600), move || {
                    if seq_cell.get() == lamp_seq {
                        update_lamp_dot(IndicatorLamp::Off, &dot_ref);
                    }
                });
            }
            Err(msg) => {
                update_lamp_dot(IndicatorLamp::Off, &ui_done.lamp_dot);
                show_toast_with_duration(&state_done, &ui_done, &msg, 4500);
            }
        }
    });
}

fn hide_fill_light(ui: &UiHandles) {
    ui.fill_light_overlay.set_visible(false);
    ui.header_bar.remove_css_class("fill-light-header");
    ui.camera_button.set_sensitive(true);
    ui.eyedropper_button.set_sensitive(true);
}

fn show_toast(state: &AppState, ui: &UiHandles, message: &str) {
    show_toast_with_duration(state, ui, message, 2200);
}

fn show_toast_with_duration(state: &AppState, ui: &UiHandles, message: &str, ms: u64) {
    let seq = state.toast_seq.get().wrapping_add(1);
    state.toast_seq.set(seq);

    ui.toast_label.set_text(message);
    ui.toast_label.set_visible(true);

    let seq_cell = Rc::clone(&state.toast_seq);
    let label_ref = ui.toast_label.clone();
    glib::timeout_add_local_once(Duration::from_millis(ms), move || {
        if seq_cell.get() == seq {
            label_ref.set_visible(false);
        }
    });
}
