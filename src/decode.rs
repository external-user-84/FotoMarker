//! Turns an image file into pixels no larger than requested, rotated upright.
//!
//! Windows' own imaging component (WIC) goes first: it can decode a JPEG
//! directly at a reduced size, which is several times faster for camera
//! photos, and it reads HEIC/AVIF when Windows has those codecs. The `image`
//! crate is the fallback, so e.g. WebP works even without the Windows codec.

use std::path::Path;

use image::{ImageDecoder, ImageReader, metadata::Orientation};
use windows::{
    Win32::{
        Foundation::GENERIC_READ,
        Graphics::Imaging::*,
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
                StructuredStorage::PROPVARIANT,
            },
            Variant::VT_UI2,
        },
    },
    core::{HSTRING, Interface, w},
};

/// File extensions shown by the app.
const EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "webp", "gif", "bmp", "tif", "tiff", "heic", "heif",
    "avif",
];

pub fn is_supported(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|s| s.eq_ignore_ascii_case(e)))
}

pub struct Decoded {
    /// Size of `rgba`, after rotation.
    pub size: [usize; 2],
    /// Premultiplied RGBA.
    pub rgba: Vec<u8>,
    /// Size of the photo itself, after rotation.
    pub full_size: [usize; 2],
}

/// One per worker thread.
pub struct Decoder {
    wic: Option<IWICImagingFactory>,
}

impl Decoder {
    pub fn new() -> Self {
        let wic = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()
        };
        Self { wic }
    }

    /// Decodes `path` to fit within `max` pixels. Small images are not enlarged.
    pub fn decode(&self, path: &Path, max: [u32; 2]) -> Result<Decoded, String> {
        if let Some(wic) = &self.wic
            && let Ok(decoded) = decode_wic(wic, path, max)
        {
            return Ok(decoded);
        }
        decode_fallback(path, max).map_err(|e| e.to_string())
    }
}

