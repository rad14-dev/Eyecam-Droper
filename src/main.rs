#[cfg(feature = "ui")]
fn main() -> gtk4::glib::ExitCode {
    eyecam_droper::ui::run()
}

#[cfg(not(feature = "ui"))]
fn main() {
    use eyecam_droper::color::Rgb;
    use eyecam_droper::scanner::{EyecamController, ScanConfig, ScanState, SimulatedFrontCamera};

    let mut controller = EyecamController::new(
        SimulatedFrontCamera::new(Rgb::new(56, 189, 248)),
        ScanConfig::default(),
    );

    controller.start_camera().expect("camera should start");
    controller.begin_scanning().expect("scan should begin");

    loop {
        match controller.poll_once().expect("poll succeeds") {
            ScanState::ColorMapped { current, .. } => {
                println!(
                    "Mapped {} | RGB({}, {}, {}) | CMYK({:.1}%, {:.1}%, {:.1}%, {:.1}%) | HSL({:.1}°, {:.1}%, {:.1}%) | LAB({:.1}, {:.1}, {:.1})",
                    current.hex,
                    current.rgb.red,
                    current.rgb.green,
                    current.rgb.blue,
                    current.cmyk.cyan,
                    current.cmyk.magenta,
                    current.cmyk.yellow,
                    current.cmyk.black,
                    current.hsl.hue,
                    current.hsl.saturation,
                    current.hsl.lightness,
                    current.lab.lightness,
                    current.lab.a,
                    current.lab.b,
                );
                break;
            }
            _ => continue,
        }
    }

    controller.finish().expect("camera should stop");
}
