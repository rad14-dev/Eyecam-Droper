use std::collections::VecDeque;
use std::fmt;

use crate::color::{ColorMapping, Lab, Rgb};

/// Pixel layout of raw frames coming from the front camera sensor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    Rgb8,
    Rgba8,
}

impl PixelFormat {
    pub const fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Rgb8 => 3,
            Self::Rgba8 => 4,
        }
    }
}

/// Raw camera frame read in the background (never rendered as a mirror/preview).
#[derive(Debug, Clone)]
pub struct FrameBuffer {
    pub width: usize,
    pub height: usize,
    pub format: PixelFormat,
    pub data: Vec<u8>,
}

impl FrameBuffer {
    pub fn new(width: usize, height: usize, format: PixelFormat, data: Vec<u8>) -> Result<Self, ScannerError> {
        let expected_len = width
            .checked_mul(height)
            .and_then(|px| px.checked_mul(format.bytes_per_pixel()))
            .ok_or(ScannerError::InvalidFrameDimensions)?;

        if width == 0 || height == 0 || data.len() != expected_len {
            return Err(ScannerError::InvalidFrameDimensions);
        }

        Ok(Self {
            width,
            height,
            format,
            data,
        })
    }

    /// Generates a solid-color synthetic frame (useful for testing and demo mode).
    pub fn solid(width: usize, height: usize, rgb: Rgb) -> Self {
        let mut data = Vec::with_capacity(width * height * 3);
        for _ in 0..(width * height) {
            data.push(rgb.red);
            data.push(rgb.green);
            data.push(rgb.blue);
        }
        Self {
            width,
            height,
            format: PixelFormat::Rgb8,
            data,
        }
    }
}

/// Physical/UI indicator light state paired with the front camera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndicatorLamp {
    /// Camera is off; indicator LED is off.
    Off,
    /// Front camera is powered on (headless, no mirror preview) and awaiting object.
    CameraReady,
    /// Actively reading and stabilizing color from the object pressed to the camera.
    Scanning,
    /// Color has been locked and mapped.
    ColorLocked,
}

/// Finite state machine mirroring the Eyecam Droper flowchart.
#[derive(Debug, Clone, PartialEq)]
pub enum ScanState {
    /// Start node: `(Benda Berwarna)` — waiting to turn on the front camera.
    Idle,
    /// `[Kamera Depan Hidup Beserta Indikator Lampu]` (without preview/mirror).
    CameraActive,
    /// `[Tempelkan Benda ke Kamera Depan + System Menscan Warna]`.
    Scanning {
        live_sample: Option<Rgb>,
        stability_progress: f64,
    },
    /// `[System Membaca Warna]` -> `[Warna Dipetakan]`.
    ColorMapped {
        current: ColorMapping,
        uniformity: f64,
    },
    /// End node: `(Selesai)`.
    Finished,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScannerError {
    InvalidFrameDimensions,
    CameraNotActive,
    NoMappedColorToSave,
    HardwareFailure(String),
}

impl fmt::Display for ScannerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFrameDimensions => write!(f, "camera frame buffer dimensions do not match byte length"),
            Self::CameraNotActive => write!(f, "front camera must be active before scanning"),
            Self::NoMappedColorToSave => write!(f, "no color has been mapped yet"),
            Self::HardwareFailure(msg) => write!(f, "camera hardware error: {msg}"),
        }
    }
}

impl std::error::Error for ScannerError {}

/// Abstraction for front-camera capture + indicator lamp without any preview stream.
pub trait FrontCameraBackend {
    /// Powers on the front camera in headless sensor mode (never opens a mirror preview).
    fn start_headless(&mut self) -> Result<(), ScannerError>;

    /// Powers off the front camera sensor.
    fn stop(&mut self) -> Result<(), ScannerError>;

    /// Updates the camera indicator lamp (hardware LED / UI status beacon).
    fn set_indicator_lamp(&mut self, lamp: IndicatorLamp);

    /// Captures one raw frame from the front camera sensor.
    fn read_frame(&mut self) -> Result<FrameBuffer, ScannerError>;
}

/// Configuration for sampling and stabilizing an object pressed against the front camera.
#[derive(Debug, Clone, Copy)]
pub struct ScanConfig {
    /// Fraction of the center frame sampled (`0.1..=1.0`), ignoring peripheral edges.
    pub roi_fraction: f64,
    /// Number of consecutive stable frames required to auto-lock the color.
    pub required_stable_frames: usize,
    /// Maximum CIE76 Delta-E between consecutive frames to count as stable.
    pub max_frame_delta_e: f64,
    /// Maximum RGB channel standard deviation inside the ROI (`0.0..=255.0`).
    pub max_spatial_std_dev: f64,
}

