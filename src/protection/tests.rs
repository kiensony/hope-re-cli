use super::*;
use image::{DynamicImage, Rgba, RgbaImage};

#[test]
fn all_render_presets_follow_the_per_tile_iteration_budgets() {
    for (algorithm, expected) in [
        (Algorithm::Noise, [1, 125, 250, 375, 500]),
        (Algorithm::Glaze, [1, 150, 300, 450, 600]),
        (Algorithm::Nightshade, [1, 187, 375, 562, 750]),
    ] {
        for (quality, iterations) in [0, 25, 50, 75, 100].into_iter().zip(expected) {
            assert_eq!(
                Settings::new(algorithm, 30, quality, None, None)
                    .unwrap()
                    .iterations,
                iterations
            );
        }
    }
}

#[test]
fn settings_match_desktop_controls_and_input_indices() {
    for (algorithm, max, normal, epsilon, expected_index) in [
        (Algorithm::Noise, 500, 375, 0.144, None),
        (Algorithm::Glaze, 600, 450, 0.108, Some(0)),
        (Algorithm::Nightshade, 750, 562, 0.096, Some(0)),
    ] {
        let params = Settings::new(algorithm, 30, 75, None, None).unwrap();
        assert!((params.epsilon - epsilon).abs() < 1e-6);
        assert_eq!(params.iterations, normal);
        assert_eq!(params.index, expected_index);
        assert_eq!(
            Settings::new(algorithm, 50, 100, None, None)
                .unwrap()
                .iterations,
            max
        );
        assert_eq!(
            Settings::new(algorithm, 1, 0, None, None)
                .unwrap()
                .iterations,
            1
        );
    }
    assert_eq!(
        Settings::new(Algorithm::Glaze, 30, 50, Some(Style::Watercolor), None)
            .unwrap()
            .index,
        Some(4)
    );
    let nightshade = Settings::new(Algorithm::Nightshade, 30, 25, None, Some(Target::Cat)).unwrap();
    assert_eq!((nightshade.iterations, nightshade.index), (187, Some(1)));
}

#[test]
fn renders_overlapping_and_resized_tiles_without_losing_alpha() {
    let params = Settings::new(Algorithm::Noise, 30, 0, None, None).unwrap();
    let input = DynamicImage::ImageRgba8(RgbaImage::from_fn(225, 143, |x, y| {
        Rgba([80, 125, 120, (x + y) as u8])
    }));
    let mut calls = 0;
    let mut events = Vec::new();
    let output = tiling::render(
        &input,
        &params,
        &Cancellation::default(),
        |tile| {
            assert_eq!(tile.shape(), &[1, 224, 224, 3]);
            calls += 1;
            Ok(tile[[0, 0, 0, 0]])
        },
        |done, total| events.push((done, total)),
    )
    .unwrap();
    assert_eq!(events.last(), Some(&(2, 2)));
    assert_eq!(calls, 16);
    assert_eq!((output.width(), output.height()), (225, 143));
    let mut changed = 0;
    for (src, dst) in input.to_rgba8().pixels().zip(output.to_rgba8().pixels()) {
        assert_eq!(src[3], dst[3]);
        assert!(src[0].abs_diff(dst[0]) <= 38);
        if src != dst {
            changed += 1;
        }
    }
    assert!(changed > 0);
}

#[test]
fn stops_at_cancellation_or_nonfinite_loss() {
    let params = Settings::new(Algorithm::Noise, 1, 25, None, None).unwrap();
    let input = DynamicImage::new_rgb8(224, 224);
    let cancel = Cancellation::default();
    let result = tiling::render(&input, &params, &cancel, |_| Ok(f32::NAN), |_, _| {});
    assert!(result.is_err());
    let mut calls = 0;
    let result = tiling::render(
        &input,
        &params,
        &cancel,
        |_| {
            calls += 1;
            cancel.cancel();
            Ok(0.)
        },
        |_, _| {},
    );
    assert!(matches!(result, Err(Error::Interrupted)));
    assert_eq!(calls, 1);
}

// Upstream's test seed is the one-based tile number. Use its CPU images as an independent reference.
#[test]
#[ignore = "requires all three verified models in HOPE_MODELS"]
fn compares_to_upstream_cpu_renders() {
    let dir = std::path::PathBuf::from(std::env::var_os("HOPE_MODELS").unwrap());
    let input =
        image::load_from_memory(include_bytes!("../../tests/fixtures/gradient.png")).unwrap();
    for (algorithm, style, target) in [
        (Algorithm::Noise, None, None),
        (Algorithm::Glaze, Some(Style::Watercolor), None),
        (Algorithm::Nightshade, None, Some(Target::Cat)),
    ] {
        let cancel = Cancellation::default();
        let settings = Settings::new(algorithm, 30, 0, style, target).unwrap();
        let mut model = LoadedModel::load(&dir, algorithm, crate::Device::Cpu, &cancel).unwrap();
        let output = model
            .protect(&input, &settings, &cancel, |_, _| {})
            .unwrap()
            .into_rgba8();
        let expected = image::open(format!("tests/fixtures/{}.png", algorithm.name()))
            .unwrap()
            .into_rgba8();
        assert_eq!(output.dimensions(), expected.dimensions());
        let mut total = 0_u64;
        for (a, b) in output.pixels().zip(expected.pixels()) {
            assert_eq!(a[3], b[3]);
            for channel in 0..3 {
                total += u64::from(a[channel].abs_diff(b[channel]));
            }
        }
        let mean = total as f64 / f64::from(expected.width() * expected.height() * 3);
        println!("{algorithm:?}: mean absolute RGB difference {mean:.6}");
        assert!(
            mean <= 1.0,
            "{algorithm:?}: RGB difference {mean} exceeds tolerance"
        );
    }
}
