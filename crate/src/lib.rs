pub mod filters;
pub mod pipeline;
pub mod pixels;

use wasm_bindgen::prelude::*;

/// Number of entries in the packed options slice; see `unpack_options`.
const OPTION_COUNT: usize = 12;

/// Private ABI between `src/backend.ts` and Rust. Order must match `packOptions` in `src/core.ts`:
/// max_width, max_height, resize_filter, filter, filter_radius, sigma_space, sigma_color,
/// filter_before_resize, quality, grayscale, progressive, chroma_subsampling.
fn unpack_options(o: &[f64]) -> Result<pipeline::Options, String> {
    use pipeline::{Filter, ResizeFilter};
    if o.len() != OPTION_COUNT {
        return Err(format!("input: expected {OPTION_COUNT} options, got {}", o.len()));
    }
    Ok(pipeline::Options {
        max_width: o[0] as u32,
        max_height: o[1] as u32,
        resize_filter: match o[2] as u8 {
            0 => ResizeFilter::Nearest,
            1 => ResizeFilter::Box,
            2 => ResizeFilter::Bilinear,
            3 => ResizeFilter::CatmullRom,
            4 => ResizeFilter::Lanczos3,
            n => return Err(format!("input: unknown resize filter {n}")),
        },
        filter: match o[3] as u8 {
            0 => Filter::None,
            1 => Filter::Median,
            2 => Filter::Bilateral,
            n => return Err(format!("input: unknown filter {n}")),
        },
        filter_radius: o[4] as u32,
        sigma_space: o[5] as f32,
        sigma_color: o[6] as f32,
        filter_before_resize: o[7] != 0.0,
        quality: o[8] as u8,
        grayscale: o[9] != 0.0,
        progressive: o[10] != 0.0,
        chroma_subsampling: o[11] != 0.0,
    })
}

fn input_format(code: u8) -> Result<pixels::InputFormat, String> {
    use pixels::InputFormat as F;
    Ok(match code {
        0 => F::Gray,
        1 => F::Rgb,
        2 => F::Rgba,
        3 => F::Indexed,
        n => return Err(format!("input: unknown input format {n}")),
    })
}

/// Result header: width u32 LE, height u32 LE, channels u8, then the JPEG bytes.
fn with_header(e: pipeline::Encoded) -> Vec<u8> {
    let mut out = Vec::with_capacity(9 + e.bytes.len());
    out.extend_from_slice(&e.width.to_le_bytes());
    out.extend_from_slice(&e.height.to_le_bytes());
    out.push(e.channels as u8);
    out.extend_from_slice(&e.bytes);
    out
}

/// Raw decoded samples -> header + JPEG. Errors are prefixed `input:`, `decode:` or unprefixed (internal).
/// Not named `process`: on Emscripten a top-level JS `process` would shadow Node's global.
#[wasm_bindgen]
pub fn process_raw(
    pixels: &[u8],
    width: u32,
    height: u32,
    format: u8,
    bits: u8,
    palette: Option<Box<[u8]>>,
    options: &[f64],
) -> Result<Vec<u8>, JsError> {
    input_format(format)
        .and_then(|f| {
            pipeline::process_raw(pixels, width, height, f, bits, palette.as_deref(), &unpack_options(options)?)
        })
        .map(with_header)
        .map_err(|e| JsError::new(&e))
}

/// Encoded JPEG/PNG -> header + JPEG.
#[wasm_bindgen]
pub fn process_encoded(bytes: &[u8], options: &[f64]) -> Result<Vec<u8>, JsError> {
    unpack_options(options)
        .and_then(|o| pipeline::process_encoded(bytes, &o))
        .map(with_header)
        .map_err(|e| JsError::new(&e))
}