impl Default for ScanConfig {
    fn default() -> Self {
        Self {
            roi_fraction: 0.4,
            required_stable_frames: 4,
            max_frame_delta_e: 3.5,
            max_spatial_std_dev: 22.0,
        }
    }
}

/// Statistics extracted from a single camera frame's center region.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameSample {
    pub rgb: Rgb,
    pub spatial_std_dev: f64,
    pub uniformity_score: f64,
}

/// Samples the center ROI of a raw camera frame and estimates color uniformity.
pub fn sample_center_roi(frame: &FrameBuffer, roi_fraction: f64) -> FrameSample {
    let frac = roi_fraction.clamp(0.1, 1.0);
    let roi_w = ((frame.width as f64) * frac).round().max(1.0) as usize;
    let roi_h = ((frame.height as f64) * frac).round().max(1.0) as usize;

    let start_x = (frame.width - roi_w) / 2;
    let start_y = (frame.height - roi_h) / 2;
    let bpp = frame.format.bytes_per_pixel();

    let mut sum_r: f64 = 0.0;
    let mut sum_g: f64 = 0.0;
    let mut sum_b: f64 = 0.0;
    let mut sum_sq_r: f64 = 0.0;
    let mut sum_sq_g: f64 = 0.0;
    let mut sum_sq_b: f64 = 0.0;
    let mut count: f64 = 0.0;

    for y in start_y..(start_y + roi_h) {
        for x in start_x..(start_x + roi_w) {
            let idx = (y * frame.width + x) * bpp;
            let r = f64::from(frame.data[idx]);
            let g = f64::from(frame.data[idx + 1]);
            let b = f64::from(frame.data[idx + 2]);

            sum_r += r;
            sum_g += g;
            sum_b += b;
            sum_sq_r += r * r;
            sum_sq_g += g * g;
            sum_sq_b += b * b;
            count += 1.0;
        }
    }

    let mean_r = sum_r / count;
    let mean_g = sum_g / count;
    let mean_b = sum_b / count;

    let var_r = (sum_sq_r / count - mean_r * mean_r).max(0.0);
    let var_g = (sum_sq_g / count - mean_g * mean_g).max(0.0);
    let var_b = (sum_sq_b / count - mean_b * mean_b).max(0.0);
    let std_dev = ((var_r + var_g + var_b) / 3.0).sqrt();

    let uniformity_score = (1.0 - (std_dev / 64.0)).clamp(0.0, 1.0);

    FrameSample {
        rgb: Rgb::new(
            mean_r.round().clamp(0.0, 255.0) as u8,
            mean_g.round().clamp(0.0, 255.0) as u8,
            mean_b.round().clamp(0.0, 255.0) as u8,
        ),
        spatial_std_dev: std_dev,
        uniformity_score,
    }
}

/// Core application controller enforcing the flowchart rules:
/// - Front camera operates WITHOUT showing a mirror/camera preview (`PREVIEW_DISABLED = true`).
/// - Indicator lamp tracks camera and scan state.
/// - Supports looping via `add_another_color()` ("Tambah Warna ?") or ending via `finish()` ("Selesai").
pub struct EyecamController<B: FrontCameraBackend> {
    backend: B,
    config: ScanConfig,
    state: ScanState,
    lamp: IndicatorLamp,
    recent_samples: VecDeque<Lab>,
    saved_colors: Vec<ColorMapping>,
}

impl<B: FrontCameraBackend> EyecamController<B> {
    /// Enforces the diagram rule: "Camera Depan menyala tanpa menampilkan tampilan kamera/mirror".
    pub const PREVIEW_DISABLED: bool = true;

    pub fn new(backend: B, config: ScanConfig) -> Self {
        Self {
            backend,
            config,
            state: ScanState::Idle,
            lamp: IndicatorLamp::Off,
            recent_samples: VecDeque::with_capacity(config.required_stable_frames + 1),
            saved_colors: Vec::new(),
        }
    }

    pub const fn state(&self) -> &ScanState {
        &self.state
    }

    pub const fn indicator_lamp(&self) -> IndicatorLamp {
        self.lamp
    }

    pub const fn is_preview_visible(&self) -> bool {
        !Self::PREVIEW_DISABLED
    }

