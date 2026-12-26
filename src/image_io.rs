use std::fs::{self, File};
use std::io::{BufWriter, Cursor, Read, Write};
use std::path::Path;

use anyhow::{ensure, Context};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use tempfile::NamedTempFile;

use crate::{Error, Result};

const MAX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_AXIS: u32 = 16384;
pub const MAX_PIXELS: u64 = 32 * 1024 * 1024;
pub const WATERMARK_PIXELS: u64 = 16 * 1024 * 1024;

pub fn read(path: &Path, pixel_limit: u64) -> anyhow::Result<DynamicImage> {
    read_image(path, pixel_limit).with_context(|| format!("cannot read {}", path.display()))
}

fn read_image(path: &Path, pixel_limit: u64) -> anyhow::Result<DynamicImage> {
    let meta = path.metadata()?;
    ensure!(meta.is_file(), "expected a regular image file");
    ensure!(meta.len() <= MAX_BYTES, "image exceeds 64 MiB");
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MAX_BYTES, "image exceeds 64 MiB");
    let format = image::guess_format(&bytes)?;
    ensure!(
        matches!(
            format,
            ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
        ),
        "only PNG, JPEG and WebP are supported"
    );
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_AXIS);
    limits.max_image_height = Some(MAX_AXIS);
    reader.limits(limits);
    let decoder = reader.into_decoder()?;
    let (width, height) = decoder.dimensions();
    ensure!((1..=MAX_AXIS).contains(&width) && (1..=MAX_AXIS).contains(&height)
        && u64::from(width) * u64::from(height) <= pixel_limit.min(MAX_PIXELS),
        "invalid or excessive dimensions {width} x {height} (limit {MAX_AXIS} per side and {pixel_limit} pixels)");
    Ok(DynamicImage::from_decoder(decoder)?)
}

/// Creating a missing directory in `missing/../file` can reveal an existing input alias.
/// Reject that ambiguity before walking a batch or creating any directories.
pub fn validate_destination(path: &Path) -> Result<()> {
    for part in path.ancestors().filter(|p| p.ends_with("..")) {
        if let Some(prefix) = part.parent() {
            if !prefix.as_os_str().is_empty() && !prefix.is_dir() {
                return Err(Error::Usage(format!(
                    "{}: cannot resolve '..' through {}, use a direct output path",
                    path.display(),
                    prefix.display()
                )));
            }
        }
    }
    Ok(())
}

pub fn check_output(input: &Path, output: &Path, overwrite: bool) -> Result<()> {
    let conflict = || {
        Error::Usage(format!(
            "output {} would replace the input",
            output.display()
        ))
    };
    if input == output {
        return Err(conflict());
    }
    let output_meta = match output.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        result => result.with_context(|| format!("checking output {}", output.display()))?,
    };
    if !output_meta.is_file() {
        return Err(Error::Usage(format!(
            "expected a regular output file at {}",
            output.display()
        )));
    }
    // same_file opens both paths, which would block on a named pipe.
    let input_meta = input
        .metadata()
        .with_context(|| format!("checking input {}", input.display()))?;
    if !input_meta.is_file() {
        return Err(anyhow::anyhow!("{} is not a regular image file", input.display()).into());
    }
    if same_file::is_same_file(input, output).context("checking file identity")? {
        return Err(conflict());
    }
    if !overwrite {
        return Err(anyhow::anyhow!(
            "{} already exists (use --overwrite to replace it)",
            output.display()
        )
        .into());
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Png,
    Jpeg(u8),
}

impl Encoding {
    pub fn for_file(output: &Path, quality: Option<u8>) -> Result<Self> {
        let ext = output.extension().unwrap_or_default();
        if ext.eq_ignore_ascii_case("png") && quality.is_none_or(|q| q == 100) {
            return Ok(Self::Png);
        }
        if (ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg"))
            && quality.is_none_or(|q| (1..100).contains(&q))
        {
            return Ok(Self::Jpeg(quality.unwrap_or(92)));
        }
        Err(Error::Usage(format!(
            "{}: choose .jpg or .jpeg for --output-quality 1–99, or .png for 100 (or omit --output-quality)",
            output.display()
        )))
    }
}

/// Stage the image beside its destination. A failed encode leaves any previous result intact.
pub fn save(
    image: &DynamicImage,
    input: &Path,
    path: &Path,
    encoding: Encoding,
    overwrite: bool,
    cancel: &crate::Cancellation,
) -> Result<()> {
    cancel.check()?;
    let parent = path.parent().context("missing output directory")?;
    let context = || format!("cannot save {}", path.display());
    fs::create_dir_all(parent).with_context(context)?;
    let mut temp = NamedTempFile::new_in(parent).with_context(context)?;
    {
        let mut writer = BufWriter::new(temp.as_file_mut());
        match encoding {
            Encoding::Png => image.write_to(&mut writer, ImageFormat::Png),
            Encoding::Jpeg(quality) => image.to_rgb8().write_with_encoder(
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, quality),
            ),
        }
        .with_context(context)?;
        writer.flush().with_context(context)?;
    }
    cancel.check()?;
    check_output(input, path, overwrite)?;
    if overwrite {
        temp.persist(path).with_context(context)?;
    } else {
        temp.persist_noclobber(path).with_context(context)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn total_pixel_limits_are_checked_separately_from_axis_and_file_limits() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("large.png");
        for (width, limit) in [(4097, WATERMARK_PIXELS), (8193, MAX_PIXELS)] {
            image::GrayImage::new(width, 4096).save(&path).unwrap();
            let error = read_image(&path, limit).unwrap_err();
            assert!(
                error.to_string().contains("excessive dimensions"),
                "{error}"
            );
        }
    }

    #[test]
    fn output_quality_selects_the_encoder_without_losing_png_alpha() {
        let dir = tempdir().unwrap();
        let img = DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            32,
            32,
            image::Rgba([10, 90, 200, 77]),
        ));
        for (name, quality, expected) in [
            ("a.png", None, Encoding::Png),
            ("b.PNG", Some(100), Encoding::Png),
            ("c.jpeg", None, Encoding::Jpeg(92)),
            ("d.jpg", Some(1), Encoding::Jpeg(1)),
            ("e.JPG", Some(99), Encoding::Jpeg(99)),
        ] {
            let path = dir.path().join(name);
            let encoding = Encoding::for_file(&path, quality).unwrap();
            assert_eq!(encoding, expected);
            save(
                &img,
                &dir.path().join("input.png"),
                &path,
                encoding,
                false,
                &crate::Cancellation::default(),
            )
            .unwrap();
            let bytes = fs::read(path).unwrap();
            if expected == Encoding::Png {
                assert_eq!(
                    image::load_from_memory(&bytes).unwrap().to_rgba8(),
                    img.to_rgba8()
                );
            } else {
                assert_eq!(image::guess_format(&bytes).unwrap(), ImageFormat::Jpeg);
            }
        }
    }

    #[test]
    fn cancelled_save_preserves_existing_output() {
        let tmp = tempdir().unwrap();
        let path = tmp.path().join("art.png");
        fs::write(&path, b"original").unwrap();
        let cancel = crate::Cancellation::default();
        cancel.cancel();
        assert!(matches!(
            save(
                &DynamicImage::new_rgb8(1, 1),
                &tmp.path().join("input.png"),
                &path,
                Encoding::Png,
                true,
                &cancel
            ),
            Err(Error::Interrupted)
        ));
        assert_eq!(fs::read(&path).unwrap(), b"original");
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    }
}
