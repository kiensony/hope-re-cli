use std::path::Path;

use assert_cmd::Command;
use image::{Rgba, RgbaImage};

pub fn cli(dir: &Path) -> Command {
    let mut command = Command::cargo_bin("hope-re").unwrap();
    command
        .current_dir(dir)
        .env("HOPE_MODELS", dir.join("models"))
        .env("RAYON_NUM_THREADS", "2");
    command
}

pub fn sample(path: &Path) {
    RgbaImage::from_fn(128, 128, |x, y| {
        Rgba([(x + 20) as u8, (y + 42) as u8, 160, 240])
    })
    .save(path)
    .unwrap();
}
