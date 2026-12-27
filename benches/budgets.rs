//! Measures the budgets of `docs/brief.md` and fails when one is exceeded.
//!
//! Uses a dump of 1 GB in `target/budgets`, which is made on the first run.
#![forbid(unsafe_code)]

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

const BINARY: &str = env!("CARGO_BIN_EXE_dumpmask");
const STARTS: usize = 200;
const MAX_START: Duration = Duration::from_millis(50);
const BYTES: usize = 1_000_000_000;
const STATEMENT: usize = 1_000_000;
const LEAST_SPEED: f64 = 50.0;
const MAX_RESIDENT_MB: f64 = 100.0;

fn main() -> ExitCode {
    match measure() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) | Err(_) => ExitCode::FAILURE,
    }
}

/// Returns whether every budget is met.
fn measure() -> io::Result<bool> {
    let mut out = io::stdout().lock();
    let mut starts = vec![];
    for _ in 0..STARTS {
        let start = Instant::now();
        run(BINARY, &["--version"], Stdio::null())?;
        starts.push(start.elapsed());
    }
    starts.sort();
    let start = starts[STARTS * 99 / 100];
    writeln!(out, "start, 99th percentile: {start:?}")?;

    let directory = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("budgets");
    fs::create_dir_all(&directory)?;
    let dump = directory.join("users.sql");
    if !dump.exists() {
        make_dump(&dump)?;
    }
    let dump = dump.to_str().unwrap_or_default();
    let plan = directory.join("plan.toml");
    let (planned, planned_mb) = timed(
        &["plan", "--mask-undecided", dump],
        File::create(&plan)?.into(),
    )?;
    writeln!(
        out,
        "plan: {planned:.0} MB a second, {planned_mb:.0} MB of memory"
    )?;
    let plan = plan.to_str().unwrap_or_default();
    let (applied, applied_mb) = timed(&["apply", plan, dump], Stdio::null())?;
    writeln!(
        out,
        "apply: {applied:.0} MB a second, {applied_mb:.0} MB of memory"
    )?;
    Ok(start < MAX_START
        && applied >= LEAST_SPEED
        && applied_mb < MAX_RESIDENT_MB
        && planned_mb < MAX_RESIDENT_MB)
}

fn run(program: &str, arguments: &[&str], out: Stdio) -> io::Result<Vec<u8>> {
    let output = Command::new(program)
        .args(arguments)
        .stdout(out)
        .stderr(Stdio::piped())
        .spawn()?
        .wait_with_output()?;
    if output.status.success() {
        Ok(output.stderr)
    } else {
        Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ))
    }
}

/// The speed in megabytes a second, and the memory in megabytes that the time
/// command of the system tells.
#[expect(clippy::cast_precision_loss, reason = "a few digits are enough")]
fn timed(arguments: &[&str], out: Stdio) -> io::Result<(f64, f64)> {
    let is_macos = cfg!(target_os = "macos");
    let mut all = vec![if is_macos { "-l" } else { "-v" }, BINARY];
    all.extend(arguments);
    let start = Instant::now();
    let told = run("/usr/bin/time", &all, out)?;
    let seconds = start.elapsed().as_secs_f64();
    let told = String::from_utf8_lossy(&told).into_owned();
    let line = told.lines().find(|line| line.contains("aximum resident"));
    let digits: String = line
        .unwrap_or_default()
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    let unit = if is_macos { 1e6 } else { 1e3 };
    let memory = digits.parse::<f64>().unwrap_or(f64::MAX) / unit;
    Ok((BYTES as f64 / 1e6 / seconds, memory))
}

fn make_dump(path: &Path) -> io::Result<()> {
    let mut out = BufWriter::new(File::create(path)?);
    writeln!(
        out,
        "CREATE TABLE `users` (`id` int NOT NULL AUTO_INCREMENT, `email` varchar(80) NOT NULL, \
`full_name` varchar(60), `bsn` char(9), `born` date, `made` datetime, `points` int, \
`balance` decimal(10,2), `note` text, `prefs` json, PRIMARY KEY (`id`), \
UNIQUE KEY `email` (`email`));"
    )?;
    let (mut written, mut number) = (0, 0_u32);
    while written < BYTES {
        let mut statement = String::from("INSERT INTO `users` VALUES ");
        while statement.len() < STATEMENT {
            number += 1;
            let (month, day) = (number % 12 + 1, number % 28 + 1);
            _ = write!(
                statement,
                "({number},'user{number}@corp{}.nl','Person {number} Lastname','{:09}',\
'19{:02}-{month:02}-{day:02}','2024-{month:02}-{day:02} 11:{:02}:13',{},{}.{:02},\
'lorem ipsum dolor {number} sit amet consectetur adipiscing elit sed do eiusmod tempor',\
'{{\\\"phone\\\":\\\"06{number:08}\\\",\\\"n\\\":{number}}}'),",
                number % 97,
                number.wrapping_mul(7919) % 1_000_000_000,
                number % 70 + 30,
                number % 60,
                number % 99_991,
                number % 9973,
                number % 100,
            );
        }
        statement.pop();
        statement += ";\n";
        written += statement.len();
        out.write_all(statement.as_bytes())?;
    }
    out.flush()
}
