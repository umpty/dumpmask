//! What can stand in a definition is known, decided on or refused.

use super::{Run, apply, masked, run};

fn plan_with(dump: &str, arguments: &[&str]) -> String {
    let mut all = vec!["plan"];
    all.extend(arguments);
    let run = run(&all, dump.as_bytes());
    assert_eq!(run.code, Some(0), "{}", run.err);
    run.out
}

/// Applies a plan that was made by the program and changed after that.
fn apply_file(plan: &str, dump: &str) -> Run {
    apply(plan.replacen("version = 1\n", "", 1).as_str(), dump)
}

#[test]
fn a_setting_is_known_by_its_value_or_decided_on() {
    let columns = "[tables.t]\na = \"number\"\n";
    for setting in [
        "CONNECTION='zqmarkJansen'",
        "COMPRESSION=\"Jansen\"",
        "ENGINE=Jansen",
        "ENCRYPTION='Jansen'",
        "ROW_FORMAT=Jansen",
        "DATA DIRECTORY='/Jansen'",
        "`Jansen`='x'",
        "JANSEN=1",
        "SECONDARY_ENGINE_ATTRIBUTE='{\"a\":\"Jansen\"}'",
    ] {
        let dump = format!("CREATE TABLE t (a INT) {setting} DEFAULT CHARSET=utf8mb4;\n");
        let plan = plan_with(&dump, &[]);
        assert!(
            plan.contains("\"options t\" = \"DECIDE\""),
            "{setting}: {plan}"
        );
        assert!(!plan.contains("Jansen"), "{plan}");
        let silent = apply(columns, &dump);
        assert_eq!(
            (silent.code, silent.out.as_str()),
            (Some(1), ""),
            "{setting}"
        );
        let dropped = masked(
            &format!("[code]\n\"options t\" = \"drop\"\n{columns}"),
            &dump,
        );
        assert!(!dropped.to_lowercase().contains("jansen"), "{dropped}");
        assert!(dropped.contains("CHARSET=utf8mb4"), "{dropped}");
        let kept = apply(
            &format!("[code]\n\"options t\" = \"keep json\"\n{columns}"),
            &dump,
        );
        assert!(kept.err.starts_with("LOOK AT THIS") && kept.err.contains("  options t\n"));
    }
    for (definition, title) in [
        ("a INT, KEY k (a) ENGINE_ATTRIBUTE='Jansen'", "options t.k"),
        ("a INT, KEY k (a) WITH PARSER jansen", "options t.k"),
        ("a INT ENGINE_ATTRIBUTE='Jansen'", "options t.a"),
        ("a INT `Jansen`=1", "options t.a"),
    ] {
        let dump = format!("CREATE TABLE t ({definition});\n");
        let plan = plan_with(&dump, &["--mask-undecided"]);
        assert!(
            plan.contains(&format!("\"{title}\" = \"drop\"")),
            "{definition}: {plan}"
        );
        assert!(
            !apply_file(&plan, &dump)
                .out
                .to_lowercase()
                .contains("jansen")
        );
    }
    let ordinary = "CREATE TABLE t (a INT /*!80023 INVISIBLE */, KEY k (a) USING BTREE) \
/*!50100 TABLESPACE `x` */ ENGINE=InnoDB AUTO_INCREMENT=3 DEFAULT CHARSET=utf8mb3 \
COLLATE=utf8mb3_general_ci ROW_FORMAT=COMPRESSED KEY_BLOCK_SIZE=8 STATS_PERSISTENT=0 \
`PAGE_COMPRESSED`='ON' COMPRESSION='zlib' ENCRYPTION='N' WITH SYSTEM VERSIONING;\n";
    let out = masked(columns, ordinary);
    assert_eq!(out, ordinary);
}

#[test]
fn partitions_are_always_decided_on() {
    let by = |rule: &str| {
        format!("CREATE TABLE t (cc VARCHAR(9), d DATE, id INT) PARTITION BY {rule};\n")
    };
    let columns = "[tables.t]\ncc = \"code\"\nd = \"date\"\nid = \"keep\"\n";
    for rule in [
        "LIST COLUMNS(cc) (PARTITION a VALUES IN ('NL','BE'), PARTITION b VALUES IN ('DE'))",
        "RANGE (year(d)) (PARTITION a VALUES LESS THAN (2025), PARTITION b VALUES LESS THAN (2026))",
    ] {
        let dump = by(rule);
        assert!(
            plan_with(&dump, &[]).contains("\"partitions t\" = \"drop\""),
            "{rule}"
        );
        assert_eq!(apply(columns, &dump).code, Some(1), "{rule}");
        let keep = format!("[code]\n\"partitions t\" = \"keep\"\n{columns}");
        let kept = apply(&keep, &dump);
        assert!(
            kept.err.contains("fits the real values only"),
            "{}",
            kept.err
        );
        let all = keep
            .replace("\"code\"", "\"keep\"")
            .replace("\"date\"", "\"keep\"");
        assert_eq!(apply(&all, &dump).code, Some(0));
        let out = masked(&keep.replacen("keep", "drop", 1), &dump);
        assert!(!out.contains("PARTITION"), "{out}");
    }
    let dump = by("HASH (id) PARTITIONS 4");
    assert!(plan_with(&dump, &[]).contains("\"partitions t\" = \"keep\""));
    let check = "CREATE TABLE t (a INT, CONSTRAINT c CHECK ((`a` > 5)));\n";
    let keep = "[code]\n\"check t.c\" = \"keep\"\n[tables.t]\na = \"number\"\n";
    assert!(apply(keep, check).err.contains("fits the real values only"));
}

