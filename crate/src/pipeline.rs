//! Pure-Rust processing pipeline: normalise -> [filter] -> resize -> [filter] -> JPEG.

use crate::filters;
use crate::pixels::{self, Image, InputFormat};
use fast_image_resize::{images::Image as FirImage, FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResizeFilter {
    Nearest,
    Box,
    Bilinear,
    CatmullRom,
    Lanczos3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    None,
    Median,
    Bilateral,
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Fit within this box, keeping aspect ratio. 0 = unconstrained. Never upscales.
    pub max_width: u32,
    pub max_height: u32,
    pub resize_filter: ResizeFilter,
    pub filter: Filter,
    /// Median window radius, or bilateral window radius (0 = derive from sigma_space).
    pub filter_radius: u32,
    pub sigma_space: f32,
    pub sigma_color: f32,
    /// Apply the filter at source resolution instead of after resizing.
    pub filter_before_resize: bool,
    /// JPEG quality 1..=100
    pub quality: u8,
    pub grayscale: bool,
    pub progressive: bool,
    /// 4:2:0 chroma subsampling (ignored for grayscale output)
    pub chroma_subsampling: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            max_width: 0,
            max_height: 0,
            resize_filter: ResizeFilter::Lanczos3,
            filter: Filter::None,
            filter_radius: 0,
            sigma_space: 2.0,
            sigma_color: 25.0,
            filter_before_resize: false,
            quality: 80,
            grayscale: false,
            progressive: false,
            chroma_subsampling: true,
        }
    }
}

pub fn fit_size(width: u32, height: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let mut scale = 1.0f64;
    if max_w > 0 && width > max_w {
        scale = scale.min(max_w as f64 / width as f64);
    }
    if max_h > 0 && height > max_h {
        scale = scale.min(max_h as f64 / height as f64);
    }
    if scale >= 1.0 {
        return (width, height);
    }
    (
        ((width as f64 * scale).round() as u32).max(1),
        ((height as f64 * scale).round() as u32).max(1),
    )
}

pub fn resize(img: &Image, width: u32, height: u32, filter: ResizeFilter) -> Result<Image, String> {
    if (width, height) == (img.width, img.height) {
        return Ok(img.clone());
    }
    let pt = if img.channels == 1 { PixelType::U8 } else { PixelType::U8x3 };
    let src = FirImage::from_vec_u8(img.width, img.height, img.data.clone(), pt).map_err(|e| e.to_string())?;
    let mut dst = FirImage::new(width, height, pt);
    let alg = match filter {
        ResizeFilter::Nearest => ResizeAlg::Nearest,
        ResizeFilter::Box => ResizeAlg::Convolution(FilterType::Box),
        ResizeFilter::Bilinear => ResizeAlg::Convolution(FilterType::Bilinear),
        ResizeFilter::CatmullRom => ResizeAlg::Convolution(FilterType::CatmullRom),
        ResizeFilter::Lanczos3 => ResizeAlg::Convolution(FilterType::Lanczos3),
    };
    Resizer::new()
        .resize(&src, &mut dst, &ResizeOptions::new().resize_alg(alg))
        .map_err(|e| e.to_string())?;
    Ok(Image::new(width, height, img.channels, dst.into_vec()))
}

fn apply_filter(img: &Image, o: &Options) -> Image {
    match o.filter {
        Filter::None => img.clone(),
        Filter::Median => filters::median(img, o.filter_radius.max(1)),
        Filter::Bilateral => filters::bilateral(
            img,
            o.sigma_space,
            o.sigma_color,
            (o.filter_radius > 0).then_some(o.filter_radius),
        ),
    }
}

unsafe extern "C" {
    fn jpegli_shim_encode(
        pixels: *const u8,
        width: u32,
        height: u32,
        channels: i32,
        quality: i32,
        progressive: i32,
        subsample_420: i32,
        out: *mut *mut u8,
        out_len: *mut std::ffi::c_ulong,
        err: *mut std::ffi::c_char,
        err_len: usize,
    ) -> i32;
    fn jpegli_shim_free(p: *mut u8);
}

pub fn encode_jpeg(img: &Image, o: &Options) -> Result<Vec<u8>, String> {
    if img.width > u16::MAX as u32 || img.height > u16::MAX as u32 {
        return Err("input: JPEG dimensions must be <= 65535".into());
    }
    assert_eq!(img.data.len(), img.width as usize * img.height as usize * img.channels);
    let mut out = std::ptr::null_mut();
    let mut out_len: std::ffi::c_ulong = 0;
    let mut err = [0 as std::ffi::c_char; 256];
    // SAFETY: data holds width*height*channels bytes (asserted); the shim catches all C++
    // exceptions and returns a malloc'd buffer that is copied and freed here.
    unsafe {
        let rc = jpegli_shim_encode(
            img.data.as_ptr(),
            img.width,
            img.height,
            img.channels as i32,
            o.quality.clamp(1, 100) as i32,
            o.progressive as i32,
            o.chroma_subsampling as i32,
            &mut out,
            &mut out_len,
            err.as_mut_ptr(),
            err.len(),
        );
        if rc != 0 {
            return Err(std::ffi::CStr::from_ptr(err.as_ptr()).to_string_lossy().into_owned());
        }
        let bytes = std::slice::from_raw_parts(out, out_len as usize).to_vec();
        jpegli_shim_free(out);
        Ok(bytes)
    }
}

