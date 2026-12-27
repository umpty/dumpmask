use super::{DUMPS, Place, apply, run};

const TABLE: &str = "CREATE TABLE t (a VARCHAR(60), b INT NOT NULL);\n";

/// Checks that a run stops and says why, without a value from the dump.
fn refuses(plan: &str, dump: &str, reason: &str) {
    let run = apply(plan, dump);
    assert_eq!(run.code, Some(1), "{plan}\n{dump}\n{}", run.err);
    assert!(run.err.contains(reason), "{reason} not in {}", run.err);
    assert!(
        !run.err.contains("Jansen") && !run.out.contains("Jansen"),
        "{}",
        run.err
    );
}

#[test]
fn refuses_what_has_no_decision() {
    let undecided = "[code]\n\"view v\" = \"DECIDE\"\n[tables.t]\na = \"DECIDE\"\nb = \"keep\"\n";
    refuses(undecided, TABLE, "2 without a decision: t.a, view v");
    refuses(
        "[tables.t]\na = \"text\"\n",
        TABLE,
        "t.b is not in the plan",
    );
    refuses("", TABLE, "t.a is not in the plan");
    let plan = "[tables.t]\na = \"text\"\nb = \"number\"\n";
    for (more, title) in [
        ("CREATE VIEW v AS SELECT 'Jansen';", "view v"),
        ("CREATE PROCEDURE p() SELECT 1 /* Jansen */;", "procedure p"),
        ("CREATE TABLE c (CHECK (1 > 0));", "check c."),
        ("CREATE TABLE c (a INT, KEY k ((a = 'Jansen')));", "key c.k"),
        (
            "CREATE TABLE c (a INT) CONNECTION='mysql://Jansen@x/y';",
            "options c",
        ),
        (
            "CREATE TABLE c (a INT) PARTITION BY LIST (a) (PARTITION p VALUES IN (12345));",
            "partitions c",
        ),
        (
            "CREATE TABLE c (a INT DEFAULT (length('Jansen')));",
            "default c.a",
        ),
    ] {
        refuses(
            plan,
            &format!("{TABLE}{more}\n"),
            &format!("no decision for {title}"),
        );
    }
}

#[test]
fn refuses_a_kept_column_with_data_of_a_person() {
    for (value, word) in [
        ("'write to j@jansen-corp.nl'", "email"),
        ("'+31612345678'", "phone"),
        ("'NL91ABNA0417164300'", "iban"),
        ("'{\\\"name\\\": \\\"Jansen\\\"}'", "json"),
        ("'a:1:{i:0;s:6:\\\"Jansen\\\";}'", "php"),
        ("'eyJuYW1lIjoiSmFuc2VuIn0='", "json"),
        ("_binary 'a\\0b\\\\\\xFF'", "binary"),
    ] {
        let dump = format!("{TABLE}INSERT INTO t VALUES ({value},1);\n");
        let reason = format!("write \"keep {word}\"");
        let plan = "[tables.t]\na = \"keep\"\nb = \"keep\"\n";
        let run = apply(plan, &dump);
        assert_eq!(run.code, Some(1), "{value}: {}", run.err);
        assert!(
            run.err.contains(&reason) && !run.err.contains("ansen"),
            "{}",
            run.err
        );
        let accepted = plan.replacen("keep", &format!("keep {word}"), 1);
        assert_eq!(apply(&accepted, &dump).code, Some(0), "{value}");
    }
    let cards = "('4111111111111111',1),".repeat(5);
    let dump = format!(
        "{TABLE}INSERT INTO t VALUES {};\n",
        cards.trim_end_matches(',')
    );
    let plan = "[tables.t]\na = \"keep\"\nb = \"keep\"\n";
    refuses(plan, &dump, "card numbers");
    refuses(plan, &dump, "written already, with these values: remove it");
    let place = Place::new();
    let plan = place.file(
        "plan.toml",
        b"version = 1\n[tables.t]\na = \"keep\"\nb = \"keep\"\n",
    );
    let output = place.path("safe.sql");
    let run = run(
        &["apply", &plan, "-o", output.to_str().unwrap()],
        dump.as_bytes(),
    );
    assert_eq!(run.code, Some(1));
    assert_eq!(place.names(), ["plan.toml"]);
    assert!(!run.err.contains("written already"), "{}", run.err);
}

#[test]
fn looks_into_kept_code_defaults_and_lists() {
    let plan = "[code]\n\"view v\" = \"keep\"\n[tables.t]\na = \"keep\"\nm = \"keep\"\n";
    for dump in [
        "CREATE TABLE t (a INT);\nCREATE VIEW v AS SELECT 'j@jansen-corp.nl';\n",
        "CREATE TABLE t (a INT);\nCREATE VIEW v AS SELECT 1 /* j@jansen-corp.nl */;\n",
        "CREATE TABLE t (a VARCHAR(30) DEFAULT 'j@jansen-corp.nl');\n",
        "CREATE TABLE t (m ENUM('j@jansen-corp.nl'));\n",
    ] {
        let run = apply(plan, dump);
        assert_eq!(run.code, Some(1), "{dump}");
        assert!(run.err.contains("mail addresses (1 times)"), "{}", run.err);
    }
}