#[test]
fn notices_phone_numbers_as_people_write_them() {
    let dump = |values: &[&str]| {
        let rows: Vec<String> = values.iter().map(|value| format!("('{value}')")).collect();
        format!(
            "CREATE TABLE t (a VARCHAR(40));\nINSERT INTO t VALUES {};\n",
            rows.join(",")
        )
    };
    let plan = "[tables.t]\na = \"keep\"\n";
    for number in ["0612345678", "06-12345678", "(020) 123 4567", "020 1234567"] {
        let run = apply(plan, dump(&[number]));
        assert_eq!((run.code, run.out.as_str()), (Some(1), ""), "{number}");
        assert!(run.err.contains("phone numbers"), "{}", run.err);
        let accepted = plan.replace("keep", "keep phone");
        assert_eq!(apply(&accepted, dump(&[number])).code, Some(0));
    }
    let few = apply(plan, dump(&["a", "b", "c", "bel 0612345678 na zes"]));
    assert_eq!(few.code, Some(0));
    assert!(
        few.err
            .contains("\n  t.a: 1 of 4 values can be phone numbers\n"),
        "{}",
        few.err
    );
    assert_eq!(apply(plan, dump(&["nl91 abna 0417 1643 00"])).code, Some(1));
}

#[test]
fn an_old_plan_does_not_keep_something_else() {
    let old = "CREATE TABLE t (id INT, s ENUM('new','gold'), d VARCHAR(20) DEFAULT 'none');
INSERT INTO t VALUES (7,'new','none');
CREATE VIEW v AS SELECT 'a longer text' AS x;
";
    let plan = plan_with(old, &[])
        .replace("\"DECIDE\"", "\"keep\"")
        .replace("= \"number\"", "= \"keep\"")
        .replace("= \"text\"", "= \"keep\"")
        .replace("= \"code\"", "= \"keep\"");
    let run = apply_file(&plan, old);
    assert_eq!(run.code, Some(0), "{}", run.err);
    assert!(!run.err.contains("unnoticed"), "{}", run.err);
    for (before, after, name) in [
        ("id INT", "id VARCHAR(40)", "t.id"),
        ("'gold'", "'gold','Jan Jansen'", "t.s"),
        ("DEFAULT 'none'", "DEFAULT 'Jan Jansen'", "t.d"),
        ("a longer text", "Jan Jansen", "view v"),
    ] {
        let new = old.replace(before, after);
        let run = apply_file(&plan, &new);
        assert_eq!((run.code, run.out.as_str()), (Some(1), ""), "{after}");
        let message = format!("{name} is not what the plan was made for");
        assert!(run.err.contains(&message), "{}", run.err);
        assert!(!run.err.contains("Jansen"), "{}", run.err);
        // The line that it asks for is right.
        let line = run
            .err
            .split(" write ")
            .nth(1)
            .unwrap()
            .split(" under")
            .next()
            .unwrap();
        let key = line.split(" = ").next().unwrap();
        let fixed: String = plan
            .lines()
            .map(|old| {
                if old.starts_with(key) && plan.split("[seen]").nth(1).unwrap().contains(old) {
                    line
                } else {
                    old
                }
            })
            .map(|line| line.to_owned() + "\n")
            .collect();
        let again = apply_file(&fixed, &new);
        assert_eq!(again.code, Some(0), "{}", again.err);
    }
    let wider = old.replace("id INT", "id BIGINT");
    assert_eq!(apply_file(&plan, &wider).code, Some(0));
}

