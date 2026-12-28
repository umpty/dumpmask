use super::{command, run};

#[test]
fn explains_itself() {
    for arguments in [
        &["--help"][..],
        &["-h"],
        &["plan", "--help"],
        &["apply", "--help"],
        &["help", "plan"],
        &["man"],
        &["man", "plan"],
        &["man", "apply"],
        &["completions", "bash"],
    ] {
        let run = run(arguments, b"");
        assert_eq!((run.code, run.err.as_str()), (Some(0), ""), "{arguments:?}");
        assert!(run.out.contains("dumpmask"));
    }
    let version = run(&["--version"], b"");
    assert_eq!(
        version.out,
        concat!("dumpmask ", env!("CARGO_PKG_VERSION"), "\n")
    );
}

#[test]
fn refuses_wrong_usage() {
    for arguments in [
        &[][..],
        &["nothing"],
        &["plan", "a", "b"],
        &["plan", "--nope"],
        &["apply"],
        &["completions", "nope"],
    ] {
        let run = run(arguments, b"");
        assert_eq!((run.code, run.out.as_str()), (Some(2), ""), "{arguments:?}");
        assert!(run.err.contains("Usage: "), "{}", run.err);
    }
}

#[test]
fn stops_quietly_when_nobody_reads_on() {
    let mut child = command(&["plan"]).spawn().unwrap();
    drop(child.stdout.take());
    let mut stdin = child.stdin.take().unwrap();
    std::io::Write::write_all(&mut stdin, b"CREATE TABLE t (a INT);\n").unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
}

#[test]
#[cfg(unix)]
fn leaves_no_unfinished_file_after_a_signal() {
    use std::os::unix::process::ExitStatusExt;

    use super::Place;

    let place = Place::new();
    let plan = place.file("plan.toml", b"version = 1\n[tables.t]\na = \"number\"\n");
    let output = place.path("safe.sql");
    let mut child = command(&["apply", &plan, "-", "-o", output.to_str().unwrap()])
        .spawn()
        .unwrap();
    // Waiting closes the input, and an input that ends is another way to stop.
    let input = child.stdin.take();
    while place.names().len() < 2 {
        std::thread::yield_now();
    }
    let kill = std::process::Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(kill.success());
    let status = child.wait().unwrap();
    drop(input);
    assert_eq!((status.code(), status.signal()), (Some(143), None));
    assert_eq!(place.names(), ["plan.toml"]);
}

#[test]
#[cfg(windows)]
fn leaves_no_unfinished_file_after_ctrl_c() {
    use std::os::windows::process::CommandExt;

    use super::Place;

    const NEW_PROCESS_GROUP: u32 = 0x200;
    let place = Place::new();
    let plan = place.file("plan.toml", b"version = 1\n[tables.t]\na = \"number\"\n");
    let output = place.path("safe.sql");
    let mut child = command(&["apply", &plan, "-", "-o", output.to_str().unwrap()])
        .creation_flags(NEW_PROCESS_GROUP)
        .spawn()
        .unwrap();
    let input = child.stdin.take();
    while place.names().len() < 2 {
        std::thread::yield_now();
    }
    let script = format!(
        "import os, signal; os.kill({}, signal.CTRL_BREAK_EVENT)",
        child.id()
    );
    let sent = std::process::Command::new("python")
        .args(["-c", &script])
        .status()
        .unwrap();
    assert!(sent.success());
    let status = child.wait().unwrap();
    drop(input);
    assert_eq!(status.code(), Some(130));
    assert_eq!(place.names(), ["plan.toml"]);
}
