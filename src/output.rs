//! Where a result goes: to standard output, or to a file that appears when it
//! is complete.

use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use tempfile::{Builder, NamedTempFile};

use crate::error::Error;
use crate::name::plain;

pub(crate) enum Output {
    Standard,
    File { part: NamedTempFile, path: PathBuf },
}

impl Output {
    /// Prepares a new file, readable by its owner only. An existing one is
    /// refused, because it can be the dump itself.
    pub(crate) fn open(path: Option<&Path>) -> Result<Self, Error> {
        let Some(path) = path.filter(|path| *path != Path::new("-")) else {
            return Ok(Self::Standard);
        };
        if path.symlink_metadata().is_ok() {
            return Err(exists(path));
        }
        let directory = match path.parent() {
            Some(directory) if directory != Path::new("") => directory,
            _ => Path::new("."),
        };
        let watch = Watch::start().map_err(Error::Write)?;
        let part = Builder::new()
            .prefix(".dumpmask-")
            .tempfile_in(directory)
            .map_err(|error| fault(directory, &error))?;
        watch.remove(part.path()).map_err(Error::Write)?;
        Ok(Self::File {
            part,
            path: path.to_owned(),
        })
    }

    pub(crate) fn is_standard(&self) -> bool {
        matches!(self, Self::Standard)
    }

    pub(crate) fn writer(&self) -> Box<dyn Write + '_> {
        match self {
            Self::Standard => Box::new(io::stdout().lock()),
            Self::File { part, .. } => Box::new(part.as_file()),
        }
    }

    /// Gives the file its name.
    pub(crate) fn finish(self) -> Result<(), Error> {
        let Self::File { part, path } = self else {
            return Ok(());
        };
        part.as_file().sync_all().map_err(Error::Write)?;
        part.persist_noclobber(&path)
            .map(|_: File| ())
            .map_err(|error| match error.error.kind() {
                io::ErrorKind::AlreadyExists => exists(&path),
                _ => fault(&path, &error.error),
            })
    }
}

fn fault(path: &Path, error: &io::Error) -> Error {
    Error::Refused(format!("{}: {error}", plain(&path.to_string_lossy())))
}

fn exists(path: &Path) -> Error {
    Error::Refused(format!(
        "{} exists already: remove it first, or choose another name",
        plain(&path.to_string_lossy())
    ))
}

/// Removes the unfinished file when a signal ends the program. It listens
/// before there is a file, so that no signal comes too early.
#[cfg(unix)]
struct Watch(signal_hook::iterator::Signals);

#[cfg(unix)]
impl Watch {
    fn start() -> io::Result<Self> {
        use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};

        signal_hook::iterator::Signals::new([SIGINT, SIGTERM, SIGHUP]).map(Self)
    }

    fn remove(mut self, path: &Path) -> io::Result<()> {
        const KILLED_BY_SIGNAL: i32 = 128;
        let path = std::path::absolute(path)?;
        std::thread::spawn(move || {
            if let Some(signal) = self.0.forever().next() {
                _ = std::fs::remove_file(&path);
                std::process::exit(KILLED_BY_SIGNAL + signal);
            }
        });
        Ok(())
    }
}

/// Windows keeps the unfinished file, whose name starts with `.dumpmask-`.
#[cfg(not(unix))]
struct Watch;

#[cfg(not(unix))]
impl Watch {
    #[expect(clippy::unnecessary_wraps, reason = "the same on every system")]
    fn start() -> io::Result<Self> {
        Ok(Self)
    }

    #[expect(
        clippy::unnecessary_wraps,
        clippy::unused_self,
        reason = "the same on every system"
    )]
    fn remove(self, _: &Path) -> io::Result<()> {
        Ok(())
    }
}
