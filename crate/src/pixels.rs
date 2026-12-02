//! Normalises raw decoded pixel data (as found in PDF image XObjects) into an
//! 8-bit, 1- or 3-channel interleaved buffer.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputFormat {
    /// 1 component, `bits` per sample (1/2/4/8). Rows padded to byte boundary.
    Gray,
    /// 3 components, 8 bits per sample.
    Rgb,
    /// 4 components, 8 bits per sample. Alpha is composited onto white.
    Rgba,
    /// 1 index per pixel, `bits` per index (1/2/4/8), looked up in an RGB palette.
    Indexed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// 1 (gray) or 3 (rgb)
    pub channels: usize,
    pub data: Vec<u8>,
}

impl Image {
    pub fn new(width: u32, height: u32, channels: usize, data: Vec<u8>) -> Self {
        debug_assert_eq!(data.len(), width as usize * height as usize * channels);
        Self { width, height, channels, data }
    }
}

/// Bytes per row for packed samples (PDF convention: rows padded to a byte).
fn row_bytes(width: u32, samples_per_pixel: usize, bits: u8) -> usize {
    (width as usize * samples_per_pixel * bits as usize).div_ceil(8)
}

/// Iterate `width` packed samples of `bits` bits from one row, MSB first.
fn unpack_row<'a>(row: &'a [u8], width: u32, bits: u8) -> impl Iterator<Item = u8> + 'a {
    let per_byte = 8 / bits as usize;
    let mask = ((1u16 << bits) - 1) as u8;
    (0..width as usize).map(move |x| {
        let byte = row[x / per_byte];
        let shift = 8 - bits as usize * (x % per_byte + 1);
        (byte >> shift) & mask
    })
}

pub fn normalize(
    data: &[u8],
    width: u32,
    height: u32,
    format: InputFormat,
    bits: u8,
    palette: Option<&[u8]>,
) -> Result<Image, String> {
    if width == 0 || height == 0 {
        return Err("width and height must be > 0".into());
    }
    let spp = match format {
        InputFormat::Gray | InputFormat::Indexed => 1,
        InputFormat::Rgb => 3,
        InputFormat::Rgba => 4,
    };
    let bits = match format {
        InputFormat::Gray | InputFormat::Indexed if matches!(bits, 1 | 2 | 4 | 8) => bits,
        InputFormat::Rgb | InputFormat::Rgba if bits == 8 => 8,
        _ => return Err(format!("unsupported bits per component {bits} for {format:?}")),
    };
    let stride = row_bytes(width, spp, bits);
    let needed = stride * height as usize;
    if data.len() < needed {
        return Err(format!("pixel buffer too small: got {} bytes, need {needed}", data.len()));
    }
    let data = &data[..needed];
    let w = width as usize;
    let h = height as usize;

    match format {
        InputFormat::Gray => {
            let max = ((1u16 << bits) - 1) as u16;
            let mut out = Vec::with_capacity(w * h);
            for row in data.chunks_exact(stride) {
                out.extend(unpack_row(row, width, bits).map(|v| (v as u16 * 255 / max) as u8));
            }
            Ok(Image::new(width, height, 1, out))
        }
        InputFormat::Indexed => {
            let palette = palette.ok_or("indexed input requires a palette")?;
            if palette.len() < 3 || palette.len() % 3 != 0 {
                return Err("palette must be RGB triplets".into());
            }
            let last = palette.len() / 3 - 1;
            let mut out = Vec::with_capacity(w * h * 3);
            for row in data.chunks_exact(stride) {
                for idx in unpack_row(row, width, bits) {
                    let i = (idx as usize).min(last) * 3; // PDF: out-of-range indices clamp
                    out.extend_from_slice(&palette[i..i + 3]);
                }
            }
            Ok(Image::new(width, height, 3, out))
        }
        InputFormat::Rgb => Ok(Image::new(width, height, 3, data.to_vec())),
        InputFormat::Rgba => {
            let out = data
                .as_chunks::<4>().0.iter()
                .flat_map(|p| {
                    let a = p[3] as u32;
                    [p[0], p[1], p[2]].map(|c| ((c as u32 * a + 255 * (255 - a)) / 255) as u8)
                })
                .collect();
            Ok(Image::new(width, height, 3, out))
        }
    }
}

/// Rec. 601 luma.
pub fn to_gray(img: &Image) -> Image {
    if img.channels == 1 {
        return img.clone();
    }
    let data = img
        .data
        .as_chunks::<3>().0.iter()
        .map(|p| ((p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114 + 500) / 1000) as u8)
        .collect();
    Image::new(img.width, img.height, 1, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gray_1bit_rows_are_byte_padded() {
        // 3 px wide, 2 rows: row0 = 1,0,1 ; row1 = 0,1,1
        let data = [0b1010_0000, 0b0110_0000];
        let img = normalize(&data, 3, 2, InputFormat::Gray, 1, None).unwrap();
        assert_eq!(img.channels, 1);
        assert_eq!(img.data, vec![255, 0, 255, 0, 255, 255]);
    }

    #[test]
    fn gray_4bit_scales_to_255() {
        let data = [0x0F, 0x80];
        let img = normalize(&data, 3, 1, InputFormat::Gray, 4, None).unwrap();
        assert_eq!(img.data, vec![0, 255, 136]);
    }

    #[test]
    fn indexed_2bit_uses_palette_and_clamps() {
        let palette = [10, 20, 30, 40, 50, 60]; // 2 entries
        // indices 0,1,3,2 -> 3 and 2 clamp to entry 1
        let data = [0b00_01_11_10];
        let img = normalize(&data, 4, 1, InputFormat::Indexed, 2, Some(&palette)).unwrap();
        assert_eq!(img.channels, 3);
        assert_eq!(img.data, vec![10, 20, 30, 40, 50, 60, 40, 50, 60, 40, 50, 60]);
    }

    #[test]
    fn indexed_without_palette_is_error() {
        assert!(normalize(&[0], 1, 1, InputFormat::Indexed, 8, None).is_err());
    }

    #[test]
    fn rgba_composites_onto_white() {
        let data = [0, 0, 0, 0, 0, 0, 0, 255, 0, 0, 0, 128];
        let img = normalize(&data, 3, 1, InputFormat::Rgba, 8, None).unwrap();
        assert_eq!(img.data, vec![255, 255, 255, 0, 0, 0, 127, 127, 127]);
    }

    #[test]
    fn short_buffer_is_error() {
        assert!(normalize(&[0; 5], 2, 1, InputFormat::Rgb, 8, None).is_err());
    }

    #[test]
    fn to_gray_uses_luma() {
        let img = Image::new(1, 1, 3, vec![255, 0, 0]);
        assert_eq!(to_gray(&img).data, vec![76]);
    }
}
