use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use hope_re::{Algorithm, Device, Style, Target};

#[derive(Parser, Debug)]
#[command(
    name = "hope-re",
    version,
    about,
    after_help = "First use: hope-re models download noise\nWatermark commands run without models."
)]
pub struct Cli {
    /// Emit one JSON result on stdout
    #[arg(long, global = true)]
    pub json: bool,
    /// Suppress progress and informational messages
    #[arg(long, global = true)]
    pub quiet: bool,
    #[command(subcommand)]
    pub command: Command,
}

// clap checks duplicates within each subcommand, but merges global options across levels.
pub fn check_global_options() -> hope_re::Result<()> {
    let mut seen = std::collections::HashSet::new();
    for arg in std::env::args_os().skip(1).take_while(|arg| arg != "--") {
        let value = arg.to_string_lossy();
        let option = value.split('=').next().unwrap_or_default();
        if matches!(option, "--quiet" | "--json" | "--seed" | "--models-dir")
            && !seen.insert(option.to_owned())
        {
            return Err(hope_re::Error::Usage(format!(
                "{option} cannot be repeated"
            )));
        }
    }
    Ok(())
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Protect a file or folder using a previously downloaded ONNX model
    Protect(Protect),
    /// Embed, extract or verify an invisible text watermark
    Watermark {
        /// Use the same unsigned 64-bit seed for embedding and reading
        #[arg(long, global = true)]
        seed: Option<u64>,
        #[command(subcommand)]
        action: Watermark,
    },
    /// Inspect or explicitly download the protection models
    Models {
        /// Directory containing the ONNX files [default: HOPE_MODELS or user cache]
        #[arg(long, global = true)]
        models_dir: Option<PathBuf>,
        #[command(subcommand)]
        action: Models,
    },
}

#[derive(Args, Debug)]
pub struct Input {
    /// PNG, JPEG or WebP file, or a folder of images
    pub input: PathBuf,
    /// Include subfolders of a directory input
    #[arg(long)]
    pub recursive: bool,
}

#[derive(Args, Debug)]
pub struct Output {
    /// Destination file or, for a folder input, destination directory
    #[arg(short, long)]
    pub output: PathBuf,
    /// Replace existing results without modifying input files
    #[arg(long)]
    pub overwrite: bool,
}

#[derive(Args, Debug)]
pub struct Protect {
    #[command(flatten)]
    pub source: Input,
    #[command(flatten)]
    pub dest: Output,
    /// Protection algorithm
    #[arg(long, value_enum, default_value = "noise")]
    pub algorithm: Algorithm,
    /// Strength of the pixel changes (1–50)
    #[arg(long, default_value_t = 30, value_parser = clap::value_parser!(u8).range(1..=50))]
    pub intensity: u8,
    /// Percentage of the iteration budget (0, 25, 50, 75, 100). Zero runs one iteration
    #[arg(long, default_value_t = 75, value_parser = render_quality)]
    pub render_quality: u8,
    /// JPEG quality 1–99 (default 92), or 100 for PNG. A .png output implies 100
    #[arg(long, value_parser = clap::value_parser!(u8).range(1..=100))]
    pub output_quality: Option<u8>,
    /// Glaze only [default: abstract]
    #[arg(long, value_enum)]
    pub style: Option<Style>,
    /// Nightshade only [default: dog]
    #[arg(long, value_enum)]
    pub target: Option<Target>,
    /// Inference provider. Only auto may fall back to CPU
    #[arg(long, value_enum, default_value = "auto")]
    pub device: Device,
    /// Directory containing the ONNX files [default: HOPE_MODELS or user cache]
    #[arg(long)]
    pub models_dir: Option<PathBuf>,
}

fn render_quality(value: &str) -> std::result::Result<u8, String> {
    match value.parse::<u8>() {
        Ok(n @ (0 | 25 | 50 | 75 | 100)) => Ok(n),
        _ => Err("expected 0, 25, 50, 75 or 100".into()),
    }
}

fn watermark_text(value: &str) -> std::result::Result<String, String> {
    if (1..=4096).contains(&value.len()) {
        Ok(value.to_owned())
    } else {
        Err("expected 1–4096 UTF-8 bytes".into())
    }
}

#[derive(Subcommand, Debug)]
pub enum Watermark {
    /// Write a signed PNG and report the embedded byte length
    Embed {
        #[command(flatten)]
        source: Input,
        #[command(flatten)]
        dest: Output,
        /// Text to embed (1–4096 UTF-8 bytes, subject to image capacity)
        #[arg(long, value_parser = watermark_text)]
        text: String,
    },
    /// Decode a known number of UTF-8 bytes
    Extract {
        #[command(flatten)]
        source: Input,
        /// Byte length reported by embed (1–4096)
        #[arg(long, value_name = "BYTES", value_parser = clap::value_parser!(u32).range(1..=4096))]
        length: u32,
    },
    /// Compare the extracted bytes with the expected text (exit 4 on mismatch)
    Verify {
        #[command(flatten)]
        source: Input,
        /// Exact text to verify (1–4096 UTF-8 bytes)
        #[arg(long, value_name = "TEXT", value_parser = watermark_text)]
        expect: String,
    },
}

#[derive(Subcommand, Debug)]
pub enum Models {
    /// Check the size and SHA-256 of the three local models
    Status,
    /// Download and verify the selected model or all three (~351 MB each)
    Download {
        #[arg(value_parser = ["noise", "glaze", "nightshade", "all"])]
        model: String,
    },
}
