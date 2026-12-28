//! The command line: arguments in, output and exit code out.

use std::fmt::Display;
use std::fs::File;
use std::io::{self, BufWriter, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};

use crate::apply::apply;
use crate::error::Error;
use crate::output::Output;
use crate::plan::Plan;
use crate::secret::Key;
use crate::survey::{Undecided, survey};

const NAME: &str = "dumpmask";
const WRONG_USAGE: u8 = 2;
const FAILED: u8 = 1;
const BUFFER: usize = 1 << 20;
const LARGEST_PLAN: u64 = 64 << 20;
const SHORTEST_KEY: usize = 16;
const LONGEST_KEY: u64 = 1 << 16;

const HELP: &str = "\
Example:
  mariadb-dump shop > shop.sql
  dumpmask plan shop.sql > plan.toml
  dumpmask apply plan.toml shop.sql -o safe.sql

Exit codes:
  0    done
  1    stopped: something has no decision, is not known, or cannot be read or
       written, or a value that is kept looks like data of a person
  2    wrong usage
  130  stopped by Ctrl-C
  143  stopped by a termination signal";

const PLAN_HELP: &str = "\
Every column gets a decision, or DECIDE where the choice is yours. Behind it
stands what the values look like, in kinds and numbers and never as an example.

Decisions for a column:
  keep         copy the values. When some look like data of a person, apply
               stops. \"keep email\" allows it for one kind: email, phone, iban,
               card, json, php or binary
  follow a.b   the same as column b of table a, so that what the server calls
               equal stays equal, also with another accent
  computed     the server fills it in
  null, empty  no value, or an empty one that the type allows
  text         invented words, at least 15 letters and otherwise as long. In an
               ENUM or SET it renames the values and hides their order
  name, first-name, last-name, email, phone, iban, ip
               an invented one. email uses example.com, phone the unused country
               code 999, iban valid check digits
  number       another number with as many digits. A zero stays zero
  code         other letters for letters, other digits for digits, and other
               bytes in a binary column. The rest of the value stays
  number or same, code or same
               for a column with a few different values. With number and code no
               value stays what it is, so who knows that a column holds 1 and 2
               can tell that a 2 was a 1. Here a value can stay by chance, a zero
               can change, and nothing follows from what stands there
  date         a moment within a year of the real one, also for a number of
               seconds or milliseconds since 1970
  random       by chance for each row, so that rows with the same value differ:
               one from the list of an ENUM or SET, any bits, or 0 or 1 in a
               column with whole numbers

A table with \"*\" = \"empty\" loses its rows, one with \"*\" = \"drop\" is left out.
A column with JSON can have a table with a decision for each path. A view,
trigger, routine, event, library or check is \"keep\" or \"drop\".

Example:
  mariadb-dump shop | dumpmask plan > plan.toml";

const APPLY_HELP: &str = "\
The result appears when it is complete, also in a pipe: until then it stands in
a file of the system for temporary ones, which nobody else can open. A run that
stops writes nothing.

Example:
  mariadb-dump shop | dumpmask apply plan.toml --output safe.sql";

/// Turns a MySQL or MariaDB dump into one with invented data in which every
/// relation still holds
#[derive(Debug, Parser)]
#[command(name = NAME, version, after_help = HELP)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Write a plan with a proposal for every column
    #[command(after_help = PLAN_HELP)]
    Plan(PlanArguments),
    /// Write the dump again as the plan says
    #[command(after_help = APPLY_HELP)]
    Apply(ApplyArguments),
    /// Print the completion script for a shell
    Completions { shell: clap_complete::Shell },
    /// Print the manual page of the program or of one command
    Man { command: Option<Page> },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Page {
    Plan,
    Apply,
}

#[derive(Debug, Args)]
struct PlanArguments {
    /// The dump, or - for standard input
    #[arg(default_value = "-")]
    dump: PathBuf,
    /// Decide on everything that can be decided: mask the columns and leave out
    /// the code that you would have to look at. DECIDE stays at a generated
    /// column with text in its expression
    #[arg(long)]
    mask_undecided: bool,
    /// Write the plan to this new file instead of standard output
    #[arg(long, short, value_name = "FILE")]
    output: Option<PathBuf>,
}

#[derive(Debug, Args)]
struct ApplyArguments {
    /// The plan
    plan: PathBuf,
    /// The dump, or - for standard input
    #[arg(default_value = "-")]
    dump: PathBuf,
    /// Write the result to this new file instead of standard output. It
    /// appears when it is complete
    #[arg(long, short, value_name = "FILE")]
    output: Option<PathBuf>,
    /// Use the secret in this file, so that every run invents the same values.
    /// Who has the file can link the result to real people
    #[arg(long, value_name = "FILE")]
    key_file: Option<PathBuf>,
}

/// Runs the program with the arguments of the process.
pub fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => return explain(&error),
    };
    let result = match cli.command {
        Command::Plan(arguments) => run_plan(&arguments),
        Command::Apply(arguments) => run_apply(&arguments),
        Command::Completions { shell } => print(&completions(shell)),
        Command::Man { command } => manual(command).and_then(|page| print(&page)),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(Error::Write(error)) if error.kind() == io::ErrorKind::BrokenPipe => {
            // The reader decided that it has enough, and it says so itself.
            ExitCode::from(FAILED)
        }
        Err(error) => {
            complain(&error);
            ExitCode::from(FAILED)
        }
    }
}

