use image::DynamicImage;
use ndarray::Array4;
use rayon::prelude::*;

use super::preprocessing::{compute_edge_weight_map, preprocess_tile};
use super::{spsa, Settings, TILE_OVERLAP, TILE_SIZE};
use crate::{Cancellation, Result};

#[derive(Debug, Clone, Copy)]
struct TileRegion {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

pub(super) fn render(
    img: &DynamicImage,
    params: &Settings,
    cancel: &Cancellation,
    mut loss: impl FnMut(&Array4<f32>) -> anyhow::Result<f32>,
    mut progress: impl FnMut(u64, u64),
) -> Result<DynamicImage> {
    cancel.check()?;
    let (width, height) = (img.width(), img.height());
    if width == 0
        || height == 0
        || u64::from(width) * u64::from(height) > crate::image_io::MAX_PIXELS
    {
        return Err(anyhow::anyhow!("invalid image dimensions").into());
    }
    let mut result_accum = vec![0f32; (width * height * 3) as usize];
    let mut weight_accum = vec![0f32; (width * height) as usize];
    let regions = calculate_tile_regions(width, height, TILE_SIZE - TILE_OVERLAP);
    let iterations = u64::from(params.iterations);
    let total = regions.len() as u64 * iterations;
    for (i, region) in regions.into_iter().enumerate() {
        cancel.check()?;
        let tile = preprocess_tile(img, region.x, region.y, region.w, region.h);
        let edges = compute_edge_weight_map(&tile);
        let protected_tile = spsa::optimize(
            &tile,
            params,
            &edges,
            cancel,
            &mut loss,
            i as u64 + 1,
            |iteration| {
                progress(i as u64 * iterations + u64::from(iteration), total);
            },
        )?;
        blend_tile_direct(
            &protected_tile,
            &region,
            width,
            &mut result_accum,
            &mut weight_accum,
        );
    }
    cancel.check()?;
    let mut result = img.to_rgba8();
    result
        .par_chunks_mut(4)
        .zip(result_accum.par_chunks(3))
        .zip(weight_accum.par_iter())
        .for_each(|((pixel, sum), weight)| {
            if *weight > 0.0 {
                for c in 0..3 {
                    pixel[c] = (sum[c] / weight).clamp(0.0, 255.0) as u8;
                }
            }
        });
    Ok(DynamicImage::ImageRgba8(result))
}

fn calculate_tile_regions(width: u32, height: u32, stride: u32) -> Vec<TileRegion> {
    let tiles_x = if width <= TILE_SIZE {
        1
    } else {
        ((width - TILE_OVERLAP) as f32 / stride as f32).ceil() as u32
    };
    let tiles_y = if height <= TILE_SIZE {
        1
    } else {
        ((height - TILE_OVERLAP) as f32 / stride as f32).ceil() as u32
    };

    (0..tiles_y)
        .flat_map(|ty| {
            (0..tiles_x).map(move |tx| {
                let x = (tx * stride).min(width.saturating_sub(TILE_SIZE));
                let y = (ty * stride).min(height.saturating_sub(TILE_SIZE));
                TileRegion {
                    x,
                    y,
                    w: TILE_SIZE.min(width - x),
                    h: TILE_SIZE.min(height - y),
                }
            })
        })
        .collect()
}

fn blend_tile_direct(
    protected_tile: &ndarray::Array4<f32>,
    region: &TileRegion,
    width: u32,
    result_accum: &mut [f32],
    weight_accum: &mut [f32],
) {
    let ts = TILE_SIZE as usize;
    let no_scale = region.w == TILE_SIZE && region.h == TILE_SIZE;

    for py in 0..region.h {
        for px in 0..region.w {
            let (dst_x, dst_y) = (region.x + px, region.y + py);
            let pixel_idx = (dst_y as usize * width as usize) + dst_x as usize;
            let dst_idx = pixel_idx * 3;

            let edge_x = px.min(region.w - 1 - px).min(TILE_OVERLAP) as f32 / TILE_OVERLAP as f32;
            let edge_y = py.min(region.h - 1 - py).min(TILE_OVERLAP) as f32 / TILE_OVERLAP as f32;
            let weight = edge_x.min(edge_y).max(0.01);

            if dst_idx + 2 >= result_accum.len() {
                continue;
            }

            let color = if no_scale {
                let (sx, sy) = (px as usize, py as usize);
                [
                    protected_tile[[0, sy, sx, 0]],
                    protected_tile[[0, sy, sx, 1]],
                    protected_tile[[0, sy, sx, 2]],
                ]
            } else {
                sample_bilinear(protected_tile, px, py, region.w, region.h, ts)
            };

            for c in 0..3 {
                result_accum[dst_idx + c] += color[c] * 255.0 * weight;
            }

            if pixel_idx < weight_accum.len() {
                weight_accum[pixel_idx] += weight;
            }
        }
    }
}

fn sample_bilinear(
    tile: &ndarray::Array4<f32>,
    px: u32,
    py: u32,
    rw: u32,
    rh: u32,
    ts: usize,
) -> [f32; 3] {
    let scale_x = TILE_SIZE as f32 / rw as f32;
    let scale_y = TILE_SIZE as f32 / rh as f32;
    let (src_fx, src_fy) = (px as f32 * scale_x, py as f32 * scale_y);

    let x0 = (src_fx as usize).min(ts - 1);
    let y0 = (src_fy as usize).min(ts - 1);
    let x1 = (x0 + 1).min(ts - 1);
    let y1 = (y0 + 1).min(ts - 1);
    let (fx, fy) = (src_fx - x0 as f32, src_fy - y0 as f32);

    let mut res = [0.0f32; 3];
    for c in 0..3 {
        let v00 = tile[[0, y0, x0, c]];
        let v10 = tile[[0, y0, x1, c]];
        let v01 = tile[[0, y1, x0, c]];
        let v11 = tile[[0, y1, x1, c]];
        res[c] = v00 * (1.0 - fx) * (1.0 - fy)
            + v10 * fx * (1.0 - fy)
            + v01 * (1.0 - fx) * fy
            + v11 * fx * fy;
    }
    res
}
