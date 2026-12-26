pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0:#}")]
    Processing(#[from] anyhow::Error),
    #[error("{0}")]
    Usage(String),
    #[error("{0}")]
    Model(String),
    #[error("watermark does not match the expected text")]
    Mismatch,
    #[error("interrupted")]
    Interrupted,
}

impl Error {
    pub fn code(&self) -> u8 {
        match self {
            Self::Processing(_) => 1,
            Self::Usage(_) => 2,
            Self::Model(_) => 3,
            Self::Mismatch => 4,
            Self::Interrupted => 130,
        }
    }
}
