//! Median and bilateral filters over interleaved 8-bit images with 1 or 3 channels.

use crate::pixels::Image;

/// Median filter with a (2r+1)^2 window, edges clamped.
pub fn median(img: &Image, radius: u32) -> Image {
    if radius == 0 {
        return img.clone();
    }
    let r = radius as i64;
    let (w, h, c) = (img.width as i64, img.height as i64, img.channels);
    let n = ((2 * r + 1) * (2 * r + 1)) as usize;
    let mut window = vec![0u8; n];
    let mut out = vec![0u8; img.data.len()];

    for y in 0..h {
        for x in 0..w {
            for ch in 0..c {
                let mut i = 0;
                for dy in -r..=r {
                    let sy = (y + dy).clamp(0, h - 1);
                    for dx in -r..=r {
                        let sx = (x + dx).clamp(0, w - 1);
                        window[i] = img.data[((sy * w + sx) as usize) * c + ch];
                        i += 1;
                    }
                }
                let (_, med, _) = window.select_nth_unstable(n / 2);
                out[((y * w + x) as usize) * c + ch] = *med;
            }
        }
    }
    Image::new(img.width, img.height, c, out)
}

/// Bilateral filter. `sigma_space` in pixels, `sigma_color` in 0..255 intensity
/// units. Colour distance is the sum of absolute channel differences.
/// Window radius is `ceil(2 * sigma_space)` unless `radius` is given.
pub fn bilateral(img: &Image, sigma_space: f32, sigma_color: f32, radius: Option<u32>) -> Image {
    if sigma_space <= 0.0 || sigma_color <= 0.0 {
        return img.clone();
    }
    let r = radius.unwrap_or((2.0 * sigma_space).ceil() as u32) as i64;
    if r == 0 {
        return img.clone();
    }
    let (w, h, c) = (img.width as i64, img.height as i64, img.channels);

    let side = (2 * r + 1) as usize;
    let spatial: Vec<f32> = (0..side * side)
        .map(|i| {
            let dy = (i / side) as f32 - r as f32;
            let dx = (i % side) as f32 - r as f32;
            (-(dx * dx + dy * dy) / (2.0 * sigma_space * sigma_space)).exp()
        })
        .collect();
    let range: Vec<f32> = (0..=255 * c)
        .map(|d| {
            let d = d as f32;
            (-(d * d) / (2.0 * sigma_color * sigma_color)).exp()
        })
        .collect();

    let mut out = vec![0u8; img.data.len()];

    for y in 0..h {
        for x in 0..w {
            let ci = ((y * w + x) as usize) * c;
            let center = &img.data[ci..ci + c];
            let mut acc = [0f32; 3];
            let mut wsum = 0f32;
            for dy in -r..=r {
                let sy = (y + dy).clamp(0, h - 1);
                for dx in -r..=r {
                    let sx = (x + dx).clamp(0, w - 1);
                    let pi = ((sy * w + sx) as usize) * c;
                    let p = &img.data[pi..pi + c];
                    let dist: usize = p.iter().zip(center).map(|(a, b)| a.abs_diff(*b) as usize).sum();
                    let wgt = spatial[((dy + r) as usize) * side + (dx + r) as usize] * range[dist];
                    wsum += wgt;
                    for k in 0..c {
                        acc[k] += wgt * p[k] as f32;
                    }
                }
            }
            for k in 0..c {
                out[ci + k] = (acc[k] / wsum + 0.5) as u8;
            }
        }
    }
    Image::new(img.width, img.height, c, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gray(w: u32, h: u32, data: Vec<u8>) -> Image {
        Image::new(w, h, 1, data)
    }

    #[test]
    fn median_removes_salt_and_pepper() {
        let img = gray(3, 3, vec![10, 10, 10, 10, 255, 10, 10, 10, 10]);
        let out = median(&img, 1);
        assert_eq!(out.data[4], 10);
        assert!(out.data.iter().all(|&v| v == 10));
    }

    #[test]
    fn median_radius_zero_is_identity() {
        let img = gray(2, 2, vec![1, 2, 3, 4]);
        assert_eq!(median(&img, 0), img);
    }

    #[test]
    fn median_works_per_channel_rgb() {
        let mut data = vec![0u8; 9 * 3];
        data[4 * 3 + 1] = 200; // green spike in center
        let img = Image::new(3, 3, 3, data);
        assert_eq!(median(&img, 1).data[4 * 3 + 1], 0);
    }

    #[test]
    fn bilateral_flat_region_stays_flat() {
        let img = gray(5, 5, vec![100; 25]);
        assert_eq!(bilateral(&img, 1.5, 20.0, None).data, vec![100; 25]);
    }

    #[test]
    fn bilateral_preserves_strong_edge_and_smooths_noise() {
        // left half 0, right half 200, with one noisy pixel of 10 in the left half
        let mut data = vec![0u8; 6 * 6];
        for y in 0..6 {
            for x in 3..6 {
                data[y * 6 + x] = 200;
            }
        }
        data[2 * 6 + 1] = 10;
        let img = gray(6, 6, data);
        let out = bilateral(&img, 1.0, 15.0, None);
        assert!(out.data[2 * 6 + 1] < 10, "noise should be reduced");
        assert_eq!(out.data[4 * 6 + 2], 0, "edge pixel must not bleed from 200 side");
        assert_eq!(out.data[4 * 6 + 3], 200);
    }

    #[test]
    fn bilateral_zero_sigma_is_identity() {
        let img = gray(2, 2, vec![1, 2, 3, 4]);
        assert_eq!(bilateral(&img, 0.0, 10.0, None), img);
    }
}
