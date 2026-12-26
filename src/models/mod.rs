//! The v2.6.3 pins come from Hope RE's model_downloader.rs. The CLI version is independent.

mod runtime;
#[cfg(test)]
mod tests;

use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{env, fs};

use anyhow::Context;
use futures_util::{Stream, StreamExt};
pub use runtime::LoadedModel;
use sha2::{Digest, Sha256};

use crate::{Algorithm, Cancellation, Error, Result};

const RELEASE: &str = "https://github.com/HopeArtOrg/hope-re/releases/download/v2.6.3";

pub struct Model {
    pub algorithm: Algorithm,
    pub size: u64,
    sha256: &'static str,
}

pub const MODELS: [Model; 3] = [
    Model {
        algorithm: Algorithm::Noise,
        size: 351470439,
        sha256: "83db45e0fcf2ae7f95822fc2afbffd299ba71a79e01fc3f274c35de662a2e07d",
    },
    Model {
        algorithm: Algorithm::Glaze,
        size: 351461680,
        sha256: "3cb3d787aa1e7a26a352b9066644b8478d7bf12b06cd66ca775c6daf7a3a137b",
    },
    Model {
        algorithm: Algorithm::Nightshade,
        size: 351467826,
        sha256: "50998dcf6ea6d5455d71c13a21c98e1e25365ce63e021bc6d0caac6320a07a68",
    },
];

pub fn directory(explicit: Option<&Path>) -> Result<PathBuf> {
    let dir = explicit
        .map(Path::to_owned)
        .or_else(|| env::var_os("HOPE_MODELS").map(PathBuf::from))
        .or_else(|| dirs::cache_dir().map(|dir| dir.join("hope-re/models")))
        .context("cannot resolve user cache, please set --models-dir")?;
    if dir.as_os_str().is_empty() {
        return Err(Error::Usage("model directory cannot be empty".into()));
    }
    Ok(dir)
}

#[derive(Debug, PartialEq, Eq)]
pub enum State {
    Ready,
    Missing,
    Invalid(&'static str),
}

impl State {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Missing => "missing",
            Self::Invalid(_) => "invalid",
        }
    }
}

