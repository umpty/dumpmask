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
            "--cpus=2",
            "--memory=1500m",
            "--pids-limit=400",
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
            "--comments",
            "--batch",
            "--skip-column-names",
        ];
        // An empty name makes the client of MySQL forget the next USE.
        arguments.extend(Some(database).filter(|name| !name.is_empty()));
        let output = self.run(self.client, &arguments, script);
        if !output.status.success() {
            let complaint = String::from_utf8_lossy(&output.stderr).into_owned();
            let line = complaint
                .rsplit_once("at line ")
                .and_then(|(_, rest)| rest.split(':').next()?.parse().ok())
                .unwrap_or(usize::MAX);
            let kept = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("refused.sql");
            _ = std::fs::write(kept, script);
            let script = String::from_utf8_lossy(script);
            let table = script
                .lines()
                .take(line)
                .filter(|line| line.contains("CHARSET="));
            panic!("{:?}: {complaint}", table.last());
        }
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
    let (decisions, seen) = plan
        .split_once("[seen]")
        .expect("the plan says what it saw");
    let decisions = decisions.split("\n# How the server").next();
    for line in decisions.unwrap_or_default().lines() {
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
    out + "[seen]" + seen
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
SELECT COUNT(*) FROM countries;
SELECT COUNT(*) FROM years;
SELECT COUNT(*), COUNT(DISTINCT small) FROM logins;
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
    try_joins(&server);
    try_references(&server);
    try_hidden_text(&server, is_mariadb);
    try_collations(&server, is_mariadb);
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
    let plan = plan
        .replace("friend_id = \"number\"", &follow)
        .replace("friend_id = \"number or same\"", &follow);
    assert!(plan.contains(&follow), "{plan}");
    assert!(!plan.to_lowercase().contains(MARKER), "{variant}: {plan}");

    let (safe, messages) = apply(&plan, &dump);
    let text = String::from_utf8_lossy(&safe).to_lowercase();
    for real in REAL {
        let found = text.lines().find(|line| line.contains(real));
        assert!(found.is_none(), "{variant}: {real} in {found:?}");
    }
    // Some forms of a dump leave out which column counts.
    let has_counters = plan.contains("a counter of the server");
    assert_eq!(
        messages.contains("what refers to them, copied:"),
        has_counters,
        "{messages}"
    );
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
                "holds" | "can" => "keep email",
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

/// Names that people typed, with and without accents, in two character sets.
fn try_joins(server: &Server) {
    const QUESTIONS: &[u8] = b"SELECT COUNT(*) FROM users u JOIN orders o ON u.town = o.town;
SELECT COUNT(*) FROM users u JOIN orders o ON u.city = o.city;
SELECT COUNT(DISTINCT town), COUNT(DISTINCT city) FROM users;
SELECT COUNT(DISTINCT town), COUNT(DISTINCT city) FROM towns;";
    server.sql("", include_bytes!("joins.sql"));
    let truth = server.sql("joins", QUESTIONS);
    let dump = server.dump(&["joins"]);
    let (plan, _) = dumpmask(&["plan", "--mask-undecided"], &dump);
    let plan = String::from_utf8(plan).expect("the plan is UTF-8");
    assert_eq!(plan.matches("= \"follow ").count(), 4, "{plan}");
    for _ in 0..3 {
        let (safe, messages) = apply(&plan, &dump);
        assert!(!messages.contains("accent"), "{messages}");
        server.sql(
            "",
            b"DROP DATABASE IF EXISTS masked; CREATE DATABASE masked",
        );
        server.sql("masked", &safe);
        assert_eq!(server.sql("masked", QUESTIONS), truth, "{plan}");
    }
    server.sql("", b"DROP DATABASE joins");
}

/// Whole numbers that refer to a row, in every way that the plan lets a person
/// fill it in.
fn try_references(server: &Server) {
    const QUESTIONS: &[u8] = b"SELECT COUNT(*) FROM orders o JOIN orders_status s ON s.orders_status_id = o.orders_status;
SELECT COUNT(*) FROM emp e JOIN dept d ON d.dept_no = e.dept_no;
SELECT COUNT(*) FROM emp e JOIN dept d ON d.dept_no = e.works_in;
SELECT COUNT(*) FROM logs l JOIN users u ON u.id = l.created_by;
SELECT COUNT(*) FROM logs l JOIN logs p ON p.id = l.parent;
SELECT COUNT(*) FROM logs l JOIN users u ON u.id = l.user_ref;";
    server.sql("", include_bytes!("references.sql"));
    let truth = server.sql("refs", QUESTIONS);
    assert_eq!(
        truth.lines().collect::<Vec<_>>(),
        ["60", "4", "4", "4", "4", "4"]
    );
    let dump = server.dump(&["refs"]);
    let (plan, _) = dumpmask(&["plan"], &dump);
    let plan = String::from_utf8(plan).expect("the plan is UTF-8");
    for column in [
        "orders_status",
        "dept_no",
        "works_in",
        "created_by",
        "parent",
        "user_ref",
    ] {
        assert!(plan.contains(&format!("\n{column} = \"DECIDE\"")), "{plan}");
    }
    for takes_hints in [false, true] {
        let filled: Vec<String> = plan
            .lines()
            .map(|line| match line.split_once(" = \"DECIDE\"") {
                Some((name, rest)) => {
                    let hint = rest.split_once(", perhaps follow ");
                    match hint {
                        Some((_, target)) if takes_hints => {
                            let target = target.split(',').next().unwrap_or_default();
                            format!("{name} = \"follow {target}\"")
                        }
                        _ => format!("{name} = \"keep\""),
                    }
                }
                None => line.to_owned(),
            })
            .collect();
        let (safe, messages) = apply(&(filled.join("\n") + "\n"), &dump);
        server.sql(
            "",
            b"DROP DATABASE IF EXISTS masked; CREATE DATABASE masked",
        );
        server.sql("masked", &safe);
        assert_eq!(server.sql("masked", QUESTIONS), truth, "{messages}\n{plan}");
    }
    server.sql("", b"DROP DATABASE refs");
}

/// Text in code that is no text to this server, and in other places that only
/// some servers have. Each of these may be refused.
fn try_hidden_text(server: &Server, is_mariadb: bool) {
    const CODE: &[&str] = &[
        "CREATE PROCEDURE a() BEGIN SELECT 1 /*M!100000 QQMARK owes money */; END",
        "CREATE PROCEDURE b() BEGIN SELECT 1 /*!99999 QQMARK owes money */; END",
        "CREATE FUNCTION c(a INT) RETURNS INT DETERMINISTIC NO SQL LANGUAGE JAVASCRIPT AS $$\n// QQMARK's;; note\nreturn a $$",
        "CREATE LIBRARY d COMMENT 'QQMARK' LANGUAGE JAVASCRIPT AS $x$ // QQMARK\nexport function f(n) { return n } $x$",
        "CREATE FUNCTION e(a INT) RETURNS INT LANGUAGE JAVASCRIPT USING (d AS f) AS $$ return a // QQMARK $$",
        "CREATE SEQUENCE f COMMENT='QQMARK'",
        "ALTER DATABASE hidden COMMENT 'QQMARK'",
        "CREATE VIEW g AS SELECT a /*M!100000 QQMARK owes money */ FROM t",
        "CREATE VIEW l AS SELECT a /* QQMARK owes money */ + 1 FROM t",
        "CREATE VIEW h (`one`) AS SELECT b FROM t WITH CHECK OPTION",
        "CREATE EVENT i ON SCHEDULE EVERY 1 YEAR DO SELECT 1 /*M!100000 QQMARK */",
        "CREATE TRIGGER j BEFORE INSERT ON t FOR EACH ROW SET NEW.a = 1 /*M!100000 QQMARK */",
        "CREATE PACKAGE k COMMENT 'QQMARK' AS FUNCTION f RETURN INT; END",
    ];
    server.sql(
        "",
        b"CREATE DATABASE hidden; CREATE TABLE hidden.t (a INT, b INT)",
    );
    let mut count = 0;
    for code in CODE {
        let mode = if code.contains("PACKAGE") {
            "ORACLE"
        } else {
            ""
        };
        let script = format!("SET sql_mode='{mode}';\nDELIMITER //\n{code}//\n");
        let arguments = ["--default-character-set=utf8mb4", "--comments", "hidden"];
        let output = server.run(server.client, &arguments, script.as_bytes());
        count += usize::from(output.status.success());
    }
    println!("{count} of {} pieces of code", CODE.len());
    assert!(count >= 4);
    let mut options = vec!["--routines", "--events", "--triggers"];
    options.extend(["--databases", "hidden"]);
    let dump = server.dump(&options);
    assert!(String::from_utf8_lossy(&dump).contains("QQMARK"));
    assert_eq!(
        is_mariadb,
        String::from_utf8_lossy(&dump).contains("CREATE SEQUENCE")
    );
    let (plan, _) = dumpmask(&["plan", "--mask-undecided"], &dump);
    let plan = String::from_utf8(plan).expect("the plan is UTF-8");
    assert!(!plan.contains("QQMARK"), "{plan}");
    let (safe, _) = apply(&plan, &dump);
    let safe = String::from_utf8_lossy(&safe).into_owned();
    let line = safe.lines().find(|line| line.contains("QQMARK"));
    assert_eq!(line, None, "{plan}");
    server.sql("", b"DROP DATABASE hidden");
    server.sql("", safe.as_bytes());
    // Kept on purpose, all of it loads again.
    let kept = plan
        .replace("= \"drop\" # ", "= \"keep\" # ")
        .replace("server = \"keep\"", "server = \"drop\"");
    let (safe, messages) = apply(&kept, &dump);
    assert!(messages.starts_with("LOOK AT THIS"), "{messages}");
    server.sql("", b"DROP DATABASE hidden");
    server.sql("", &safe);
    server.sql("", b"DROP DATABASE hidden");
}

/// The collations that nearly everybody uses, by the end of their names.
const COMMON: &[&str] = &[
    "_bin",
    "_general_ci",
    "_unicode_ci",
    "_unicode_520_ci",
    "utf8mb4_0900_ai_ci",
    "utf8mb4_0900_as_ci",
    "utf8mb4_0900_as_cs",
    "_uca1400_ai_ci",
    "_uca1400_nopad_ai_ci",
    "latin1_swedish_ci",
];

/// Numbers that look random and are the same in every run.
struct Numbers(u64);

impl Numbers {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).expect("31 bits fit") % limit
    }

    fn word(&mut self, letters: &[char], longest: usize) -> String {
        let length = 1 + self.below(longest);
        let mut word: String = (0..length)
            .map(|_| letters[self.below(letters.len())])
            .collect();
        if self.below(8) == 0 {
            word.pop();
            word.push(' ');
        }
        word
    }
}

