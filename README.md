<p align="center">
  <a href="https://github.com/external-user-84/FotoMarker/releases">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset=".github/img/banner-en-dark.webp">
      <img src=".github/img/banner-en-light.webp" alt="FotoMarker - thousands of photos from an event, keep the best ones" width="100%">
    </picture>
  </a>
</p>

<p align="center">
  <a href="https://github.com/external-user-84/FotoMarker/actions/workflows/ci.yml"><img src="https://github.com/external-user-84/FotoMarker/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="CHANGELOG.md"><img src="https://img.shields.io/github/v/tag/external-user-84/FotoMarker?label=version&color=2ea556" alt="Latest version"></a>
  <img src="https://img.shields.io/badge/Windows-10_%7C_11-0078d4" alt="Windows 10, 11">
  <img src="https://img.shields.io/badge/Rust-2024-b7410e?logo=rust&logoColor=white" alt="Rust">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-5f5356" alt="License GPL-3.0-or-later"></a>
</p>

<p align="center">
  <a href="https://github.com/external-user-84/FotoMarker/releases/download/v0.2.1/FotoMarker.exe"><b>Download</b></a> &nbsp;|&nbsp;
  <a href="#how-it-works"><b>How it works</b></a> &nbsp;|&nbsp;
  <a href="#formats"><b>Formats</b></a> &nbsp;|&nbsp;
  <a href="CHANGELOG.md"><b>What is new</b></a> &nbsp;|&nbsp;
  <a href="README.pl.md"><b>Po polsku</b></a>
</p>

# FotoMarker

**FotoMarker** is a small photo viewer for Windows with one job: going through thousands of photos from an event, marking the good ones and copying them out for editing. It is a single `.exe` file, nothing to install.

It was made because of one folder with over 3,500 photos, and because other viewers did not let me mark the best ones along the way.

## What it looks like

![Thumbnails of a folder; marked photos have a green frame and a star](.github/img/window-grid-en.webp)

| Full screen, photo marked with Space | After Esc: only the marked photos |
|:---:|:---:|
| ![A photo on the whole screen with a green frame and a star](.github/img/full-screen-en.webp) | ![The window showing seven marked photos](.github/img/window-marked-en.webp) |

<p align="center"><sub>The landscapes in the screenshots are generated sample pictures.</sub></p>

## How it works

1. **Open folder** shows thumbnails of the photos in it.
2. **Double-click** a photo to see it full screen.
3. Go through the photos with the keyboard:

   | Key | What it does |
   |:---:|---|
   | <kbd>←</kbd> <kbd>→</kbd> | previous, next photo |
   | <kbd>Space</kbd> | mark the photo, or take the mark off |
   | <kbd>Esc</kbd> | leave full screen and show only the marked photos |

4. **Copy selected** or **Move selected** puts the marked photos in a folder you choose.

**All** brings the whole folder back, at the photo you stopped on.

## Good to know

- **You can stop at any time.** Marks are saved after every press of Space, in a small text file `fotomarker.txt` in the photo folder. Open the folder again and carry on. The file disappears when nothing is marked.
- **Nothing is overwritten.** If the destination already has a different `IMG_1.jpg`, the new one becomes `IMG_1 (2).jpg`. Copying the same photos again skips the ones already there.
- **Large folders are fine.** Thumbnails on the screen are made first and the rest in the background, so you can start right away. Neighbouring photos are loaded ahead. With 3,600 photos of 24 megapixels the program took about 160 MB of memory.
- **In English and Polish.** The program starts in Polish on a Polish Windows and in English on any other. The list at the bottom of the window switches the language, and the program remembers it.
- **Private.** No account, no statistics, and your photos stay on your computer.

## Formats

JPG, PNG, WebP, GIF (first frame), BMP and TIFF. HEIC and AVIF open when Windows has the matching extensions from the Microsoft Store. Photos are rotated the way the camera recorded it.

**Not supported yet:** camera RAW files, subfolders, colour profiles (photos in Adobe RGB or Display P3 may look slightly muted).

## Installing

Download **[FotoMarker.exe](https://github.com/external-user-84/FotoMarker/releases/download/v0.2.1/FotoMarker.exe)** and run it from any folder. You can also drop a folder with photos onto the file. All versions are in [Releases](https://github.com/external-user-84/FotoMarker/releases), under **Assets**.

Needs 64-bit Windows 10 or 11.

> [!IMPORTANT]
> The program is not digitally signed, so on first start Windows may show "Windows protected your PC" ("More info" → "Run anyway"). The SHA-256 checksum is next to every release.

## Building from source

You need [Rust](https://rustup.rs/) and the C++ build tools from Visual Studio.

```powershell
git clone https://github.com/external-user-84/FotoMarker.git
cd FotoMarker
cargo build --release
```

The program appears in `target/release/FotoMarker.exe`. `cargo test` runs the tests.

<details>
<summary><b>What is where in the code</b></summary>

<br>

| File | What it does |
|---|---|
| `src/main.rs` | the window: thumbnails, full screen, buttons |
| `src/decode.rs` | reading photos: Windows Imaging Component first, the `image` crate as a fallback |
| `src/lang.rs` | the language of the interface |
| `src/loader.rs` | loading in the background, most urgent photos first |
| `src/marks.rs` | saving marks |
| `src/transfer.rs` | copying and moving |

The interface is made with [egui](https://github.com/emilk/egui).

</details>

## Help and contributing

Something does not work, or you miss a feature? [Open an issue](https://github.com/external-user-84/FotoMarker/issues/new/choose). You do not have to be a programmer: a good description of what went wrong is just as valuable.

## License

[GPL-3.0-or-later](LICENSE), © 2026 Jakub Górny. The program comes without any warranty.