fn decode_wic(
    wic: &IWICImagingFactory,
    path: &Path,
    max: [u32; 2],
) -> windows::core::Result<Decoded> {
    unsafe {
        let decoder = wic.CreateDecoderFromFilename(
            &HSTRING::from(path),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        let frame = decoder.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        let orientation = wic_orientation(&frame);
        let (tw, th) = fit(w, h, max, swaps_axes(orientation));

        // A decoder with IWICBitmapSourceTransform (JPEG) can shrink while it
        // decodes, but only when the scaler sits directly on top of it. Other
        // formats are converted first, because palettes cannot be scaled.
        let source: IWICBitmapSource = if frame.cast::<IWICBitmapSourceTransform>().is_ok() {
            convert(wic, &scale(wic, &frame.cast()?, (w, h), (tw, th))?)?
        } else {
            scale(wic, &convert(wic, &frame.cast()?)?, (w, h), (tw, th))?
        };

        let mut rgba = vec![0u8; tw as usize * th as usize * 4];
        source.CopyPixels(std::ptr::null(), tw * 4, &mut rgba)?;
        // Asking WIC for RGBA directly gives swapped colours for palette images.
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        Ok(upright(rgba, tw, th, w, h, orientation))
    }
}

fn scale(
    wic: &IWICImagingFactory,
    source: &IWICBitmapSource,
    from: (u32, u32),
    to: (u32, u32),
) -> windows::core::Result<IWICBitmapSource> {
    if from == to {
        return Ok(source.clone());
    }
    unsafe {
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(source, to.0, to.1, WICBitmapInterpolationModeFant)?;
        scaler.cast()
    }
}

fn convert(
    wic: &IWICImagingFactory,
    source: &IWICBitmapSource,
) -> windows::core::Result<IWICBitmapSource> {
    unsafe {
        let converter = wic.CreateFormatConverter()?;
        converter.Initialize(
            source,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        converter.cast()
    }
}

/// EXIF orientation (1-8); 1 when the file does not say.
fn wic_orientation(frame: &IWICBitmapFrameDecode) -> u8 {
    unsafe {
        let Ok(reader) = frame.GetMetadataQueryReader() else {
            return 1;
        };
        let mut value = PROPVARIANT::default();
        if reader
            .GetMetadataByName(w!("System.Photo.Orientation"), &mut value)
            .is_err()
        {
            return 1;
        }
        let inner = &value.Anonymous.Anonymous;
        if inner.vt == VT_UI2 {
            inner.Anonymous.uiVal as u8
        } else {
            1
        }
    }
}

fn decode_fallback(path: &Path, max: [u32; 2]) -> image::ImageResult<Decoded> {
    let mut decoder = ImageReader::open(path)?
        .with_guessed_format()?
        .into_decoder()?;
    let orientation = decoder
        .orientation()
        .unwrap_or(Orientation::NoTransforms)
        .to_exif();
    let img = image::DynamicImage::from_decoder(decoder)?;
    let (w, h) = (img.width(), img.height());
    let (tw, th) = fit(w, h, max, swaps_axes(orientation));
    let mut rgba = if (tw, th) == (w, h) {
        img
    } else {
        img.thumbnail_exact(tw, th)
    }
    .into_rgba8();
    for p in rgba.pixels_mut() {
        let a = p[3] as u16;
        for c in &mut p.0[..3] {
            *c = (*c as u16 * a / 255) as u8;
        }
    }
    Ok(upright(rgba.into_raw(), tw, th, w, h, orientation))
}

fn swaps_axes(orientation: u8) -> bool {
    (5..=8).contains(&orientation)
}

/// Largest size with the proportions of `w` x `h` that fits `max` once rotated.
fn fit(w: u32, h: u32, max: [u32; 2], swapped: bool) -> (u32, u32) {
    let [mw, mh] = if swapped { [max[1], max[0]] } else { max };
    let k = (mw as f64 / w as f64).min(mh as f64 / h as f64).min(1.0);
    let side = |v: u32| ((v as f64 * k).round() as u32).max(1);
    (side(w), side(h))
}

/// Applies the EXIF orientation to decoded pixels.
fn upright(rgba: Vec<u8>, w: u32, h: u32, full_w: u32, full_h: u32, orientation: u8) -> Decoded {
    let (w, h) = (w as usize, h as usize);
    let (full_w, full_h) = (full_w as usize, full_h as usize);
    if !(2..=8).contains(&orientation) {
        return Decoded {
            size: [w, h],
            rgba,
            full_size: [full_w, full_h],
        };
    }
    let swapped = swaps_axes(orientation);
    let (out_w, out_h) = if swapped { (h, w) } else { (w, h) };
    let mut out = Vec::with_capacity(rgba.len());
    for y in 0..out_h {
        for x in 0..out_w {
            let (sx, sy) = match orientation {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (y, h - 1 - x),
                7 => (w - 1 - y, h - 1 - x),
                _ => (w - 1 - y, x),
            };
            let i = (sy * w + sx) * 4;
            out.extend_from_slice(&rgba[i..i + 4]);
        }
    }
    let full_size = if swapped {
        [full_h, full_w]
    } else {
        [full_w, full_h]
    };
    Decoded {
        size: [out_w, out_h],
        rgba: out,
        full_size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 3x2 image whose red channel numbers the pixels 0..6.
    fn numbered() -> Vec<u8> {
        (0..6).flat_map(|n| [n, 0, 0, 255]).collect()
    }

    fn reds(d: &Decoded) -> Vec<u8> {
        d.rgba.chunks(4).map(|p| p[0]).collect()
    }

    /// Our rotation must agree with the `image` crate for all orientations.
    #[test]
    fn orientation_matches_reference() {
        for o in 1..=8 {
            let ours = upright(numbered(), 3, 2, 3, 2, o);
            let mut reference = image::DynamicImage::ImageRgba8(
                image::RgbaImage::from_raw(3, 2, numbered()).unwrap(),
            );
            reference.apply_orientation(Orientation::from_exif(o).unwrap());
            assert_eq!(
                ours.size,
                [reference.width() as usize, reference.height() as usize]
            );
            let expected: Vec<u8> = reference.to_rgba8().pixels().map(|p| p[0]).collect();
            assert_eq!(reds(&ours), expected, "orientation {o}");
        }
    }

    #[test]
    fn fit_keeps_proportions_and_never_enlarges() {
        assert_eq!(fit(6000, 4000, [1920, 1080], false), (1620, 1080));
        assert_eq!(fit(6000, 4000, [1920, 1080], true), (1080, 720));
        assert_eq!(fit(100, 50, [1920, 1080], false), (100, 50));
        assert_eq!(fit(10000, 1, [100, 100], false), (100, 1));
    }

    /// 2x2 palette PNG, all pixels (200, 100, 50).
    const PALETTE_PNG: &[u8] = b"\
        \x89\x50\x4e\x47\x0d\x0a\x1a\x0a\x00\x00\x00\x0d\x49\x48\x44\x52\x00\x00\x00\x02\
        \x00\x00\x00\x02\x08\x03\x00\x00\x00\x45\x68\xfd\x16\x00\x00\x00\x03\x50\x4c\x54\
        \x45\xc8\x64\x32\xf1\x80\x05\x01\x00\x00\x00\x0b\x49\x44\x41\x54\x78\x9c\x63\x60\
        \x00\x01\x00\x00\x06\x00\x01\xfe\x8c\x67\xc8\x00\x00\x00\x00\x49\x45\x4e\x44\xae\
        \x42\x60\x82\
        ";

    /// Both decoders read every format we can write, at the right size and colour.
    #[test]
    fn decodes_common_formats() {
        let dir = std::env::temp_dir().join(format!("fotomarker-decode-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let img = image::RgbImage::from_pixel(400, 200, image::Rgb([200, 100, 50]));
        for ext in ["jpg", "png", "webp", "gif", "bmp", "tif"] {
            let path = dir.join(format!("zdjęcie.{ext}"));
            img.save(&path).unwrap();
            for d in [
                Decoder::new().decode(&path, [100, 100]).unwrap(),
                decode_fallback(&path, [100, 100]).unwrap(),
            ] {
                assert_eq!((d.size, d.full_size), ([100, 50], [400, 200]), "{ext}");
                let p = &d.rgba[..4];
                for (got, want) in p.iter().zip([200u8, 100, 50, 255]) {
                    assert!(got.abs_diff(want) < 12, "{ext}: {p:?}");
                }
            }
        }
        // Palette PNG, the other common indexed format.
        let path = dir.join("palette.png");
        std::fs::write(&path, PALETTE_PNG).unwrap();
        let d = Decoder::new().decode(&path, [100, 100]).unwrap();
        assert_eq!(d.rgba[..4], [200, 100, 50, 255]);

        std::fs::write(dir.join("broken.jpg"), b"not an image").unwrap();
        assert!(
            Decoder::new()
                .decode(&dir.join("broken.jpg"), [100, 100])
                .is_err()
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