/// Lets the server say which values are different, for each collation that it
/// has, and expects that it says the same about the invented ones.
fn try_collations(server: &Server, is_mariadb: bool) {
    let question: &[u8] = if is_mariadb {
        // Older servers know one name only, and newer ones a short one as well.
        b"SELECT DISTINCT IF(collation_name LIKE CONCAT(character_set_name, '%'), collation_name, CONCAT(character_set_name, '_', collation_name)), character_set_name FROM information_schema.collation_character_set_applicability ORDER BY 1"
    } else {
        b"SELECT collation_name, character_set_name FROM information_schema.collations ORDER BY 1"
    };
    let answer = server.sql("", question);
    let collations: Vec<(&str, &str)> = answer
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(_, charset)| *charset != "binary")
        .collect();
    assert!(collations.len() > 100, "{answer}");
    // The character sets of Unicode have the same collations each.
    let wants_all = std::env::var_os("DUMPMASK_ALL_COLLATIONS").is_some();
    let is_wanted = |charset: &str| {
        wants_all
            || !(charset.starts_with("utf8mb3")
                || charset.starts_with("utf16")
                || charset.starts_with("utf32")
                || charset.starts_with("ucs2"))
    };
    let collations: Vec<(&str, &str)> = collations
        .into_iter()
        .filter(|(_, charset)| is_wanted(charset))
        .collect();
    // A server with thousands of tables at once asks more than a test should.
    for (part, collations) in collations.chunks(100).enumerate() {
        try_some_collations(server, collations, Numbers(part as u64));
    }
}

