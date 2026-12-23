//! Local image processing and model management for Hope RE.

pub mod error;
pub mod image_io;
pub mod models;
pub mod protection;
pub mod watermark;

use clap::ValueEnum;
pub use error::{Error, Result};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};

/// One cancellation signal for CPU-bound loops and pending download requests.
#[derive(Default)]
pub struct Cancellation {
    stopped: AtomicBool,
    notify: tokio::sync::Notify,
}

impl Cancellation {
    pub fn cancel(&self) {
        self.stopped.store(true, Ordering::Release);
        self.notify.notify_one();
    }

    pub fn check(&self) -> Result<()> {
        if self.stopped.load(Ordering::Acquire) {
            Err(Error::Interrupted)
        } else {
            Ok(())
        }
    }

    async fn interrupted(&self) {
        if self.check().is_ok() {
            self.notify.notified().await;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Algorithm {
    Noise,
    Glaze,
    Nightshade,
}

impl Algorithm {
    pub fn name(self) -> &'static str {
        match self {
            Self::Noise => "noise",
            Self::Glaze => "glaze",
            Self::Nightshade => "nightshade",
        }
    }
}

// Values are the indices expected by the v2.6.3 ONNX inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[repr(i32)]
pub enum Style {
    Abstract = 0,
    Impressionist = 1,
    Cubist = 2,
    Sketch = 3,
    Watercolor = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[repr(i32)]
pub enum Target {
    Dog = 0,
    Cat = 1,
    Car = 2,
    Landscape = 3,
    Person = 4,
    Building = 5,
    Food = 6,
    Abstract = 7,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Device {
    Auto,
    Cpu,
    Coreml,
    Cuda,
}
