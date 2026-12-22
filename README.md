# Eyecam Droper (Eye Dropper Cam)

`eyecam-droper` adalah aplikasi dan library Rust untuk mengambil sampel warna (*color dropper*) menggunakan kamera depan secara *headless* (tanpa preview/mirror) maupun dengan antarmuka pengguna (UI) **GTK4** sesuai wireframe.

## Fitur Utama

- **UI GTK4 Sesuai Wireframe (`ui`)**:
  - **HeaderBar native GTK4** dengan judul `Eye Dropper Cam`, tombol **Eyedropper Layar** (`color-select-symbolic`), tombol **Kamera Depan** (`camera-web-symbolic` + lampu indikator *headless*), dan tombol pill biru **`Export`** di kanan.
  - **Eyedropper dalam Layar**: Mengambil warna dari piksel mana pun di layar menggunakan XDG Desktop Portal (`org.freedesktop.portal.Screenshot.PickColor`) lewat D-Bus native (`gio::DBusConnection`), mendukung **Wayland & X11**, dan langsung menambahkan warna ke palet swatch.
  - **Kamera Depan Laptop (Headless V4L2)**: Mendeteksi perangkat capture `/dev/video*` (`index == 0`) secara otomatis, membaca frame RGB *raw* via `ffmpeg` di *background thread* tanpa membuka preview/mirror, mengambil sampel tengah ROI, lalu langsung menambahkan warna ke palet swatch.
  - **Hero Warna Aktif** dengan nama warna otomatis (pencocokan jarak perseptual CIE76 `Delta-E`), kontras teks adaptif (WCAG), kode HEX besar (`# 2F7427`), dan **tombol ikon salin** di samping kode HEX (menyalin `#RRGGBB` ke clipboard dengan umpan balik ikon centang + toast).
  - **Strip Palet Swatch** dengan bingkai biru untuk warna aktif, klik untuk memilih, tombol **`+`** untuk menyimpan warna saat ini ke palet, dan klik kanan untuk menghapus swatch.
  - **Panel Editor 4 Ruang Warna**: Tab vertikal `RGB`, `CMYK`, `HSL`, dan `LAB` dengan slider vertikal interaktif (maksimum di atas) serta kolom input nilai yang tersinkronisasi dua arah:
    - **RGB**: 3 kolom (`R`, `G`, `B`)
    - **CMYK**: 4 kolom (`C`, `M`, `Y`, `K`)
    - **HSL**: 3 kolom (`H`, `S`, `L`)
    - **LAB**: 3 kolom (`L*`, `a*`, `b*`)
- **Ekspor Multi-Format (`export`)**:
  - **`.ase`** — Adobe Swatch Exchange (Photoshop, Illustrator, InDesign)
  - **`.aco`** — Adobe Color Swatch v1 + v2 (Photoshop)
  - **`.ai`** — Dokumen vektor swatch Adobe Illustrator (PDF 1.4-compatible)
  - **`.clr`** — Apple Color List (`NSKeyedArchiver` XML plist untuk macOS Color Picker)
  - **`.css`** — CSS Custom Properties (`:root`)
  - **`.json`** — Token desain terstruktur JSON
  - **`.txt`** — Teks biasa lengkap (HEX, RGB, CMYK, HSL, LAB)
- **Konversi & Penamaan Warna (`color`)**:
  - Konversi dua arah: `RGB` ↔ `CMYK`, `RGB` ↔ `HSL`, `RGB` ↔ `CIE LAB` (D65).
  - `ColorMapping`, `Rgb::nearest_name`, dan `Rgb::prefers_light_text`.
- **Kontroler Pemindaian Kamera Headless (`scanner`)**:
  - Abstraksi backend via `FrontCameraBackend` dengan `SimulatedFrontCamera` dan `sample_center_roi`.

## Struktur Proyek

```text
Eyecam-Droper/
├── Cargo.toml          # Konfigurasi paket, fitur (`ui`), dan dependensi (`gtk4`)
├── README.md           # Dokumentasi proyek
└── src/
    ├── lib.rs          # Entry point library (`color`, `export`, `scanner`, `ui`)
    ├── main.rs         # Entry point biner (mode UI GTK4 atau mode headless CLI)
    ├── color.rs        # Konversi dua arah warna, kontras WCAG, & penamaan warna
    ├── export.rs       # Generator ekspor `.ase`, `.aco`, `.ai`, `.clr`, `.css`, `.json`, `.txt`
    ├── scanner.rs      # Logika pemindaian kamera headless, `V4l2FrontCamera`, & `SimulatedFrontCamera`
    └── ui/
        ├── mod.rs      # Implementasi antarmuka GTK4 sesuai wireframe
        ├── picker.rs   # Eyedropper layar (XDG Portal D-Bus) & capture kamera async
        └── style.css   # Styling CSS GTK4
```

## Cara Menjalankan

### 1. Mode UI (Default - GTK4)
```bash
cargo run
```

### 2. Mode Headless (Tanpa UI / CLI)
```bash
cargo run --no-default-features
```

### 3. Build & Test
```bash
# Menjalankan semua unit test (color, export, scanner)
cargo test

# Build tanpa UI
cargo build --no-default-features
```