/// Many short words, and every letter as a capital and as a small one.
fn short_words(script: &mut String, numbers: &mut Numbers) {
    let letters: Vec<char> = ('a'..='z').chain('A'..='Z').collect();
    for _ in 0..200 {
        let word = numbers.word(&letters, 2);
        _ = write!(script, ",('{word}','{word}')");
    }
    let others = "ĀĄČĎĘĞĢİĶŁŃŇŐŒŔŖŘŚŞŠŤŮŰŸŹŻŽΑΒΓΔΣΩЁЂЃІЇЎАБВГЙЯ";
    for letter in ('À'..='Þ').chain(others.chars()) {
        let small = letter.to_lowercase();
        _ = write!(script, ",('{letter}','{letter}'),('{small}','{small}')");
    }
}

fn place_of_words(table: &str) -> Option<usize> {
    table.strip_prefix('s')?.parse().ok()
}

/// Lets the login in each table with other spellings follow the one with the same
/// collation. Those with every letter follow one with quite another collation,
/// and no unique key may break.
fn follow_by_collation(plan: &str) -> String {
    let mut table = "";
    let mut out = String::new();
    for line in plan.lines() {
        if let Some(name) = line.strip_prefix("[tables.") {
            table = name.trim_end_matches(']');
        }
        if !line.starts_with("login = ") {
            out.push_str(line);
        } else if let Some(place) = table.strip_prefix('r') {
            _ = write!(out, "login = \"follow t{place}.login\"");
        } else if let Some(place @ 50..) = place_of_words(table) {
            _ = write!(out, "login = \"follow s{}.login\"", place - 50);
        } else {
            out.push_str("login = \"text\"");
        }
        out.push('\n');
    }
    out
}