#[test]
fn refuses_masks_that_break_the_table() {
    for (columns, decision, reason) in [
        ("a INT", "email", "its type takes number"),
        ("a TINYINT", "date", "its type takes number"),
        ("a GEOMETRY", "text", "its type takes null or empty"),
        ("a INT NOT NULL", "null", "NOT NULL"),
        ("a INT PRIMARY KEY", "null", "NOT NULL"),
        (
            "a VARCHAR(60) UNIQUE",
            "name",
            "two rows could get the same value",
        ),
        (
            "a VARCHAR(60), UNIQUE KEY k (b, a)",
            "phone",
            "two rows could",
        ),
        (
            "a VARCHAR(60), UNIQUE KEY k (a(5))",
            "text",
            "only its first characters",
        ),
        ("a VARCHAR(20) UNIQUE", "email", "too short for email"),
        ("a VARCHAR(12)", "email", "too short for email"),
        ("a VARCHAR(12) UNIQUE", "text", "too short for text"),
        ("a VARCHAR(12)", "phone", "too short for phone"),
        ("a INT AS (b + 1)", "number", "write \"computed\""),
        ("a INT", "computed", "\"computed\" does not fit"),
    ] {
        let dump = format!("CREATE TABLE t (b INT, {columns});\n");
        let plan = format!("[tables.t]\nb = \"keep\"\na = \"{decision}\"\n");
        refuses(&plan, &dump, reason);
    }
    refuses(
        "[tables.t.a]\n\"$.x\" = \"text\"\n",
        "CREATE TABLE t (a INT);\n",
        "holds no JSON",
    );
}

#[test]
fn refuses_plans_that_break_a_relation() {
    let dump = "CREATE TABLE a (id INT PRIMARY KEY);
CREATE TABLE b (a_id INT, CONSTRAINT x FOREIGN KEY (a_id) REFERENCES a (id));
INSERT INTO a VALUES (1);
";
    let plan = |parent: &str, child: &str| {
        format!("[tables.a]\n{parent}\n[tables.b]\na_id = \"{child}\"\n")
    };
    for (parent, child) in [("number", "number"), ("keep", "number"), ("number", "keep")] {
        let plan = plan(&format!("id = \"{parent}\""), child);
        refuses(&plan, dump, "write \"follow a.id\"");
    }
    for left_out in ["empty", "drop"] {
        let table = format!("\"*\" = \"{left_out}\"");
        refuses(
            &plan(&table, "keep"),
            dump,
            "whose rows are left out: write \"null\"",
        );
        assert_eq!(apply(&plan(&table, "null"), dump).code, Some(0));
    }
    for child in ["follow a.id", "null"] {
        assert_eq!(apply(&plan("id = \"number\"", child), dump).code, Some(0));
    }
    assert_eq!(apply(&plan("id = \"keep\"", "keep"), dump).code, Some(0));
    let lower = dump
        .replace("TABLE a", "TABLE A")
        .replace("INTO a", "INTO A");
    let upper = plan("id = \"number\"", "number").replace("tables.a", "tables.A");
    refuses(&upper, &lower, "write \"follow A.id\"");
    let elsewhere = dump.replace("REFERENCES a", "REFERENCES z");
    let run = apply(&plan("id = \"keep\"", "keep"), &elsewhere);
    assert!(
        run.err.contains("b refers to z, which is not in the dump"),
        "{}",
        run.err
    );
    refuses(
        "[tables.t]\na = \"random\"\nb = \"follow t.a\"\n",
        "CREATE TABLE t (a TINYINT(1), b TINYINT(1));\n",
        "another column follows it",
    );
    let sizes = "CREATE TABLE t (a INT, b BIGINT);\nINSERT INTO t VALUES (5,";
    let plan = "[tables.t]\na = \"number\"\nb = \"follow t.a\"\n";
    refuses(
        plan,
        &format!("{sizes}2147483647);\n"),
        "integer types of different sizes",
    );
    assert_eq!(apply(plan, format!("{sizes}5);\n")).code, Some(0));
}