/// Prints help and version to stdout, and wrong usage to stderr.
fn explain(error: &clap::Error) -> ExitCode {
    let message = error.to_string();
    if !error.use_stderr() {
        return match io::stdout().write_all(message.as_bytes()) {
            Err(error) if error.kind() != io::ErrorKind::BrokenPipe => ExitCode::from(FAILED),
            _ => ExitCode::SUCCESS,
        };
    }
    let mut stderr = io::stderr();
    _ = stderr.write_all(message.as_bytes());
    if !message.contains("Usage: ") {
        _ = writeln!(stderr, "\n{}", Cli::command().render_usage());
    }
    ExitCode::from(WRONG_USAGE)
}

/// Writes a message to stderr. There is nowhere to report a failure to do so.
fn complain(message: &impl Display) {
    let mut stderr = io::stderr().lock();
    for line in message.to_string().lines() {
        _ = writeln!(stderr, "{NAME}: {line}");
    }
}

fn print(content: &[u8]) -> Result<(), Error> {
    match io::stdout().write_all(content) {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => Err(Error::Write(error)),
        _ => Ok(()),
    }
}

fn completions(shell: clap_complete::Shell) -> Vec<u8> {
    let mut script = vec![];
    clap_complete::generate(shell, &mut Cli::command(), NAME, &mut script);
    script
}

fn manual(page: Option<Page>) -> Result<Vec<u8>, Error> {
    let mut program = Cli::command().disable_help_subcommand(true);
    program.build();
    let name = match page {
        None => None,
        Some(Page::Plan) => Some("plan"),
        Some(Page::Apply) => Some("apply"),
    };
    let command = match name.and_then(|name| program.find_subcommand(name)) {
        Some(command) => command.clone(),
        None => program,
    };
    let mut page = vec![];
    clap_mangen::Man::new(command)
        .render(&mut page)
        .map_err(Error::Write)?;
    Ok(page)
}

fn named<T>(result: io::Result<T>, path: &Path) -> Result<T, Error> {
    result.map_err(|error| {
        let path = crate::name::plain(&path.to_string_lossy());
        Error::Refused(format!("{path}: {error}"))
    })
}

fn open(path: &Path) -> Result<Box<dyn Read>, Error> {
    if path == Path::new("-") {
        if io::stdin().is_terminal() {
            return Err(Error::Refused(
                "give a dump, as a file or through a pipe".to_owned(),
            ));
        }
        return Ok(Box::new(io::stdin().lock()));
    }
    Ok(Box::new(named(File::open(path), path)?))
}

fn read_small(path: &Path, most: u64) -> Result<Vec<u8>, Error> {
    let mut content = vec![];
    let file = named(File::open(path), path)?;
    named(file.take(most + 1).read_to_end(&mut content), path)?;
    if content.len() as u64 > most {
        return named(Err(io::ErrorKind::FileTooLarge.into()), path);
    }
    Ok(content)
}

fn run_plan(arguments: &PlanArguments) -> Result<(), Error> {
    let output = Output::open(arguments.output.as_deref())?;
    let undecided = if arguments.mask_undecided {
        Undecided::Mask
    } else {
        Undecided::Ask
    };
    let survey = survey(open(&arguments.dump)?, undecided)?;
    let mut writer = output.writer();
    writer
        .write_all(survey.toml.as_bytes())
        .and_then(|()| writer.flush())
        .map_err(Error::Write)?;
    drop(writer);
    output.finish()?;
    if !survey.loose.is_empty() {
        complain(&format!(
            "named like a reference, but to which table? {}",
            survey.loose.join(", ")
        ));
    }
    if survey.undecided > 0 {
        complain(&format!(
            "{} to decide by hand, in {} columns: look for DECIDE in the plan, or make the plan again with --mask-undecided to let dumpmask decide on all of them",
            survey.undecided, survey.columns
        ));
    } else {
        complain(&"nothing left to decide by hand: read the plan before you apply it");
    }
    if !survey.alone.is_empty() {
        complain(&format!(
            "whole numbers masked on their own, so a join through one finds fewer rows: {}",
            survey.alone.join(", ")
        ));
    }
    Ok(())
}

fn run_apply(arguments: &ApplyArguments) -> Result<(), Error> {
    let text = read_small(&arguments.plan, LARGEST_PLAN)?;
    let text =
        String::from_utf8(text).map_err(|_| Error::Refused("the plan is not UTF-8".to_owned()))?;
    let plan = Plan::parse(text.trim_start_matches('\u{feff}')).map_err(Error::Refused)?;
    let undecided = plan.undecided();
    if !undecided.is_empty() {
        return Err(Error::Refused(format!(
            "{} without a decision: {}",
            undecided.len(),
            undecided.join(", ")
        )));
    }
    let key = match &arguments.key_file {
        None => Key::random()
            .map_err(|error| Error::Refused(format!("the system gives no random key: {error}")))?,
        Some(path) => {
            let secret = read_small(path, LONGEST_KEY)?;
            if secret.trim_ascii().len() < SHORTEST_KEY {
                return Err(Error::Refused(format!(
                    "the key file needs at least {SHORTEST_KEY} characters that nobody can guess"
                )));
            }
            complain(&"who has the key file can link the result to real people");
            Key::derived_from(&secret)
        }
    };
    let output = Output::open(arguments.output.as_deref())?;
    let writer = BufWriter::with_capacity(BUFFER, output.writer());
    let report = apply(open(&arguments.dump)?, &plan, &key, writer).map_err(unwritten)?;
    if !report.is_good() {
        return Err(unwritten(Error::Refused(report.problems().join("\n"))));
    }
    output.finish()?;
    _ = io::stderr().write_all(report.to_string().as_bytes());
    Ok(())
}

/// Says that there is no result, because a run that stops has none.
fn unwritten(error: Error) -> Error {
    match error {
        Error::Write(_) => error,
        error => Error::Refused(format!("{error}\nstopped, and nothing was written")),
    }
}
