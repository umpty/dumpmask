use std::io;

/// Why a run stopped. No message holds a value from the dump.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error("cannot read the dump: {0}")]
    Read(io::Error),
    #[error("cannot write the result: {0}")]
    Write(io::Error),
    #[error("line {line}: {what}")]
    Dump { line: u64, what: String },
    #[error("{0}")]
    Refused(String),
}

pub(crate) type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub(crate) fn dump(line: u64, what: impl Into<String>) -> Self {
        Self::Dump {
            line,
            what: what.into(),
        }
    }
}
