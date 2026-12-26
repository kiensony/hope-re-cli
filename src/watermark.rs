//! Signature Ink byte format and transform compatible with Hope RE v2.6.3.

use anyhow::{ensure, Result};
use bitvec::{order::Lsb0, view::BitView};
use blind_watermark::prelude::{BlockCutted, WatermarkConfig, WatermarkMode, YCrBrAMat};
use image::{DynamicImage, Rgba32FImage};

use crate::image_io::WATERMARK_PIXELS;

fn config(seed: Option<u64>) -> WatermarkConfig {
    match seed {
        Some(seed) => WatermarkConfig {
            mode: WatermarkMode::Strategy(seed),
            strength_2: Some(20),
            ..WatermarkConfig::default()
        },
        None => WatermarkConfig::default(),
    }
}

fn blocks(image: DynamicImage, length: usize) -> Result<BlockCutted> {
    ensure!(
        (1..=4096).contains(&length),
        "watermark must contain 1–4096 UTF-8 bytes"
    );
    let (w, h) = (image.width(), image.height());
    ensure!(
        u64::from(w) * u64::from(h) <= WATERMARK_PIXELS,
        "image exceeds watermark pixel limit"
    );
    let capacity = (w.div_ceil(2) / 4) * (h.div_ceil(2) / 4) / 8;
    ensure!(
        length <= capacity as usize,
        "watermark requires {length} bytes but image holds {capacity}"
    );
    Ok(YCrBrAMat::from(image.into_rgba32f())
        .add_padding()
        .dwt()
        .cut())
}

pub fn embed(image: DynamicImage, text: &str, seed: Option<u64>) -> Result<DynamicImage> {
    let processed = blocks(image, text.len())?
        .embed_watermark_bits(text.as_bytes().view_bits::<Lsb0>(), &config(seed))
        .assemble()
        .idwt()
        .remove_padding();
    let rgb = DynamicImage::ImageRgba32F(Rgba32FImage::from(processed)).into_rgb8();
    let signed = DynamicImage::ImageRgb8(rgb);
    // Clipping to 8-bit RGB can erase bits in very light or uniform artwork.
    // Check the exact pixels the lossless PNG will store before replacing any file.
    ensure!(
        extract(signed.clone(), text.len(), seed)? == text.as_bytes(),
        "cannot recover the embedded watermark from this image, try a shorter message or an image with more tonal variation"
    );
    Ok(signed)
}

pub fn extract(image: DynamicImage, length: usize, seed: Option<u64>) -> Result<Vec<u8>> {
    Ok(blocks(image, length)?
        .extract_watermark_bits(length * 8, &config(seed))
        .into_vec())
}
