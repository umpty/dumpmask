//! Dumps a database with a marker in every kind of place, masks it, loads the
//! result and compares. Needs docker and the image in `DUMPMASK_IMAGE`.

use std::fmt::Write as _;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

const MARKER: &str = "qqmark";
/// The marker and other real values in other forms: hexadecimal, a number, a
/// date, a phone number, a bank account, an address.
const REAL: &[&str] = &[
    MARKER,
    "51514d41524b",
    "88776655",
    "887766",
    "1977-07-07",
    "12345678",
    "111222333",
    "0417164300",
    "81.2.69.142",
    "2a00:",
    "corp.nl",
    "cxftyxjr",
    "11:12:13",
    "`root`",
];

struct Server {
    container: String,
    client: &'static str,
    dump: &'static str,
}

fn docker(arguments: &[&str], input: &[u8]) -> Output {
    let mut child = Command::new("docker")
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("docker is installed");
    let mut stdin = child.stdin.take().expect("stdin is a pipe");
    let input = input.to_vec();
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let output = child.wait_with_output().expect("docker ends");
    _ = writer.join();
    output
}

impl Drop for Server {
    fn drop(&mut self) {
        docker(&["rm", "--force", "--volumes", &self.container], b"");
    }
}

impl Server {
    fn start(image: &str) -> Self {
        let container = format!("dumpmask-real-{}", std::process::id());
        let is_mariadb = image.contains("mariadb");
        let mut arguments = vec![
            "run",
            "--detach",
            "--name",
            &container,
            "--cpus=3",
            "--memory=2g",
            "--env=MYSQL_ALLOW_EMPTY_PASSWORD=1",
            "--env=MARIADB_ALLOW_EMPTY_ROOT_PASSWORD=1",
            image,
            "--log-bin",
            "--server-id=1",
        ];
        if !is_mariadb {
            arguments.extend(["--gtid-mode=ON", "--enforce-gtid-consistency=ON"]);
        }
        let started = docker(&arguments, b"");
        let mut server = Self {
            container,
            client: "mysql",
            dump: "mysqldump",
        };
        assert!(started.status.success(), "{started:?}");
        if is_mariadb {
            server.client = "mariadb";
            server.dump = "mariadb-dump";
        }
        // The image starts a server without a network first, to set it up.
        let answers = || {
            let ask = ["-h127.0.0.1", "-e", "SELECT 1"];
            server.run(server.client, &ask, b"").status.success()
        };
        let tries = 300;
        for _ in 0..tries {
            if answers() {
                return server;
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        let logs = docker(&["logs", "--tail=20", &server.container], b"");
        panic!(
            "{image} does not answer: {}",
            String::from_utf8_lossy(&logs.stderr)
        );
    }

    fn run(&self, program: &str, arguments: &[&str], input: &[u8]) -> Output {
        // The clients sign in under the name of the user that runs them.
        let mut all = vec![
            "exec",
            "--interactive",
            "--user=root",
            &self.container,
            program,
        ];
        all.extend(arguments);
        docker(&all, input)
    }

    fn sql(&self, database: &str, script: &[u8]) -> String {
        let mut arguments = vec![
            "--default-character-set=utf8mb4",
            "--batch",
            "--skip-column-names",
        ];
        // An empty name makes the client of MySQL forget the next USE.
        arguments.extend(Some(database).filter(|name| !name.is_empty()));
        let output = self.run(self.client, &arguments, script);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    fn dump(&self, options: &[&str]) -> Vec<u8> {
        let output = self.run(self.dump, options, b"");
        let complaint = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{options:?}: {complaint}");
        output.stdout
    }
}

fn dumpmask(arguments: &[&str], input: &[u8]) -> (Vec<u8>, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_dumpmask"))
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the program starts");
    let mut stdin = child.stdin.take().expect("stdin is a pipe");
    let input = input.to_vec();
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let output = child.wait_with_output().expect("the program ends");
    _ = writer.join();
    let messages = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success(), "{arguments:?}: {messages}");
    (output.stdout, messages)
}

fn plan_file(plan: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("real-{}.toml", std::process::id()));
    std::fs::write(&path, plan).expect("the plan can be written");
    path
}

fn apply(plan: &str, dump: &[u8]) -> (Vec<u8>, String) {
    let path = plan_file(plan);
    dumpmask(&["apply", path.to_str().expect("the path is UTF-8")], dump)
}

/// The same plan with everything copied.
fn keeping_all(plan: &str) -> String {
    let keep = "\"keep email phone iban card json php binary\"";
    let mut out = String::new();
    let mut is_path = false;
    for line in plan.lines() {
        if let Some(rest) = line.strip_prefix("[tables.") {
            // JSON by path is written again, so the column is kept as a whole.
            let header = rest.split(" # ").next().unwrap_or(rest);
            let dots = header.split('"').step_by(2).collect::<String>();
            is_path = dots.contains('.');
            if is_path {
                let column = header.trim_end_matches(']').rsplit('.').next();
                let place = out.trim_end().len();
                out.truncate(place);
                _ = write!(out, "\n{} = {keep}\n", column.unwrap_or_default());
                continue;
            }
        }
        if is_path {
            continue;
        }
        match line.split_once(" = ") {
            Some(("version", _)) | None => out.push_str(line),
            Some((_, value)) if value.starts_with("\"computed\"") => out.push_str(line),
            Some((key @ ("comments" | "definers" | "server"), _)) => {
                _ = write!(out, "{key} = \"keep\"");
            }
            Some((key, _)) => _ = write!(out, "{key} = {keep}"),
        }
        out.push('\n');
    }
    out
}

fn first_difference(one: &[u8], other: &[u8]) -> String {
    let at = one
        .iter()
        .zip(other)
        .position(|(one, other)| one != other)
        .unwrap_or(one.len().min(other.len()));
    let part = |bytes: &[u8]| {
        let start = at.saturating_sub(60);
        String::from_utf8_lossy(&bytes[start..bytes.len().min(at + 60)]).into_owned()
    };
    format!("{:?}\n{:?}", part(one), part(other))
}

/// Questions whose answer masking may not change.
const RELATIONS: &str = "
SELECT COUNT(*) FROM users;
SELECT COUNT(*) FROM orders;
SELECT COUNT(*) FROM `odd ``name```;
SELECT COUNT(*) FROM parts;
SELECT COUNT(*) FROM orders o JOIN users u ON u.id = o.user_id;
SELECT COUNT(*) FROM orders o JOIN users u ON u.email = o.user_mail AND u.id = o.user_id;
SELECT COUNT(*) FROM orders o JOIN users u ON u.id = o.friend_id;
SELECT COUNT(*) FROM orders o JOIN orders p ON p.id = o.parent_id;
SELECT COUNT(DISTINCT email), COUNT(DISTINCT bsn), COUNT(DISTINCT token_key), COUNT(DISTINCT full_name) FROM users;
SELECT COUNT(DISTINCT code), COUNT(DISTINCT user_id, day), COUNT(note) FROM orders;
SELECT COUNT(DISTINCT `c,d)` COLLATE utf8mb4_bin) FROM `odd ``name```;
SELECT SUM(JSON_VALID(prefs)), SUM(name_length = CHAR_LENGTH(full_name)) FROM users;
";

/// Ways to make a dump, each with other forms of the same statements.
const VARIANTS: &[&str] = &[
    "",
    "--complete-insert --hex-blob",
    "--skip-extended-insert --skip-comments",
    "--skip-opt --create-options --skip-quote-names",
    "--compact",
    "--default-character-set=latin1 --skip-tz-utc",
    "--no-tablespaces --single-transaction --flush-logs",
    "--replace --add-drop-trigger --order-by-primary",
    "--insert-ignore --skip-add-locks --disable-keys",
    "--no-tablespaces --all-databases",
    // Servers refuse their own triggers and events in this form.
    "--compatible=ansi --skip-triggers",
];
const FOR_MARIADB: &[&str] = &["--master-data=1 --gtid --system=all"];
const FOR_MYSQL: &[&str] = &["--source-data=1 --column-statistics"];

#[test]
#[ignore = "needs docker, see make real"]
fn nothing_real_comes_through_and_every_relation_holds() {
    let image = std::env::var("DUMPMASK_IMAGE").expect("DUMPMASK_IMAGE names an image");
    let server = Server::start(&image);
    let is_mariadb = image.contains("mariadb");
    server.sql("", include_bytes!("shop.sql"));
    let (own, more): (&[u8], _) = if is_mariadb {
        (include_bytes!("mariadb.sql"), FOR_MARIADB)
    } else {
        (include_bytes!("mysql.sql"), FOR_MYSQL)
    };
    server.sql("", own);
    let truth = server.sql("shop", RELATIONS.as_bytes());
    for variant in VARIANTS.iter().chain(more) {
        try_variant(&server, variant, &truth);
    }
    try_kept_code(&server);
}

fn try_variant(server: &Server, variant: &str, truth: &str) {
    println!("{variant}");
    let is_quoted = !variant.contains("--skip-quote-names");
    let has_all = variant.contains("--all-databases");
    let mut options: Vec<&str> = variant.split_whitespace().collect();
    if !variant.contains("--skip-triggers") {
        options.extend(["--routines", "--events", "--triggers"]);
    }
    if !has_all {
        options.push("shop");
    }
    if !is_quoted {
        // Names that only work in quotes cannot be dumped without them.
        options.extend(["users", "orders", "parts", "nothing_in_it"]);
    }
    // The result of the variant before this one would be masked a second time,
    // and an invented date can then become the real one.
    server.sql("", b"DROP DATABASE IF EXISTS masked");
    let dump = server.dump(&options);
    let (plan, _) = dumpmask(&["plan", "--mask-undecided"], &dump);
    let plan = String::from_utf8(plan).expect("the plan is UTF-8");
    // Nothing but its owner can tell to whom a friend refers.
    let target = if has_all { "shop.users.id" } else { "users.id" };
    let follow = format!("friend_id = \"follow {target}\"");
    let plan = plan.replace("friend_id = \"number\"", &follow);
    assert!(plan.contains(&follow), "{plan}");
    assert!(!plan.to_lowercase().contains(MARKER), "{variant}: {plan}");

    let (safe, messages) = apply(&plan, &dump);
    let text = String::from_utf8_lossy(&safe).to_lowercase();
    for real in REAL {
        let found = text.lines().find(|line| line.contains(real));
        assert!(found.is_none(), "{variant}: {real} in {found:?}");
    }
    assert!(messages.contains("copied as it is: "), "{messages}");
    assert!(!messages.to_lowercase().contains(MARKER), "{messages}");

    server.sql("", b"CREATE DATABASE masked");
    // A compact dump leaves out what lets its tables come in any order.
    let mut script = b"SET FOREIGN_KEY_CHECKS=0;\n".to_vec();
    if has_all {
        let renamed = String::from_utf8_lossy(&safe).replace("`shop`", "`masked`");
        script.extend_from_slice(renamed.as_bytes());
    } else {
        script.extend_from_slice(&safe);
    }
    server.sql("masked", &script);
    if is_quoted {
        let answers = server.sql("masked", RELATIONS.as_bytes());
        assert_eq!(answers, truth, "{variant}");
    }
    if !plan.contains("\"*\" = ") {
        let (copy, _) = apply(&keeping_all(&plan), &dump);
        assert!(
            copy == dump,
            "{variant}: {}",
            first_difference(&dump, &copy)
        );
    }
}

/// Views, triggers and routines are kept, the data is not.
fn try_kept_code(server: &Server) {
    let options = [
        "--routines",
        "--events",
        "--triggers",
        "--databases",
        "shop",
    ];
    let dump = server.dump(&options);
    let (plan, _) = dumpmask(&["plan"], &dump);
    let plan = String::from_utf8(plan).expect("the plan is UTF-8");
    let plan: String = plan
        .lines()
        .map(|line| {
            let (_, reason) = line.split_once(" # ").unwrap_or_default();
            let decision = match reason.split([',', ' ']).next().unwrap_or_default() {
                "holds" => "keep email",
                "int" | "bigint" | "decimal" => "number",
                "char" | "varchar" | "binary" => "code",
                "date" => "date",
                "inet6" => "ip",
                "point" | "geometry" => "empty",
                _ => "null",
            };
            line.replace("DECIDE", decision) + "\n"
        })
        .collect();
    let (safe, _) = apply(&plan, &dump);
    let safe = String::from_utf8_lossy(&safe).replace("`shop`", "`masked`");
    assert!(!safe.contains("`root`"));
    server.sql("", b"DROP DATABASE masked");
    server.sql("", safe.as_bytes());
    let kept = server.sql(
        "masked",
        b"SELECT COUNT(*) FROM plain; SELECT mark FROM marked LIMIT 1; SELECT plain(1); CALL marked(); CALL slashes();",
    );
    assert_eq!(kept, "5\nQQMARK\n2\nQQMARK; it's\nQQMARK\\\\\n");
}