    pub fn saved_colors(&self) -> &[ColorMapping] {
        &self.saved_colors
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    /// Step 1 -> 2: Turns on the front camera (without mirror preview) and activates the indicator lamp.
    pub fn start_camera(&mut self) -> Result<&ScanState, ScannerError> {
        self.backend.start_headless()?;
        self.lamp = IndicatorLamp::CameraReady;
        self.backend.set_indicator_lamp(self.lamp);
        self.recent_samples.clear();
        self.state = ScanState::CameraActive;
        Ok(&self.state)
    }

    /// Step 2 -> 3: Begins scanning when the user places an object against the front camera.
    pub fn begin_scanning(&mut self) -> Result<&ScanState, ScannerError> {
        if matches!(self.state, ScanState::Idle | ScanState::Finished) {
            self.start_camera()?;
        }
        self.lamp = IndicatorLamp::Scanning;
        self.backend.set_indicator_lamp(self.lamp);
        self.recent_samples.clear();
        self.state = ScanState::Scanning {
            live_sample: None,
            stability_progress: 0.0,
        };
        Ok(&self.state)
    }

    /// Reads one frame from the front camera backend and advances the scan state machine.
    pub fn poll_once(&mut self) -> Result<&ScanState, ScannerError> {
        if matches!(self.state, ScanState::Idle | ScanState::Finished) {
            return Err(ScannerError::CameraNotActive);
        }
        if matches!(self.state, ScanState::CameraActive) {
            self.begin_scanning()?;
        }
        if matches!(self.state, ScanState::ColorMapped { .. }) {
            return Ok(&self.state);
        }

        let frame = self.backend.read_frame()?;
        Ok(self.process_frame(&frame))
    }

    /// Processes a raw frame buffer directly during `Scanning` and transitions to `ColorMapped`
    /// once the object color stabilizes against the front camera.
    pub fn process_frame(&mut self, frame: &FrameBuffer) -> &ScanState {
        let sample = sample_center_roi(frame, self.config.roi_fraction);
        let lab = Lab::from_rgb(sample.rgb);

        let is_uniform = sample.spatial_std_dev <= self.config.max_spatial_std_dev;
        let is_temporally_close = self
            .recent_samples
            .back()
            .map(|prev| prev.delta_e(lab) <= self.config.max_frame_delta_e)
            .unwrap_or(true);

        if is_uniform && is_temporally_close {
            self.recent_samples.push_back(lab);
            while self.recent_samples.len() > self.config.required_stable_frames {
                self.recent_samples.pop_front();
            }
        } else {
            self.recent_samples.clear();
            if is_uniform {
                self.recent_samples.push_back(lab);
            }
        }

        let progress = (self.recent_samples.len() as f64
            / self.config.required_stable_frames.max(1) as f64)
            .clamp(0.0, 1.0);

        if self.recent_samples.len() >= self.config.required_stable_frames {
            let mapping = ColorMapping::from_rgb(sample.rgb);
            self.lamp = IndicatorLamp::ColorLocked;
            self.backend.set_indicator_lamp(self.lamp);
            self.state = ScanState::ColorMapped {
                current: mapping,
                uniformity: sample.uniformity_score,
            };
        } else {
            self.lamp = IndicatorLamp::Scanning;
            self.backend.set_indicator_lamp(self.lamp);
            self.state = ScanState::Scanning {
                live_sample: Some(sample.rgb),
                stability_progress: progress,
            };
        }

        &self.state
    }

    /// Immediately locks and maps the current frame without waiting for stability frames.
    pub fn capture_now(&mut self) -> Result<&ScanState, ScannerError> {
        if matches!(self.state, ScanState::Idle | ScanState::Finished) {
            return Err(ScannerError::CameraNotActive);
        }
        let frame = self.backend.read_frame()?;
        let sample = sample_center_roi(&frame, self.config.roi_fraction);
        let mapping = ColorMapping::from_rgb(sample.rgb);
        self.lamp = IndicatorLamp::ColorLocked;
        self.backend.set_indicator_lamp(self.lamp);
        self.state = ScanState::ColorMapped {
            current: mapping,
            uniformity: sample.uniformity_score,
        };
        Ok(&self.state)
    }

    /// Decision `"Tambah Warna ?"` -> YES:
    /// Saves the mapped color, keeps the front camera active (no mirror preview), and loops back to scanning.
    pub fn add_another_color(&mut self) -> Result<&ScanState, ScannerError> {
        let current = match &self.state {
            ScanState::ColorMapped { current, .. } => current.clone(),
            _ => return Err(ScannerError::NoMappedColorToSave),
        };

        self.saved_colors.push(current);
        self.recent_samples.clear();
        self.lamp = IndicatorLamp::Scanning;
        self.backend.set_indicator_lamp(self.lamp);
        self.state = ScanState::Scanning {
            live_sample: None,
            stability_progress: 0.0,
        };
        Ok(&self.state)
    }

    /// Decision `"Tambah Warna ?"` -> NO (`Selesai`):
    /// Saves any active mapped color, turns off the indicator lamp and front camera.
    pub fn finish(&mut self) -> Result<&ScanState, ScannerError> {
        if let ScanState::ColorMapped { current, .. } = &self.state {
            self.saved_colors.push(current.clone());
        }
        self.recent_samples.clear();
        self.lamp = IndicatorLamp::Off;
        self.backend.set_indicator_lamp(self.lamp);
        self.backend.stop()?;
        self.state = ScanState::Finished;
        Ok(&self.state)
    }
}

/// Simulated front-camera backend for desktop testing and development without hardware camera access.
#[derive(Debug)]
pub struct SimulatedFrontCamera {
    active: bool,
    lamp: IndicatorLamp,
    target_color: Rgb,
    frame_width: usize,
    frame_height: usize,
}

impl SimulatedFrontCamera {
    pub fn new(initial_color: Rgb) -> Self {
        Self {
            active: false,
            lamp: IndicatorLamp::Off,
            target_color: initial_color,
            frame_width: 64,
            frame_height: 48,
        }
    }

