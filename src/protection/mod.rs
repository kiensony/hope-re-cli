//! Hope RE v2.6.3 tiled SPSA-PGD with a local ONNX session.

mod preprocessing;
mod spsa;
#[cfg(test)]
mod tests;
mod tiling;

use image::DynamicImage;
use ort::value::{Tensor, TensorRef};

use crate::{models::LoadedModel, Algorithm, Cancellation, Error, Result, Style, Target};

const TILE_SIZE: u32 = 224;
const TILE_OVERLAP: u32 = 32;

#[derive(Debug)]
pub struct Settings {
    algorithm: Algorithm,
    index: Option<i32>,
    epsilon: f32,
    iterations: u32,
    alpha_multiplier: f32,
    perceptual_weight: f32,
}

impl Settings {
    pub fn new(
        algorithm: Algorithm,
        intensity: u8,
        quality: u8,
        style: Option<Style>,
        target: Option<Target>,
    ) -> Result<Self> {
        if style.is_some() && algorithm != Algorithm::Glaze {
            return Err(Error::Usage("--style requires --algorithm glaze".into()));
        }
        if target.is_some() && algorithm != Algorithm::Nightshade {
            return Err(Error::Usage(
                "--target requires --algorithm nightshade".into(),
            ));
        }
        if !(1..=50).contains(&intensity) || !matches!(quality, 0 | 25 | 50 | 75 | 100) {
            return Err(Error::Usage("invalid intensity or render quality".into()));
        }
        let (index, scale, max_iterations, alpha_multiplier, perceptual_weight) = match algorithm {
            Algorithm::Noise => (None, 0.24, 500, 5.0, 0.15),
            Algorithm::Glaze => (
                Some(style.unwrap_or(Style::Abstract) as i32),
                0.18,
                600,
                4.5,
                0.30,
            ),
            Algorithm::Nightshade => (
                Some(target.unwrap_or(Target::Dog) as i32),
                0.16,
                750,
                5.0,
                0.40,
            ),
        };
        Ok(Self {
            algorithm,
            index,
            epsilon: (f32::from(intensity) / 100.0) * scale / 0.5,
            iterations: (max_iterations * u32::from(quality) / 100).max(1),
            alpha_multiplier,
            perceptual_weight,
        })
    }
}

impl LoadedModel {
    pub fn protect(
        &mut self,
        image: &DynamicImage,
        settings: &Settings,
        cancel: &Cancellation,
        progress: impl FnMut(u64, u64),
    ) -> Result<DynamicImage> {
        if settings.algorithm != self.algorithm {
            return Err(Error::Usage(
                "algorithm does not match the loaded model".into(),
            ));
        }
        let index = settings
            .index
            .map(|i| Tensor::from_array(([1usize], vec![i])))
            .transpose()
            .map_err(anyhow::Error::from)?;
        tiling::render(
            image,
            settings,
            cancel,
            |tile| {
                let tensor = TensorRef::from_array_view(tile.view())?;
                let outputs = if let Some(index) = &index {
                    self.session.run(ort::inputs![tensor, index])?
                } else {
                    self.session.run(ort::inputs![tensor])?
                };
                Ok(outputs[0].try_extract_scalar::<f32>()?)
            },
            progress,
        )
    }
}