#[test]
fn refuses_statements_that_it_does_not_know() {
    let plan = "[tables.t]\na = \"text\"\nb = \"keep\"\n";
    for more in [
        "UPDATE t SET a = 'Jansen';",
        "ALTER TABLE t ADD COLUMN c INT;",
        "ALTER TABLE t COMMENT 'Jansen';",
        "SET @x = 'Jansen';",
        "SET sql_mode = 'Jansen was here';",
        "DROP TABLE t, u;",
        "DROP PROCEDURE p 'Jansen';",
        "CREATE DATABASE d 'Jansen';",
        "CREATE TABLE u SELECT 1;",
        "CREATE TABLE u (a INT) SELECT 'Jansen';",
        "CREATE TABLE u (a INT COLOUR 'Jansen');",
        "SET NAMES gbk;",
        "INSERT INTO t SELECT 1;",
        "INSERT INTO t VALUES ('Jansen',1) ON DUPLICATE KEY UPDATE a = 1;",
        "INSERT INTO t VALUES ('Jansen',NOW());",
        "INSERT INTO t VALUES ('Jansen');",
        "INSERT INTO t VALUES ('Jansen',1,2);",
        "INSERT INTO t VALUES ('Jansen',x'4');",
        "INSERT INTO t VALUES ('Jansen',_x'4');",
        "INSERT INTO t (a, c) VALUES ('Jansen',1);",
        "INSERT INTO u VALUES ('Jansen');",
        "INSERT INTO t VALUES ('Jansen',1)",
        "INSERT INTO t VALUES ('Jansen",
        "'Jansen';",
        "/*M!999999\\- Jansen */",
        "CREATE SEQUENCE s COMMENT 'Jansen' x 'Jansen';",
        "DELIMITER $$",
        "CREATE TABLE `` (a INT);",
        "/* Jansen",
        "\\! ls",
        "CREATE TABLE t (a INT, b INT);",
        "CREATE TABLE u (a INT, A INT);",
    ] {
        let dump = format!("{TABLE}{more}\n");
        let run = apply(plan, &dump);
        assert_eq!(run.code, Some(1), "{more}");
        assert!(
            run.err.starts_with("dumpmask: line "),
            "{more}: {}",
            run.err
        );
        assert!(
            !run.err.contains("Jansen") && !run.out.contains("Jansen"),
            "{more}: {}",
            run.err
        );
    }
}

#[test]
fn refuses_values_that_their_type_cannot_have() {
    for (kind, value, mask) in [
        ("INT", "'Jansen'", "number"),
        ("INT", "1.5", "number"),
        ("DECIMAL(5,2)", "'Jansen'", "number"),
        ("DATE", "'Jansen'", "date"),
        ("ENUM('x')", "'Jansen'", "text"),
        ("JSON", "'{Jansen'", "text"),
    ] {
        let dump = format!("CREATE TABLE t (a {kind});\nINSERT INTO t VALUES\n({value});\n");
        refuses(
            &format!("[tables.t]\na = \"{mask}\"\n"),
            &dump,
            "line 3: a value of t.a ",
        );
    }
}

#[test]
fn notices_a_dump_that_ends_early() {
    for dump in DUMPS {
        let last = dump.trim_ascii_end().rsplit(|byte| *byte == b'\n').next();
        let tail = dump.trim_ascii_end().len() - last.unwrap().len();
        let run = run(&["plan"], &dump[..tail]);
        assert_eq!(run.code, Some(1));
        assert!(run.err.contains("ends early"), "{}", run.err);
    }
}

#[test]
fn refuses_a_dump_without_what_the_plan_has() {
    let plan = "[tables.t]\na = \"text\"\nb = \"keep\"\n[tables.u]\nc = \"keep\"\n";
    refuses(plan, "", "defines no table");
    refuses(plan, TABLE, "lacks tables of the plan: u");
    let whole = format!("-- MySQL dump 10.13\n{TABLE}-- Dump completed\n");
    let run = apply(plan, &whole);
    assert_eq!(run.code, Some(0));
    assert!(
        run.err.contains("in the plan and not in the dump: u"),
        "{}",
        run.err
    );
}

#[test]
fn refuses_files_that_it_cannot_use() {
    let place = Place::new();
    let plan = place.file(
        "plan.toml",
        b"version = 1\n[tables.t]\na = \"text\"\nb = \"keep\"\n",
    );
    let dump = place.file("dump.sql", TABLE.as_bytes());
    let bytes = place.file("bytes.toml", b"\xff");
    let short = place.file("key", b"short\n");
    let gone = place.path("gone").to_str().unwrap().to_owned();
    let deep = place.path("gone/safe.sql").to_str().unwrap().to_owned();
    for (arguments, reason) in [
        (&["apply", &gone, &dump][..], "gone: "),
        (&["apply", &plan, &gone], "gone: "),
        (&["apply", &bytes, &dump], "not UTF-8"),
        (&["apply", &dump, &dump], "not valid TOML"),
        (
            &["apply", &plan, &dump, "--key-file", &short],
            "at least 16",
        ),
        (&["apply", &plan, &dump, "--key-file", &gone], "gone: "),
        (&["apply", &plan, &dump, "-o", &dump], "exists already"),
        (&["apply", &plan, &dump, "-o", &deep], "gone: "),
        (&["plan", &gone], "gone: "),
    ] {
        let run = run(arguments, b"");
        assert_eq!((run.code, run.out.as_str()), (Some(1), ""), "{arguments:?}");
        assert!(run.err.contains(reason), "{reason}: {}", run.err);
    }
    let run = run(&["plan"], b"SET @a = 1;\n");
    assert_eq!(run.code, Some(1));
}
