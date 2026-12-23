use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use anyhow::Context;
use hope_re::{Cancellation, Error, Result};
use walkdir::WalkDir;

use crate::cli::Input;

pub struct Paths {
    pub input: PathBuf,
    pub output: Option<PathBuf>,
}

/// Resolve all destinations before starting work, including paths that don't exist yet.
pub fn discover(
    source: &Input,
    destination: Option<&Path>,
    extension: &str,
    cancel: &Cancellation,
) -> Result<Vec<Paths>> {
    let root = &source.input;
    let mut exclude = None;
    if let Some(out) = destination {
        if let Ok(metadata) = out.symlink_metadata() {
            if !metadata.is_dir()
                || same_file::is_same_file(root, out).context("checking output directory")?
            {
                return Err(Error::Usage(format!(
                    "choose an output directory separate from {}",
                    root.display()
                )));
            }
            let dest = out.canonicalize().context("resolving output directory")?;
            if let Ok(relative) =
                dest.strip_prefix(root.canonicalize().context("resolving input directory")?)
            {
                exclude = Some(root.join(relative));
            }
        }
    }

    let walk = WalkDir::new(root)
        .min_depth(1)
        .max_depth(if source.recursive { usize::MAX } else { 1 })
        .into_iter()
        .filter_entry(|entry| Some(entry.path()) != exclude.as_deref());
    let mut files = Vec::new();
    for entry in walk {
        cancel.check()?;
        let entry = entry.context("listing images")?;
        if !entry.file_type().is_file() || !supported(entry.path()) {
            continue;
        }
        let input = entry.into_path();
        let relative = input.strip_prefix(root).context("invalid input path")?;
        let output = destination.map(|out| out.join(relative).with_extension(extension));
        files.push(Paths { input, output });
    }
    if files.is_empty() {
        return Err(anyhow::anyhow!("no PNG, JPEG or WebP images in {}", root.display()).into());
    }
    files.sort_by(|a, b| a.input.cmp(&b.input));
    if let Some(out) = destination {
        preflight(&files, out, cancel)?;
    }
    Ok(files)
}

fn supported(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        ["png", "jpg", "jpeg", "webp"]
            .iter()
            .any(|expected| ext.eq_ignore_ascii_case(expected))
    })
}

fn path_key(path: &Path) -> PathBuf {
    // The default Windows and macOS filesystems are case insensitive.
    if cfg!(any(windows, target_os = "macos")) {
        PathBuf::from(path.to_string_lossy().to_lowercase())
    } else {
        path.to_path_buf()
    }
}

fn preflight(files: &[Paths], root: &Path, cancel: &Cancellation) -> Result<()> {
    let mut outputs = HashSet::new();
    let mut parents = HashSet::new();
    #[cfg(unix)]
    let mut identities = HashSet::new();
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    for file in files {
        cancel.check()?;
        #[cfg(unix)]
        {
            let meta = file
                .input
                .metadata()
                .with_context(|| format!("checking {}", file.input.display()))?;
            identities.insert((meta.dev(), meta.ino()));
        }
        let output = file.output.as_deref().context("missing output path")?;
        if !outputs.insert(path_key(output)) {
            return Err(Error::Usage(format!(
                "multiple inputs map to {}",
                output.display()
            )));
        }
        for parent in output.ancestors().skip(1).take_while(|&p| p != root) {
            if !parents.insert(path_key(parent)) {
                break;
            }
            if parent.symlink_metadata().is_ok_and(|meta| !meta.is_dir()) {
                return Err(Error::Usage(format!(
                    "unsafe output directory {}",
                    parent.display()
                )));
            }
        }
    }
    if let Some(conflict) = parents.intersection(&outputs).next() {
        return Err(Error::Usage(format!(
            "{} would be both a file and a directory",
            conflict.display()
        )));
    }
    for output in files.iter().filter_map(|file| file.output.as_ref()) {
        cancel.check()?;
        let Ok(metadata) = output.symlink_metadata() else {
            continue;
        };
        #[cfg(unix)]
        let replaces_input = identities.contains(&(metadata.dev(), metadata.ino()));
        #[cfg(not(unix))]
        let replaces_input = files
            .iter()
            .any(|file| same_file::is_same_file(&file.input, output).unwrap_or(true));
        if !metadata.is_file() || replaces_input {
            return Err(Error::Usage(format!(
                "{} conflicts with an input or is not a regular file",
                output.display()
            )));
        }
    }
    Ok(())
}
