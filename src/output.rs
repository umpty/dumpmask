//! Where a result goes: to standard output, or to a file that appears when it
//! is complete.

use std::fs::File;
use std::io::{self, Seek, Write};
use std::path::{Path, PathBuf};

use tempfile::{Builder, NamedTempFile};

use crate::error::Error;
use crate::name::plain;

pub(crate) enum Output {
    /// It is kept aside until it is complete, so that nobody reads a part.
    Standard {
        part: File,
    },
    File {
        part: NamedTempFile,
        path: PathBuf,
    },
}

impl Output {
    /// Prepares a new file, readable by its owner only. An existing one is
    /// refused, because it can be the dump itself.
    pub(crate) fn open(path: Option<&Path>) -> Result<Self, Error> {
        let Some(path) = path.filter(|path| *path != Path::new("-")) else {
            let part =
                tempfile::tempfile().map_err(|error| fault(&std::env::temp_dir(), &error))?;
            return Ok(Self::Standard { part });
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

    pub(crate) fn writer(&self) -> Box<dyn Write + '_> {
        match self {
            Self::Standard { part } => Box::new(part),
            Self::File { part, .. } => Box::new(part.as_file()),
        }
    }

    /// Gives the file its name, or writes all of it to standard output.
    pub(crate) fn finish(self) -> Result<(), Error> {
        let (part, path) = match self {
            Self::File { part, path } => (part, path),
            Self::Standard { mut part } => {
                let mut out = io::stdout().lock();
                return part
                    .rewind()
                    .and_then(|()| io::copy(&mut part, &mut out))
                    .and_then(|_| out.flush())
                    .map_err(Error::Write);
            }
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

/// Windows tells about Ctrl-C, and about a console that is closed.
#[cfg(windows)]
struct Watch(std::sync::Arc<std::sync::Mutex<Option<PathBuf>>>);

#[cfg(windows)]
impl Watch {
    fn start() -> io::Result<Self> {
        const STOPPED: i32 = 130;
        let unfinished = std::sync::Arc::new(std::sync::Mutex::new(None::<PathBuf>));
        let known = std::sync::Arc::clone(&unfinished);
        ctrlc::set_handler(move || {
            if let Ok(Some(path)) = known.lock().as_deref() {
                _ = std::fs::remove_file(path);
            }
            std::process::exit(STOPPED);
        })
        .map_err(io::Error::other)?;
        Ok(Self(unfinished))
    }

    fn remove(self, path: &Path) -> io::Result<()> {
        let path = std::path::absolute(path)?;
        if let Ok(mut unfinished) = self.0.lock() {
            *unfinished = Some(path);
        }
        Ok(())
    }
}