    pub fn set_object_color(&mut self, color: Rgb) {
        self.target_color = color;
    }

    pub const fn is_active(&self) -> bool {
        self.active
    }

    pub const fn lamp(&self) -> IndicatorLamp {
        self.lamp
    }
}

impl FrontCameraBackend for SimulatedFrontCamera {
    fn start_headless(&mut self) -> Result<(), ScannerError> {
        self.active = true;
        Ok(())
    }

    fn stop(&mut self) -> Result<(), ScannerError> {
        self.active = false;
        Ok(())
    }

    fn set_indicator_lamp(&mut self, lamp: IndicatorLamp) {
        self.lamp = lamp;
    }

    fn read_frame(&mut self) -> Result<FrameBuffer, ScannerError> {
        if !self.active {
            return Err(ScannerError::CameraNotActive);
        }
        Ok(FrameBuffer::solid(
            self.frame_width,
            self.frame_height,
            self.target_color,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_full_flowchart_loop_without_preview() {
        let sim = SimulatedFrontCamera::new(Rgb::new(34, 197, 94));
        let mut controller = EyecamController::new(
            sim,
            ScanConfig {
                required_stable_frames: 3,
                ..Default::default()
            },
        );

        assert!(!controller.is_preview_visible());
        assert_eq!(*controller.state(), ScanState::Idle);

        // 1. Kamera depan hidup beserta indikator lampu
        controller.start_camera().unwrap();
        assert_eq!(*controller.state(), ScanState::CameraActive);
        assert_eq!(controller.indicator_lamp(), IndicatorLamp::CameraReady);

        // 2. Tempelkan benda + scan sampai stabil -> Warna Dipetakan
        controller.begin_scanning().unwrap();
        assert_eq!(controller.indicator_lamp(), IndicatorLamp::Scanning);

        controller.poll_once().unwrap();
        controller.poll_once().unwrap();
        let state = controller.poll_once().unwrap();
        match state {
            ScanState::ColorMapped { current, .. } => {
                assert_eq!(current.hex, "#22C55E");
                assert_eq!(current.rgb, Rgb::new(34, 197, 94));
            }
            other => panic!("expected ColorMapped, got {other:?}"),
        }
        assert_eq!(controller.indicator_lamp(), IndicatorLamp::ColorLocked);

        // 3. Tambah Warna? -> Ya -> loop kembali ke scan tanpa preview
        controller.add_another_color().unwrap();
        assert_eq!(controller.saved_colors().len(), 1);
        assert_eq!(controller.indicator_lamp(), IndicatorLamp::Scanning);
        assert!(!controller.is_preview_visible());

        controller.backend_mut().set_object_color(Rgb::new(59, 130, 246));
        controller.capture_now().unwrap();

        // 4. Tambah Warna? -> Tidak -> Selesai
        controller.finish().unwrap();
        assert_eq!(*controller.state(), ScanState::Finished);
        assert_eq!(controller.indicator_lamp(), IndicatorLamp::Off);
        assert_eq!(controller.saved_colors().len(), 2);
        assert_eq!(controller.saved_colors()[1].hex, "#3B82F6");
    }
}