#[test]
fn says_first_what_somebody_has_to_look_at() {
    let dump = "-- MySQL dump 10.13
CREATE TABLE users (id INT AUTO_INCREMENT PRIMARY KEY, level VARCHAR(20) DEFAULT (lower('ab')), p JSON, m ENUM('x','y'));
CREATE TABLE orders (id INT AUTO_INCREMENT PRIMARY KEY, user_id INT, state VARCHAR(20), CONSTRAINT f FOREIGN KEY (user_id) REFERENCES users (id));
INSERT INTO users VALUES (1,'gold','{\\\"Jan_Jansen\\\":{\\\"a\\\":\\\"b\\\"}}','x');
CREATE VIEW v AS SELECT 'something' AS x;
CREATE VIEW w AS SELECT `id` FROM `users`;
-- Dump completed
";
    let plan =
        "[code]\n\"view v\" = \"keep\"\n\"view w\" = \"keep\"\n\"default users.level\" = \"keep\"
[tables.users]\nid = \"keep\"\nlevel = \"keep\"\np = \"text\"\nm = \"random\"
[tables.orders]\nid = \"keep\"\nuser_id = \"follow users.id\"\nstate = \"keep\"
[seen]\nsalt = \"x\"\n";
    let run = apply(plan, dump);
    let expected = "LOOK AT THIS. The plan says to copy it as it is:
  orders: state
  users: the list of m, level
  view v
  names of keys in JSON: users: p
IN DOUBT:
  the plan does not say what these were, so a change goes unnoticed: ";
    assert!(run.err.starts_with(expected), "{}", run.err);
    let rest = run.err.split("\n\n").nth(1).unwrap();
    let expected = "Done: 1 row in 2 tables
Counters and what refers to them, copied:
  orders: id, user_id
  users: id
Copied, with no text of more than two letters: default users.level, view w
Left out: 2 comments
";
    assert_eq!(rest, expected);
}

#[test]
fn takes_no_stand_in_and_no_comment_unread() {
    let table = "CREATE TABLE t (a INT);\n";
    let columns = "[tables.t]\na = \"number\"\n";
    let out = masked(
        columns,
        format!("{table}INSERT /* Jan Jansen */ INTO t VALUES (12);\n"),
    );
    assert!(out.contains("INSERT ") && !out.contains("Jansen"), "{out}");
    let stand_in =
        "/*!50001 CREATE TABLE v (a varchar(9) DEFAULT \"Jan Jansen\" COMMENT \"Piet P\") */;\n";
    let run = apply(columns, format!("{table}{stand_in}"));
    assert_eq!((run.code, run.out.as_str()), (Some(1), ""));
    let bare = "/*!50001 CREATE TABLE v (a tinyint NOT NULL) ENGINE=MyISAM */;\n";
    assert_eq!(apply(columns, format!("{table}{bare}")).code, Some(0));
}

#[test]
fn writes_nothing_when_it_stops_halfway() {
    let dump = "CREATE TABLE t (a INT);\nINSERT INTO t VALUES (12);\nUPDATE t SET a = 1;\n";
    let run = apply("[tables.t]\na = \"number\"\n", dump);
    assert_eq!((run.code, run.out.as_str()), (Some(1), ""));
    assert!(
        run.err.ends_with("stopped, and nothing was written\n"),
        "{}",
        run.err
    );
}

#[test]
fn code_does_not_outlive_what_it_needs() {
    let dump = "CREATE TABLE t (id INT, v INT);
CREATE VIEW v AS SELECT 'a longer text' AS `x`;
CREATE VIEW w AS SELECT `v`.`x` AS `id` FROM `v`;
CREATE VIEW z AS SELECT `w`.`id` AS `v` FROM `w`;
CREATE VIEW y AS SELECT `t`.`v` AS `v` FROM `t`;
CREATE FUNCTION f(a INT) RETURNS INT RETURN length('a longer text');
CREATE VIEW g AS SELECT `f`(`t`.`id`) AS `x` FROM `t`;
CREATE TRIGGER r BEFORE INSERT ON `t` FOR EACH ROW SET NEW.id = 1;
";
    let plan = plan_with(dump, &["--mask-undecided"]);
    for title in [
        "view v",
        "view w",
        "view z",
        "function f",
        "view g",
        "trigger r",
    ] {
        assert!(
            plan.contains(&format!("\"{title}\" = \"drop\"")),
            "{title}: {plan}"
        );
    }
    assert!(plan.contains("\"view y\" = \"keep\""), "{plan}");
    assert_eq!(apply_file(&plan, dump).code, Some(0));
    let kept = plan.replace("\"view w\" = \"drop\"", "\"view w\" = \"keep\"");
    assert!(
        apply_file(&kept, dump)
            .err
            .contains("view w needs v, which is left out")
    );
    let columns = plan.split("[tables.t]").next().unwrap();
    let no_table = format!("{columns}[tables.t]\n\"*\" = \"drop\"\n");
    let run = apply_file(&no_table, dump);
    assert!(
        run.err.contains("needs t, which is left out"),
        "{}",
        run.err
    );
}

#[test]
fn a_view_with_names_without_quotes_is_read() {
    for owner in ["x", "shop"] {
        let dump = format!(
            "USE `shop`;\nCREATE TABLE `t` (`a` int);\nCREATE VIEW `v` AS select {owner}.`a` AS `a` from `t` `x`;\n"
        );
        let plan = run(&["plan", "--mask-undecided"], dump.as_bytes());
        assert!(plan.code.is_some_and(|code| code < 100), "{}", plan.err);
        assert!(plan.out.contains("[tables"), "{}", plan.out);
    }
}
