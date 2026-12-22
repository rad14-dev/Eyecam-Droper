use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use gtk4::gio::{self, BusType, Cancellable, DBusCallFlags, DBusSignalFlags};
use gtk4::glib::prelude::ToVariant;
use gtk4::glib::{self, ControlFlow, Variant, VariantDict};

use crate::color::{ColorMapping, Rgb};
use crate::scanner::{EyecamController, ScanConfig, ScanState, V4l2FrontCamera};

static PICK_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Debug)]
pub enum ScreenPickResult {
    Picked(Rgb),
    Cancelled,
    Error(String),
}

/// Launches the native OS on-screen eyedropper via XDG Desktop Portal
/// (`org.freedesktop.portal.Screenshot.PickColor`). Works on both Wayland and X11.
pub fn pick_screen_color<F>(on_done: F)
where
    F: FnOnce(ScreenPickResult) + 'static,
{
    let connection = match gio::bus_get_sync(BusType::Session, Cancellable::NONE) {
        Ok(conn) => conn,
        Err(err) => {
            on_done(ScreenPickResult::Error(format!(
                "Tidak dapat terhubung ke D-Bus session: {err}"
            )));
            return;
        }
    };

    let sender_name = match connection.unique_name() {
        Some(name) => name.trim_start_matches(':').replace('.', "_"),
        None => {
            on_done(ScreenPickResult::Error(
                "Koneksi D-Bus tidak memiliki unique name".to_string(),
            ));
            return;
        }
    };

    let token_id = PICK_COUNTER.fetch_add(1, Ordering::Relaxed);
    let handle_token = format!("eyecam_pick_{token_id}");
    let request_path = format!("/org/freedesktop/portal/desktop/request/{sender_name}/{handle_token}");

    let (tx, rx) = mpsc::channel::<ScreenPickResult>();

    // Subscribe to Request::Response BEFORE invoking PickColor to avoid race conditions.
    let tx_sig = tx.clone();
    let sub_id = connection.signal_subscribe(
        Some("org.freedesktop.portal.Desktop"),
        Some("org.freedesktop.portal.Request"),
        Some("Response"),
        Some(&request_path),
        None,
        DBusSignalFlags::NONE,
        move |_conn, _sender, _path, _iface, _signal, params| {
            let response_code = params.child_value(0).get::<u32>().unwrap_or(2);
            let result = match response_code {
                0 => {
                    let results_variant = params.child_value(1);
                    let dict = VariantDict::new(Some(&results_variant));
                    match dict.lookup::<(f64, f64, f64)>("color") {
                        Ok(Some((r, g, b))) => ScreenPickResult::Picked(Rgb::new(
                            (r.clamp(0.0, 1.0) * 255.0).round() as u8,
                            (g.clamp(0.0, 1.0) * 255.0).round() as u8,
                            (b.clamp(0.0, 1.0) * 255.0).round() as u8,
                        )),
                        _ => ScreenPickResult::Error(
                            "Portal tidak mengembalikan data warna".to_string(),
                        ),
                    }
                }
                1 => ScreenPickResult::Cancelled,
                _ => ScreenPickResult::Error(
                    "Eyedropper gagal dijalankan oleh portal desktop".to_string(),
                ),
            };
            let _ = tx_sig.send(result);
        },
    );

    // Build `(parent_window: s, options: a{sv})` arguments for PickColor.
    let mut options: HashMap<String, Variant> = HashMap::new();
    options.insert("handle_token".to_string(), handle_token.to_variant());
    let args = ("", options).to_variant();

    let tx_call = tx;
    connection.call(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Screenshot",
        "PickColor",
        Some(&args),
        None,
        DBusCallFlags::NONE,
        -1,
        Cancellable::NONE,
        move |res| {
            if let Err(err) = res {
                let _ = tx_call.send(ScreenPickResult::Error(format!(
                    "Eyedropper layar tidak tersedia: {err}"
                )));
            }
        },
    );

    let mut callback = Some(on_done);
    let mut subscription = Some(sub_id);
    glib::timeout_add_local(Duration::from_millis(40), move || {
        match rx.try_recv() {
            Ok(result) => {
                if let Some(id) = subscription.take() {
                    connection.signal_unsubscribe(id);
                }
                if let Some(cb) = callback.take() {
                    cb(result);
                }
                ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => ControlFlow::Continue,
            Err(mpsc::TryRecvError::Disconnected) => {
                if let Some(id) = subscription.take() {
                    connection.signal_unsubscribe(id);
                }
                ControlFlow::Break
            }
        }
    });
}

/// Captures a single stabilized color sample from the real laptop front camera
/// in headless mode (`PREVIEW_DISABLED = true`) on a background thread.
pub fn capture_front_camera_async<F>(on_done: F)
where
    F: FnOnce(Result<ColorMapping, String>) + 'static,
{
    let (tx, rx) = mpsc::channel::<Result<ColorMapping, String>>();

    thread::spawn(move || {
        let mut controller =
            EyecamController::new(V4l2FrontCamera::auto_detect(), ScanConfig::default());

        let result = (|| -> Result<ColorMapping, String> {
            controller
                .start_camera()
                .map_err(|e| e.to_string())?;
            controller
                .begin_scanning()
                .map_err(|e| e.to_string())?;

            let mapped = match controller.capture_now() {
                Ok(ScanState::ColorMapped { current, .. }) => current.clone(),
                Ok(_) => {
                    let _ = controller.finish();
                    return Err("Warna gagal dipetakan dari frame kamera".to_string());
                }
                Err(err) => {
                    let _ = controller.finish();
                    return Err(err.to_string());
                }
            };

            let _ = controller.finish();
            Ok(mapped)
        })();

        let _ = tx.send(result);
    });

    let mut callback = Some(on_done);
    glib::timeout_add_local(Duration::from_millis(50), move || {
        match rx.try_recv() {
            Ok(result) => {
                if let Some(cb) = callback.take() {
                    cb(result);
                }
                ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => ControlFlow::Continue,
            Err(mpsc::TryRecvError::Disconnected) => {
                if let Some(cb) = callback.take() {
                    cb(Err("Proses kamera berhenti tak terduga".to_string()));
                }
                ControlFlow::Break
            }
        }
    });
}
