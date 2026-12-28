//! Runs the program as a user does.

mod apply;
mod equality;
mod findings;
mod plan;
mod refusals;
mod second_look;
mod third_look;
mod usage;

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use tempfile::TempDir;

/// Dumps of the database in `tests/real/shop.sql`, made by the servers.
const DUMPS: [&[u8]; 2] = [include_bytes!("mysql.sql"), include_bytes!("mariadb.sql")];

struct Run {
    code: Option<i32>,
    out: String,
    err: String,
}

fn command(arguments: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_dumpmask"));
    command
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn run(arguments: &[&str], input: &[u8]) -> Run {
    let mut child = command(arguments).spawn().expect("the program starts");
    let mut stdin = child.stdin.take().expect("stdin is a pipe");
    let input = input.to_vec();
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let output = child.wait_with_output().expect("the program ends");
    _ = writer.join();
    Run {
        code: output.status.code(),
        out: String::from_utf8_lossy(&output.stdout).into_owned(),
        err: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

struct Place {
    directory: TempDir,
}

impl Place {
    fn new() -> Self {
        Self {
            directory: TempDir::new().expect("there is a temporary directory"),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }

    fn file(&self, name: &str, content: &[u8]) -> String {
        let path = self.path(name);
        std::fs::write(&path, content).expect("the file can be written");
        path.to_str().expect("the path is UTF-8").to_owned()
    }

    fn names(&self) -> Vec<String> {
        let entries = std::fs::read_dir(self.directory.path()).expect("the directory is there");
        let mut names: Vec<String> = entries
            .map(|entry| entry.expect("it can be read").file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

/// Applies a plan, given without its first line.
fn apply(plan: &str, dump: impl AsRef<[u8]>) -> Run {
    let place = Place::new();
    let plan = place.file("plan.toml", format!("version = 1\n{plan}").as_bytes());
    run(&["apply", &plan], dump.as_ref())
}

/// Applies a plan and returns the result, which has to be complete.
fn masked(plan: &str, dump: impl AsRef<[u8]>) -> String {
    let run = apply(plan, dump);
    assert_eq!(run.code, Some(0), "{}", run.err);
    run.out
}

/// The values of the first row in the first `INSERT`.
fn first_row(dump: &str) -> Vec<String> {
    let start = dump.find("VALUES (").expect("there is a row") + "VALUES (".len();
    let end = dump[start..].find(')').expect("the row ends") + start;
    dump[start..end].split(',').map(str::to_owned).collect()
}
