use anyhow::Context;
use ndarray::{Array, Array4};

use super::Settings;
use crate::{Cancellation, Result};

const SPSA_DIRECTIONS_PER_ITER: u32 = 4;

struct Xoshiro128 {
    s: [u32; 4],
}

impl Xoshiro128 {
    fn new(seed: u64) -> Self {
        let mut s = [0u32; 4];
        let mut z = seed;
        for slot in &mut s {
            z = z.wrapping_mul(0x9E3779B97F4A7C15).wrapping_add(1);
            *slot = (z >> 32) as u32 ^ z as u32;
            if *slot == 0 {
                *slot = 1;
            }
        }
        Self { s }
    }

    fn next_u32(&mut self) -> u32 {
        let result = self.s[0]
            .wrapping_add(self.s[3])
            .rotate_left(7)
            .wrapping_add(self.s[0]);
        let t = self.s[1] << 9;
        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];
        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(11);
        result
    }

    fn next_bool(&mut self) -> bool {
        self.next_u32() & 1 == 0
    }
}

fn fill_spsa_direction(direction: &mut [f32], rng: &mut Xoshiro128) {
    for value in direction {
        *value = if rng.next_bool() { 1.0 } else { -1.0 };
    }
}

fn expand_edge_weights(edge_weights: &[f32], num_elements: usize) -> Vec<f32> {
    let mut edge_flat = vec![1.0f32; num_elements];
    edge_weights.iter().enumerate().for_each(|(i, &ew)| {
        let base = i * 3;
        if base + 2 < num_elements {
            edge_flat[base] = ew;
            edge_flat[base + 1] = ew;
            edge_flat[base + 2] = ew;
        }
    });
    edge_flat
}

const MOMENTUM_BETA: f32 = 0.85;

pub(super) fn optimize(
    base_tile: &Array4<f32>,
    params: &Settings,
    edge_weights: &[f32],
    cancel: &Cancellation,
    run_model: &mut impl FnMut(&Array4<f32>) -> anyhow::Result<f32>,
    tile_number: u64,
    mut progress: impl FnMut(u32),
) -> Result<Array4<f32>> {
    let iterations = params.iterations;
    let shape = base_tile.shape();
    let num_elements = shape.iter().product::<usize>();
    let mut perturbation = vec![0.0f32; num_elements];
    let mut momentum = vec![0.0f32; num_elements];

    let epsilon = params.epsilon;
    let alpha = epsilon * params.alpha_multiplier / iterations.max(1) as f32;
    let ck_initial = epsilon * 0.1;
    let perceptual_weight = params.perceptual_weight;

    let edge_flat = expand_edge_weights(edge_weights, num_elements);
    let base_flat: Vec<f32> = base_tile.iter().copied().collect();
    let tile_shape = (shape[0], shape[1], shape[2], shape[3]);
    let mut direction = vec![0.0f32; num_elements];
    let mut plus_array = Array4::zeros(tile_shape);
    let mut minus_array = Array4::zeros(tile_shape);

    let seed = if cfg!(test) {
        tile_number
    } else {
        get_nanos_seed()
    };
    let mut rng = Xoshiro128::new(seed);
    let mut grad = vec![0.0; num_elements];
    for k in 0..iterations {
        let ck = ck_initial / ((k + 1) as f32).powf(0.101);
        let ak = alpha / ((k + 1) as f32).powf(0.602);
        grad.fill(0.0);
        for _ in 0..SPSA_DIRECTIONS_PER_ITER {
            cancel.check()?;
            fill_spsa_direction(&mut direction, &mut rng);
            let plus = plus_array
                .as_slice_mut()
                .context("non-contiguous positive tile")?;
            let minus = minus_array
                .as_slice_mut()
                .context("non-contiguous negative tile")?;
            for i in 0..num_elements {
                let b = base_flat[i] + perturbation[i];
                let d = ck * direction[i];
                plus[i] = (b + d).clamp(0.0, 1.0);
                minus[i] = (b - d).clamp(0.0, 1.0);
            }
            let perceptual =
                calculate_perceptual_diff(&base_flat, plus, minus, &edge_flat, perceptual_weight);
            let loss_plus = run_model(&plus_array)?;
            cancel.check()?;
            let loss_minus = run_model(&minus_array)?;
            let diff = (loss_plus - loss_minus + perceptual) / (2.0 * ck);
            if !diff.is_finite() {
                return Err(anyhow::anyhow!("non-finite model loss").into());
            }
            for (g, d) in grad.iter_mut().zip(&direction) {
                *g += diff * d;
            }
        }
        update_perturbation(
            &mut perturbation,
            &mut momentum,
            &grad,
            &edge_flat,
            SPSA_DIRECTIONS_PER_ITER,
            ak,
            epsilon,
        );
        progress(k + 1);
    }
    let result_data = base_flat
        .iter()
        .zip(perturbation.iter())
        .map(|(b, p)| (b + p).clamp(0.0, 1.0))
        .collect();

    Array::from_shape_vec((shape[0], shape[1], shape[2], shape[3]), result_data)
        .context("reshaping the optimized tile")
        .map_err(Into::into)
}

fn calculate_perceptual_diff(
    base: &[f32],
    plus: &[f32],
    minus: &[f32],
    edges: &[f32],
    weight: f32,
) -> f32 {
    let n = base.len() as f32;
    let diff_sum: f32 = base
        .iter()
        .zip(plus.iter())
        .zip(minus.iter())
        .zip(edges.iter())
        .map(|(((b, p), m), e)| {
            let dp = p - b;
            let dm = m - b;
            let inv_edge = (1.5 - e).clamp(0.5, 1.5);
            (dp * dp - dm * dm) * inv_edge
        })
        .sum();
    weight * diff_sum * (1.0 / n) * 100.0
}

fn update_perturbation(
    perturbation: &mut [f32],
    momentum: &mut [f32],
    grad_accum: &[f32],
    edges: &[f32],
    count: u32,
    ak: f32,
    epsilon: f32,
) {
    let scale = 1.0 / count as f32;
    perturbation
        .iter_mut()
        .zip(momentum.iter_mut())
        .zip(grad_accum.iter())
        .zip(edges.iter())
        .for_each(|(((p, m), g), e)| {
            let weighted_grad = g * scale * e;
            *m = MOMENTUM_BETA * *m + (1.0 - MOMENTUM_BETA) * weighted_grad;
            let sign = if *m > 0.0 {
                1.0
            } else if *m < 0.0 {
                -1.0
            } else {
                0.0
            };
            *p = (*p - ak * sign).clamp(-epsilon, epsilon);
        });
}

fn get_nanos_seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_spsa_direction_uses_unit_steps() {
        let mut direction = vec![0.0f32; 1024];
        let mut rng = Xoshiro128::new(7);

        fill_spsa_direction(&mut direction, &mut rng);

        assert!(direction
            .iter()
            .all(|value| *value == 1.0 || *value == -1.0));
    }

    #[test]
    fn fill_spsa_direction_is_deterministic() {
        let mut first = vec![0.0f32; 256];
        let mut second = vec![0.0f32; 256];

        fill_spsa_direction(&mut first, &mut Xoshiro128::new(11));
        fill_spsa_direction(&mut second, &mut Xoshiro128::new(11));

        assert_eq!(first, second);
    }
}
