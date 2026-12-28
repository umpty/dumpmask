//! Measures the budgets of `docs/brief.md` and fails when one is exceeded.
//!
//! Uses a dump of 1 GB in `target/budgets`, which is made on the first run.
#![forbid(unsafe_code)]

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

const BINARY: &str = env!("CARGO_BIN_EXE_dumpmask");
const STARTS: usize = 200;
const MAX_START: Duration = Duration::from_millis(50);
const BYTES: usize = 1_000_000_000;
const STATEMENT: usize = 1_000_000;
const MAX_RESIDENT_MB: f64 = 100.0;
/// The speed is measured on a smaller dump, so that it fits in three rounds.
const FEWER_BYTES: usize = 200_000_000;
const ROUNDS: usize = 3;
/// How much more processor time than the fixed job on the same dump. Machines
/// differ by a factor of two in speed, and by little in this.
const MOST_WORK: f64 = 1000.0;
/// Below this in megabytes a second something is wrong on any machine.
const LEAST_SPEED: f64 = 10.0;
/// The fixed job hashes pieces as short as values, because processors differ
/// most in how fast they hash long ones.
const VALUE: usize = 32;
const FIXED_JOB: &str = "fixed-job";

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().collect();
    if arguments.get(1).is_some_and(|word| word == FIXED_JOB) {
        return match fixed_job(&arguments[2]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        };
    }
    match measure() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) | Err(_) => ExitCode::FAILURE,
    }
}

/// Returns whether every budget is met.
#[expect(clippy::cast_precision_loss, reason = "a few digits are enough")]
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
    let dump = dump_of(&directory.join("users.sql"), BYTES)?;
    let plan = directory.join("plan.toml");
    let planned = timed(
        BINARY,
        &["plan", "--mask-undecided", &dump],
        File::create(&plan)?.into(),
    )?;
    let plan = plan.to_str().unwrap_or_default();
    let applied = timed(BINARY, &["apply", plan, &dump], Stdio::null())?;
    writeln!(
        out,
        "1 GB: plan {:.0} MB of memory, apply {:.0} MB and {:.0} seconds",
        planned.memory, applied.memory, applied.passed
    )?;

    let dump = dump_of(&directory.join("fewer.sql"), FEWER_BYTES)?;
    let own = std::env::current_exe()?;
    let own = own.to_str().unwrap_or_default();
    let (mut fixed, mut best) = (f64::MAX, f64::MAX);
    for _ in 0..ROUNDS {
        fixed = fixed.min(timed(own, &[FIXED_JOB, &dump], Stdio::null())?.worked);
        best = best.min(timed(BINARY, &["apply", plan, &dump], Stdio::null())?.worked);
    }
    let speed = FEWER_BYTES as f64 / 1e6 / best;
    let work = best / fixed;
    writeln!(
        out,
        "apply: {speed:.0} MB a second of processor time, {work:.1} times the work of the fixed job"
    )?;
    Ok(start < MAX_START
        && speed >= LEAST_SPEED
        && work <= MOST_WORK
        && applied.memory < MAX_RESIDENT_MB
        && planned.memory < MAX_RESIDENT_MB)
}

/// Work that never changes, on the same bytes: a hash and a search for quotes.
fn fixed_job(path: &str) -> io::Result<()> {
    let mut file = File::open(path)?;
    let mut chunk = vec![0; 1 << 18];
    let mut hasher = blake3::Hasher::new();
    let mut quotes = 0;
    loop {
        let count = file.read(&mut chunk)?;
        if count == 0 {
            break;
        }
        for value in chunk[..count].chunks(VALUE) {
            hasher.update(blake3::hash(value).as_bytes());
        }
        quotes += memchr::memchr_iter(b'\'', &chunk[..count]).count();
    }
    writeln!(io::stdout(), "{} {quotes}", hasher.finalize())
}

fn dump_of(path: &Path, bytes: usize) -> io::Result<String> {
    make_dump(path, bytes)?;
    Ok(path.to_str().unwrap_or_default().to_owned())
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

struct Measured {
    /// Seconds on the clock.
    passed: f64,
    /// Seconds of processor time.
    worked: f64,
    /// Megabytes.
    memory: f64,
}

/// Runs a program below the time command of the system.
fn timed(program: &str, arguments: &[&str], out: Stdio) -> io::Result<Measured> {
    let is_macos = cfg!(target_os = "macos");
    let mut all = vec![if is_macos { "-l" } else { "-v" }, program];
    all.extend(arguments);
    let start = Instant::now();
    let told = run("/usr/bin/time", &all, out)?;
    let passed = start.elapsed().as_secs_f64();
    let told = String::from_utf8_lossy(&told).into_owned();
    let number = |text: Option<&str>| text.and_then(|text| text.trim().parse::<f64>().ok());
    // macOS writes the number in front of its name, Linux behind it.
    let before = |name: &str| {
        let words: Vec<&str> = told.split_whitespace().collect();
        let place = words.iter().position(|word| *word == name)?;
        number(words.get(place.checked_sub(1)?).copied())
    };
    let behind = |name: &str| {
        let line = told.lines().find(|line| line.contains(name))?;
        number(line.rsplit(": ").next())
    };
    let (user, system, memory) = if is_macos {
        (
            before("user"),
            before("sys"),
            before("maximum").map(|bytes| bytes / 1e6),
        )
    } else {
        (
            behind("User time"),
            behind("System time"),
            behind("Maximum resident").map(|kilobytes| kilobytes / 1e3),
        )
    };
    let (Some(user), Some(system), Some(memory)) = (user, system, memory) else {
        return Err(io::Error::other("the time command says nothing"));
    };
    Ok(Measured {
        passed,
        worked: user + system,
        memory,
    })
}

fn make_dump(path: &Path, bytes: usize) -> io::Result<()> {
    let mut out = BufWriter::new(File::create(path)?);
    writeln!(
        out,
        "CREATE TABLE `users` (`id` int NOT NULL AUTO_INCREMENT, `email` varchar(80) NOT NULL, \
`full_name` varchar(60), `bsn` char(9), `born` date, `made` datetime, `points` int, \
`balance` decimal(10,2), `note` text, `prefs` json, `reference` varchar(60) COLLATE utf8mb4_bin, PRIMARY KEY (`id`), \
UNIQUE KEY `email` (`email`), UNIQUE KEY `reference` (`reference`));"
    )?;
    let (mut written, mut number) = (0, 0_u32);
    while written < bytes {
        let mut statement = String::from("INSERT INTO `users` VALUES ");
        while statement.len() < STATEMENT {
            number += 1;
            let (month, day) = (number % 12 + 1, number % 28 + 1);
            _ = write!(
                statement,
                "({number},'user{number}@corp{}.nl','Person {number} Lastname','{:09}',\
'19{:02}-{month:02}-{day:02}','2024-{month:02}-{day:02} 11:{:02}:13',{},{}.{:02},\
'lorem ipsum dolor {number} sit amet consectetur adipiscing elit sed do eiusmod tempor',\
'{{\\\"phone\\\":\\\"06{number:08}\\\",\\\"n\\\":{number}}}','order reference number {number:09}X'),",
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
