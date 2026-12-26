pub mod models;

use std::path::Path;

use anyhow::Context;
use hope_re::{
    image_io::{self, Encoding},
    models::{directory, LoadedModel},
    protection::Settings,
    watermark, Cancellation, Error, Result,
};

use crate::cli::{Input, Output, Protect, Watermark};
use crate::{
    batch::{self, Paths},
    report::{Outcome, Summary},
};

enum Operation<'a> {
    Protect {
        options: &'a Protect,
        settings: Settings,
        model: Option<Box<LoadedModel>>,
    },
    Embed(&'a str, Option<u64>),
    Extract(usize, Option<u64>),
    Verify(&'a str, Option<u64>),
}

pub struct Job<'a> {
    source: &'a Input,
    dest: Option<&'a Output>,
    operation: Operation<'a>,
}

impl<'a> Job<'a> {
    pub fn protect(options: &'a Protect) -> Result<Self> {
        let settings = Settings::new(
            options.algorithm,
            options.intensity,
            options.render_quality,
            options.style,
            options.target,
        )?;
        Ok(Self {
            source: &options.source,
            dest: Some(&options.dest),
            operation: Operation::Protect {
                options,
                settings,
                model: None,
            },
        })
    }

    pub fn watermark(command: &'a Watermark, seed: Option<u64>) -> Self {
        match command {
            Watermark::Embed { source, dest, text } => Self {
                source,
                dest: Some(dest),
                operation: Operation::Embed(text, seed),
            },
            Watermark::Extract { source, length } => Self {
                source,
                dest: None,
                operation: Operation::Extract(*length as usize, seed),
            },
            Watermark::Verify { source, expect } => Self {
                source,
                dest: None,
                operation: Operation::Verify(expect, seed),
            },
        }
    }

    pub fn run(mut self, cancel: &Cancellation, quiet: bool, json: bool) -> Result<u8> {
        let input = &self.source.input;
        let is_batch = input.is_dir();
        if self.source.recursive && !is_batch {
            return Err(Error::Usage(
                "--recursive requires a directory input".into(),
            ));
        }
        let output = self.dest.map(|d| d.output.as_path());
        if let Some(path) = output {
            image_io::validate_destination(path)?;
        }
        let files = if is_batch {
            let extension = match &self.operation {
                Operation::Protect { options, .. } if options.output_quality != Some(100) => "jpg",
                _ => "png",
            };
            batch::discover(self.source, output, extension, cancel)?
        } else {
            vec![Paths {
                input: input.clone(),
                output: output.map(Path::to_path_buf),
            }]
        };
        let mut summary = Summary::default();
        for paths in files {
            let result = self.process(&paths.input, paths.output.as_deref(), cancel, quiet);
            let interrupted = matches!(result, Err(Error::Interrupted));
            summary.report(&paths, result, is_batch, json)?;
            if interrupted {
                break;
            }
        }
        summary.finish(is_batch, json)
    }

    fn process(
        &mut self,
        input: &Path,
        output: Option<&Path>,
        cancel: &Cancellation,
        quiet: bool,
    ) -> Result<Outcome> {
        cancel.check()?;
        let overwrite = self.dest.is_some_and(|d| d.overwrite);
        let read_watermark = || image_io::read(input, image_io::WATERMARK_PIXELS);
        match &mut self.operation {
            Operation::Protect {
                options,
                settings,
                model,
            } => {
                let path = output.context("missing output path")?;
                let encoding = Encoding::for_file(path, options.output_quality)?;
                image_io::check_output(input, path, overwrite)?;
                let image = image_io::read(input, image_io::MAX_PIXELS)?;
                if model.is_none() {
                    let dir = directory(options.models_dir.as_deref())?;
                    *model = Some(Box::new(LoadedModel::load(
                        &dir,
                        options.algorithm,
                        options.device,
                        cancel,
                    )?));
                }
                let engine = model.as_mut().context("missing session")?;
                let bar = crate::progress::bar(
                    quiet,
                    format!("{} {}", options.algorithm.name(), input.display()),
                );
                let protected = engine.protect(&image, settings, cancel, |done, total| {
                    if bar.length() != Some(total) {
                        bar.set_length(total);
                    }
                    bar.set_position(done);
                })?;
                image_io::save(&protected, input, path, encoding, overwrite, cancel)?;
                bar.finish_and_clear();
                Ok(Outcome::Protected(options.algorithm, engine.device))
            }
            Operation::Embed(text, seed) => {
                let path = output.context("missing output path")?;
                if !path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("png"))
                {
                    return Err(Error::Usage(
                        "watermark output must have a .png extension".into(),
                    ));
                }
                image_io::check_output(input, path, overwrite)?;
                let signed = watermark::embed(read_watermark()?, text, *seed)?;
                image_io::save(&signed, input, path, Encoding::Png, overwrite, cancel)?;
                Ok(Outcome::Embedded(text.len()))
            }
            Operation::Extract(length, seed) => {
                let bytes = watermark::extract(read_watermark()?, *length, *seed)?;
                cancel.check()?;
                Ok(Outcome::Extracted(String::from_utf8(bytes).context(
                    "watermark is not valid UTF-8, check the length and seed",
                )?))
            }
            Operation::Verify(expected, seed) => {
                let bytes = watermark::extract(read_watermark()?, expected.len(), *seed)?;
                cancel.check()?;
                if bytes != expected.as_bytes() {
                    return Err(Error::Mismatch);
                }
                Ok(Outcome::Verified)
            }
        }
    }
}