impl Model {
    pub fn for_algorithm(algorithm: Algorithm) -> &'static Self {
        match algorithm {
            Algorithm::Noise => &MODELS[0],
            Algorithm::Glaze => &MODELS[1],
            Algorithm::Nightshade => &MODELS[2],
        }
    }

    pub fn path(&self, dir: &Path) -> PathBuf {
        dir.join(format!("{}_algorithm.onnx", self.algorithm.name()))
    }

    pub fn status(&self, dir: &Path, cancel: &Cancellation) -> Result<State> {
        self.inspect(&self.path(dir), &mut std::io::sink(), cancel)
    }

    fn matches(&self, count: u64, hash: Sha256) -> bool {
        use std::fmt::Write as _;
        let mut digest = String::with_capacity(64);
        for byte in hash.finalize() {
            write!(&mut digest, "{byte:02x}").expect("writing to a String cannot fail");
        }
        count == self.size && digest == self.sha256
    }

    fn inspect(&self, path: &Path, sink: &mut impl Write, cancel: &Cancellation) -> Result<State> {
        cancel.check()?;
        let context = || format!("cannot check {}", path.display());
        let metadata = match path.symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(State::Missing),
            result => result.with_context(context)?,
        };
        if !metadata.is_file() {
            return Ok(State::Invalid("expected a regular file"));
        }
        let file = fs::File::open(path).with_context(context)?;
        if metadata.len() != self.size {
            let mut prefix = Vec::new();
            file.take(64)
                .read_to_end(&mut prefix)
                .with_context(context)?;
            return Ok(State::Invalid(
                if prefix.starts_with(b"version https://git-lfs.github.com/spec/") {
                    "Git LFS pointer, expected ONNX data"
                } else {
                    "unexpected file size"
                },
            ));
        }
        let mut file = file.take(self.size + 1);
        let mut buf = vec![0; 128 * 1024];
        let mut count = 0;
        let mut hash = Sha256::new();
        loop {
            cancel.check()?;
            let n = file.read(&mut buf).with_context(context)?;
            if n == 0 {
                break;
            }
            count += n as u64;
            hash.update(&buf[..n]);
            sink.write_all(&buf[..n]).context("buffering model")?;
        }
        Ok(if self.matches(count, hash) {
            State::Ready
        } else {
            State::Invalid("size or SHA-256 mismatch")
        })
    }

    // ORT must parse the same bytes that were verified, even if the file gets replaced.
    fn verified_bytes(&self, dir: &Path, cancel: &Cancellation) -> Result<Vec<u8>> {
        let path = self.path(dir);
        let mut bytes = Vec::new();
        let reason = match self.inspect(&path, &mut bytes, cancel)? {
            State::Ready => return Ok(bytes),
            State::Missing => "missing",
            State::Invalid(reason) => reason,
        };
        Err(Error::Model(format!(
            "{}: {reason}. Run hope-re models download {} --models-dir {:?}",
            path.display(),
            self.algorithm.name(),
            dir
        )))
    }

    /// Returns true when the cache changed. Holding the lock also protects the rename.
    pub async fn download(
        &self,
        dir: &Path,
        cancel: &Cancellation,
        progress: impl FnMut(u64),
    ) -> Result<bool> {
        cancel.check()?;
        fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
        let dest = self.path(dir);
        let lock = fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dest.with_extension("onnx.lock"))
            .context("opening download lock")?;
        lock.try_lock().with_context(|| {
            format!(
                "cannot lock {} for download, check for another download",
                dest.display()
            )
        })?;
        if self.status(dir, cancel)? == State::Ready {
            return Ok(false);
        }
        let transfer = async {
            let url = format!("{RELEASE}/{}_algorithm.onnx", self.algorithm.name());
            let client = reqwest::Client::builder()
                .https_only(true)
                .connect_timeout(Duration::from_secs(30))
                .read_timeout(Duration::from_secs(60))
                .build()
                .context("creating download client")?;
            let response = client
                .get(&url)
                .header("Accept", "application/octet-stream")
                .send()
                .await
                .and_then(reqwest::Response::error_for_status)
                .with_context(|| format!("download failed for {url}"))?;
            if response.content_length().is_some_and(|n| n != self.size) {
                return Err(Error::Model(format!(
                    "unexpected download size for {}",
                    dest.display()
                )));
            }
            self.store(&dest, response.bytes_stream(), cancel, progress)
                .await?;
            Ok(true)
        };
        tokio::select! {
            biased;
            _ = cancel.interrupted() => Err(Error::Interrupted),
            outcome = transfer => outcome,
        }
    }

    async fn store<B: AsRef<[u8]>, E: std::fmt::Display>(
        &self,
        dest: &Path,
        mut stream: impl Stream<Item = std::result::Result<B, E>> + Unpin,
        cancel: &Cancellation,
        mut progress: impl FnMut(u64),
    ) -> Result<()> {
        let mut temp = tempfile::Builder::new()
            .prefix(".hope-model-")
            .tempfile_in(dest.parent().context("missing model directory")?)
            .context("creating temporary download")?;
        let mut hash = Sha256::new();
        let mut count = 0;
        while let Some(chunk) = stream.next().await {
            cancel.check()?;
            let chunk = chunk.map_err(|e| anyhow::anyhow!("download interrupted: {e}"))?;
            let bytes = chunk.as_ref();
            if bytes.len() as u64 > self.size - count {
                return Err(Error::Model(format!(
                    "download too large for {}",
                    dest.display()
                )));
            }
            temp.write_all(bytes).context("writing model")?;
            hash.update(bytes);
            count += bytes.len() as u64;
            progress(count);
        }
        cancel.check()?;
        if !self.matches(count, hash) {
            return Err(Error::Model(format!(
                "size or SHA-256 mismatch for {}",
                dest.display()
            )));
        }
        temp.as_file().sync_all().context("flushing model")?;
        cancel.check()?;
        temp.persist(dest)
            .with_context(|| format!("installing {}", dest.display()))?;
        Ok(())
    }
}