fn try_some_collations(server: &Server, collations: &[(&str, &str)], mut numbers: Numbers) {
    let ascii: Vec<char> = ('a'..='z')
        .chain('A'..='Z')
        .chain("0123-_".chars())
        .collect();
    let more = "éèêëÉàáâäåÅæøØöÖüÜßñÑçČčšžŁłıİığşœÿĳđþ張王李孫周αβΑΒбвгБВГйЙиё渋谷가나あア🦆";
    let many: Vec<char> = ("aeiouyncszAEIOU".chars()).chain(more.chars()).collect();
    let mut script = String::from(
        "DROP DATABASE IF EXISTS words; CREATE DATABASE words CHARACTER SET utf8mb4; USE words;\n\
SET SQL_MODE='';\n",
    );
    let mut counts = String::new();
    for (place, (collation, charset)) in collations.iter().enumerate() {
        let letters = if charset.starts_with("utf8mb") {
            &many
        } else {
            &ascii
        };
        _ = write!(
            script,
            "CREATE TABLE t{place} (id INT, short VARCHAR(9), login VARCHAR(60), mail VARCHAR(80), \
one CHAR(1), UNIQUE KEY a (short), UNIQUE KEY b (login), UNIQUE KEY c (mail), UNIQUE KEY d (one)) \
DEFAULT CHARACTER SET {charset} COLLATE {collation};\n\
INSERT IGNORE INTO t{place} VALUES "
        );
        for row in 0..60 {
            let from = if row % 2 == 0 { &ascii } else { letters };
            let separator = if row == 0 { "" } else { "," };
            _ = write!(
                script,
                "{separator}({row},'{}','{}','{}@x.nl',{})",
                numbers.word(from, 4),
                numbers.word(from, 3),
                numbers.word(from, 3).trim_end(),
                ascii
                    .get(row)
                    .map_or("NULL".to_owned(), |letter| format!("'{letter}'")),
            );
        }
        _ = write!(
            script,
            ";\nCREATE TABLE s{place} (short VARCHAR(9), login VARCHAR(60), \
UNIQUE KEY a (short), UNIQUE KEY b (login)) \
DEFAULT CHARACTER SET {charset} COLLATE {collation};\n\
INSERT IGNORE INTO s{place} VALUES ('0','0')"
        );
        short_words(&mut script, &mut numbers);
        // The same words, written in other ways.
        _ = write!(
            script,
            ";\nCREATE TABLE r{place} (login VARCHAR(60), mail VARCHAR(80)) \
DEFAULT CHARACTER SET {charset} COLLATE {collation};\n\
INSERT INTO r{place} SELECT login, mail FROM t{place};\n\
INSERT INTO r{place} SELECT UPPER(login), UPPER(mail) FROM t{place} WHERE id % 2 = 0;\n\
INSERT INTO r{place} SELECT LOWER(login), LOWER(mail) FROM t{place} WHERE id % 2 = 0;\n"
        );
        _ = writeln!(
            counts,
            "SELECT '{collation}', (SELECT COUNT(*) FROM t{place}), \
(SELECT COUNT(*) FROM t{place} t JOIN r{place} r ON t.login = r.login), \
(SELECT COUNT(*) FROM t{place} t JOIN r{place} r ON t.mail = r.mail);"
        );
    }
    server.sql("", script.as_bytes());
    let truth = server.sql("words", counts.as_bytes());
    let dump = server.dump(&["words"]);
    let (plan, _) = dumpmask(&["plan", "--mask-undecided"], &dump);
    let plan = String::from_utf8(plan).expect("the plan is UTF-8");
    let plan = follow_by_collation(&plan);
    for _ in 0..2 {
        let (safe, _) = apply(&plan, &dump);
        // Without checks MariaDB does not say which key it is about.
        let safe = String::from_utf8_lossy(&safe).replace("UNIQUE_CHECKS=0", "UNIQUE_CHECKS=1");
        server.sql(
            "",
            b"DROP DATABASE IF EXISTS masked; CREATE DATABASE masked",
        );
        server.sql("masked", safe.as_bytes());
        let answers = server.sql("masked", counts.as_bytes());
        let differ: Vec<(&str, &str)> = truth
            .lines()
            .zip(answers.lines())
            .filter(|(real, invented)| real != invented)
            .collect();
        // In a few languages two spellings that are equal become two values. That
        // breaks no key, and does not happen in the collations that most use.
        let is_common = |line: &str| {
            let name = line.split('\t').next().unwrap_or_default();
            COMMON.iter().any(|end| name.ends_with(end))
        };
        assert!(
            !differ.iter().any(|(real, _)| is_common(real)),
            "{differ:?}"
        );
        let is_rare = |line: &str| line.split('\t').any(|name| name.ends_with("_ai_cs"));
        let others = differ.iter().filter(|(real, _)| !is_rare(real));
        assert!(others.count() <= 3, "{differ:?}");
        assert_eq!(truth.lines().count(), collations.len());
    }
    server.sql("", b"DROP DATABASE words; DROP DATABASE masked");
}