/// Encoded JPEG plus the output image's size and channel count (1 gray, 3 colour).
#[derive(Debug)]
pub struct Encoded {
    pub width: u32,
    pub height: u32,
    pub channels: usize,
    pub bytes: Vec<u8>,
}

/// Full pipeline on an already-normalised image.
pub fn process_image(img: Image, o: &Options) -> Result<Encoded, String> {
    let img = if o.grayscale { pixels::to_gray(&img) } else { img };
    let img = if o.filter_before_resize { apply_filter(&img, o) } else { img };
    let (w, h) = fit_size(img.width, img.height, o.max_width, o.max_height);
    let img = resize(&img, w, h, o.resize_filter)?;
    let img = if o.filter_before_resize { img } else { apply_filter(&img, o) };
    let bytes = encode_jpeg(&img, o)?;
    Ok(Encoded { width: img.width, height: img.height, channels: img.channels, bytes })
}

/// Full pipeline on raw decoded samples.
pub fn process_raw(
    data: &[u8],
    width: u32,
    height: u32,
    format: InputFormat,
    bits: u8,
    palette: Option<&[u8]>,
    o: &Options,
) -> Result<Encoded, String> {
    let img = pixels::normalize(data, width, height, format, bits, palette).map_err(|e| format!("input: {e}"))?;
    process_image(img, o)
}

/// Decode a JPEG or PNG and return an 8-bit gray or rgb image.
pub fn decode(bytes: &[u8]) -> Result<Image, String> {
    use image::DynamicImage as D;
    let dyn_img = image::load_from_memory(bytes).map_err(|e| format!("decode: {e}"))?;
    let (w, h) = (dyn_img.width(), dyn_img.height());
    Ok(match dyn_img {
        D::ImageLuma8(b) => Image::new(w, h, 1, b.into_raw()),
        D::ImageLuma16(_) | D::ImageLumaA8(_) | D::ImageLumaA16(_) => {
            Image::new(w, h, 1, dyn_img.to_luma8().into_raw())
        }
        other => Image::new(w, h, 3, other.to_rgb8().into_raw()),
    })
}

/// Full pipeline on an encoded (JPEG/PNG) image.
pub fn process_encoded(bytes: &[u8], o: &Options) -> Result<Encoded, String> {
    process_image(decode(bytes)?, o)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(w: u32, h: u32, channels: usize) -> Image {
        let data = (0..w * h * channels as u32).map(|i| (i % 251) as u8).collect();
        Image::new(w, h, channels, data)
    }

    #[test]
    fn fit_size_keeps_aspect_and_never_upscales() {
        assert_eq!(fit_size(2000, 1000, 500, 0), (500, 250));
        assert_eq!(fit_size(2000, 1000, 0, 100), (200, 100));
        assert_eq!(fit_size(2000, 1000, 1000, 100), (200, 100));
        assert_eq!(fit_size(100, 50, 500, 500), (100, 50));
        assert_eq!(fit_size(100, 50, 0, 0), (100, 50));
    }

    #[test]
    fn resize_produces_requested_dimensions() {
        let out = resize(&gradient(64, 32, 3), 16, 8, ResizeFilter::Lanczos3).unwrap();
        assert_eq!((out.width, out.height, out.data.len()), (16, 8, 16 * 8 * 3));
        let out = resize(&gradient(64, 32, 1), 16, 8, ResizeFilter::Box).unwrap();
        assert_eq!(out.data.len(), 16 * 8);
    }

    #[test]
    fn encode_produces_jpeg_magic() {
        let jpeg = encode_jpeg(&gradient(16, 16, 3), &Options::default()).unwrap();
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8]);
        let jpeg = encode_jpeg(&gradient(16, 16, 1), &Options { grayscale: true, ..Default::default() }).unwrap();
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8]);
    }

    #[test]
    fn encoder_errors_are_returned() {
        let err = encode_jpeg(&Image::new(0, 0, 3, vec![]), &Options::default()).unwrap_err();
        assert!(!err.is_empty());
    }

    #[test]
    fn roundtrip_through_decode_resizes_and_filters() {
        let opts = Options { max_width: 20, filter: Filter::Bilateral, grayscale: true, ..Default::default() };
        let out = process_image(gradient(40, 30, 3), &opts).unwrap();
        assert_eq!((out.width, out.height, out.channels), (20, 15, 1));
        let back = decode(&out.bytes).unwrap();
        assert_eq!((back.width, back.height, back.channels), (20, 15, 1));
        let out2 = process_encoded(&out.bytes, &Options { max_width: 10, filter: Filter::Median, filter_radius: 1, ..Default::default() }).unwrap();
        assert_eq!((out2.width, out2.height, out2.channels), (10, 8, 1));
        let back2 = decode(&out2.bytes).unwrap();
        assert_eq!((back2.width, back2.height), (10, 8));
    }

    #[test]
    fn process_raw_indexed_1bit() {
        let palette = [255, 255, 255, 0, 0, 0];
        let data = vec![0b1010_1010; 8]; // 8 px wide, 8 rows
        let out = process_raw(&data, 8, 8, InputFormat::Indexed, 1, Some(&palette), &Options::default()).unwrap();
        assert_eq!(&out.bytes[..2], &[0xFF, 0xD8]);
        assert_eq!(out.channels, 3);
    }

    #[test]
    fn errors_are_prefixed_by_stage() {
        let o = Options::default();
        assert!(process_raw(&[0; 3], 2, 2, InputFormat::Rgb, 8, None, &o).unwrap_err().starts_with("input: "));
        assert!(process_encoded(b"not an image", &o).unwrap_err().starts_with("decode: "));
    }
}
