//! Text that no table holds, spellings that belong together, few values, and
//! what a plan gives away.

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;

use super::{Run, apply, masked, run};

fn plan_of(dump: &str, arguments: &[&str]) -> String {
    let mut all = vec!["plan"];
    all.extend(arguments);
    let run = run(&all, dump.as_bytes());
    assert_eq!(run.code, Some(0), "{}", run.err);
    run.out
}

fn apply_plan(plan: &str, dump: &str) -> Run {
    apply(plan.replacen("version = 1\n", "", 1).as_str(), dump)
}

/// The values of a column with one mask, in order.
fn column(kind: &str, mask: &str, values: &[&str]) -> Vec<String> {
    let rows: Vec<String> = values.iter().map(|value| format!("({value})")).collect();
    let dump = format!(
        "CREATE TABLE t (a {kind});\nINSERT INTO t VALUES {};\n",
        rows.join(",")
    );
    let out = masked(&format!("[tables.t]\na = \"{mask}\"\n"), &dump);
    let rows = out.split("VALUES (").nth(1).unwrap();
    rows.trim_end_matches(");\n")
        .split("),(")
        .map(str::to_owned)
        .collect()
}

const TABLE: &str = "CREATE TABLE `t` (`a` int, `n` varchar(20));\n";
const COLUMNS: &str = "[tables.t]\na = \"number\"\nn = \"text\"\n";

/// Code as the servers write it, with the name that it has in a plan.
const CODE: &[(&str, &str)] = &[
    (
        "function f_js",
        "DELIMITER ;;\nCREATE DEFINER=`root`@`localhost` FUNCTION `f_js`(a int) RETURNS int\n    NO SQL\n    DETERMINISTIC\n    LANGUAGE JAVASCRIPT\nAS $$\n // Jan Jansen doesn't pay ;; ever\n return a $$ ;;\nDELIMITER ;\n",
    ),
    (
        "procedure p_m",
        "DELIMITER ;;\nCREATE DEFINER=`root`@`localhost` PROCEDURE `p_m`()\nbegin select 1 /*M!100000 Jan Jansen owes money */ ; end ;;\nDELIMITER ;\n",
    ),
    (
        "library l",
        "DROP LIBRARY IF EXISTS `l`;\nDELIMITER ;;\nCREATE LIBRARY `l`\n    COMMENT 'Jan Jansen'\n    LANGUAGE JAVASCRIPT\nAS $x$ // Jan Jansen's\nexport function f(n) { return n } $x$ ;;\nDELIMITER ;\n",
    ),
    (
        "function plain",
        "CREATE FUNCTION `plain`(a INT) RETURNS INT DETERMINISTIC RETURN a + 1;\n",
    ),
    (
        "trigger r",
        "/*!50003 CREATE*/ /*!50017 DEFINER=`a`@`b`*/ /*!50003 TRIGGER `r` BEFORE INSERT ON `t` FOR EACH ROW set new.a = 1 */;\n",
    ),
    (
        "event e",
        "/*!50106 CREATE*/ /*!50106 EVENT `e` ON SCHEDULE EVERY 1 DAY DO select 1 */ ;\n",
    ),
];

#[test]
fn routines_triggers_events_and_libraries_are_always_decided_on() {
    for (title, code) in CODE {
        let dump = format!("{TABLE}{code}");
        let plan = plan_of(&dump, &[]);
        let line = format!("\"{title}\" = \"DECIDE\"");
        assert!(plan.contains(&line), "{plan}");
        assert!(!plan.contains("Jansen"), "{plan}");
        let silent = apply(COLUMNS, &dump);
        assert_eq!((silent.code, silent.out.as_str()), (Some(1), ""), "{title}");
        let without = plan_of(&dump, &["--mask-undecided"]);
        let run = apply_plan(&without, &dump);
        assert_eq!(run.code, Some(0), "{}", run.err);
        assert!(!run.out.contains("Jansen"), "{}", run.out);
        assert!(run.err.contains("Left out: ") && run.err.contains(title));
        let kept = apply(&format!("[code]\n\"{title}\" = \"keep\"\n{COLUMNS}"), &dump);
        assert_eq!(kept.code, Some(0), "{}", kept.err);
        assert!(
            kept.err.starts_with("LOOK AT THIS") && kept.err.contains(&format!("\n  {title}\n")),
            "{}",
            kept.err
        );
    }
}

#[test]
fn looks_for_people_in_text_that_only_some_servers_read() {
    for code in [
        "CREATE FUNCTION `f`(a int) RETURNS int LANGUAGE JAVASCRIPT AS $$ // jan@corp.nl\n return a $$;\n",
        "CREATE FUNCTION `f`() RETURNS int RETURN 1 /*M!100000 jan@corp.nl */;\n",
    ] {
        let kept = apply(
            &format!("[code]\n\"function f\" = \"keep\"\n{COLUMNS}"),
            format!("{TABLE}{code}"),
        );
        assert_eq!((kept.code, kept.out.as_str()), (Some(1), ""));
        assert!(kept.err.contains("mail addresses"), "{}", kept.err);
    }
}

#[test]
fn a_view_stays_only_when_every_word_is_known() {
    let known = [
        "/*!50001 CREATE ALGORITHM=MERGE */\n/*!50013 DEFINER=`root`@`localhost` SQL SECURITY INVOKER */\n/*!50001 VIEW `v` AS select `t`.`a` AS `a`,(case when (`t`.`a` > 1) then date_format(now(),'%Y') end) AS `y` from `t` where (`t`.`a` in (1,2)) */\n/*!50002 WITH CASCADED CHECK OPTION */;\n",
        "CREATE VIEW `v` AS select count(distinct `t`.`a`) AS `c`,row_number() OVER (PARTITION BY `t`.`n` ORDER BY `t`.`a` )  AS `r`,cast(`t`.`a` as char(10) charset utf8mb4) AS `s` from (`t` left join `t` `t2` on((`t`.`a` = `t2`.`a`))) group by `t`.`a`,`t`.`n` having (`c` > 1) order by `c` desc limit 3;\n",
        "CREATE VIEW `v` AS with recursive `q` as (select 1 AS `n` union all select (`q`.`n` + 1) AS `n+1` from `q` where (`q`.`n` < 3)) select `q`.`n` AS `n` from `q`;\n",
    ];
    for view in known {
        let plan = plan_of(&format!("{TABLE}{view}"), &[]);
        assert!(plan.contains("\"view v\" = \"keep\""), "{view}{plan}");
    }
    for view in [
        "CREATE VIEW `v` AS select `t`.`a` AS `a` from `t` /*M!100000 Jan Jansen */;\n",
        "CREATE VIEW `v` AS select `t`.`a` AS `a` /*!99999 union select 1 */ from `t`;\n",
        "CREATE VIEW `v` AS select Jansen(`t`.`a`) AS `a` from `t`;\n",
        "CREATE VIEW `v` AS select $$Jansen$$ AS `a` from `t`;\n",
    ] {
        let dump = format!("{TABLE}{view}");
        let plan = plan_of(&dump, &[]);
        assert!(plan.contains("\"view v\" = \"DECIDE\""), "{view}{plan}");
        assert_eq!(apply(COLUMNS, &dump).code, Some(1), "{view}");
    }
    let generated = |expression: &str| {
        format!("CREATE TABLE t (a int, b int GENERATED ALWAYS AS ({expression}) STORED);\n")
    };
    let plan = plan_of(&generated("a + length(`a`)"), &[]);
    assert!(!plan.contains("computed t.b"), "{plan}");
    let plan = plan_of(&generated("`a` /*!99999 Jan Jansen */"), &[]);
    assert!(plan.contains("\"computed t.b\" = \"DECIDE\""), "{plan}");
}

#[test]
fn only_known_words_stand_in_statements_without_text() {
    for (statement, kind) in [
        (
            "CREATE COMPRESSION_DICTIONARY d ('Jansen')",
            "CREATE COMPRESSION_DICTIONARY",
        ),
        ("CREATE jansen FUNCTION f() RETURNS INT RETURN 1", "CREATE"),
        (
            "CREATE TABLESPACE jansen ADD DATAFILE 'jansen.ibd'",
            "CREATE TABLESPACE",
        ),
        (
            "CREATE DATABASE x CHARACTER SET Jan COLLATE Jansen",
            "CREATE DATABASE",
        ),
        (
            "ALTER DATABASE x CHARACTER SET Jan COLLATE Jansen",
            "ALTER DATABASE",
        ),
        ("CREATE DATABASE x ENCRYPTION='Jansen'", "CREATE DATABASE"),
        ("CREATE SEQUENCE s START WITH 1 jansen", "CREATE SEQUENCE"),
        ("DROP DATABASE x jansen", "DROP DATABASE"),
        ("DO SETVAL(s, jansen)", "DO"),
        ("FLUSH jansen", "FLUSH"),
        ("COMMIT jansen", "COMMIT"),
        ("START TRANSACTION jansen", "START TRANSACTION"),
        ("USE x jansen", "USE"),
        ("ANALYZE TABLE t jansen", "ANALYZE TABLE"),
        ("UPDATE t SET a = 'Jansen'", "UPDATE"),
    ] {
        let run = apply(COLUMNS, format!("{TABLE}\n{statement};\n"));
        assert_eq!((run.code, run.out.as_str()), (Some(1), ""), "{statement}");
        assert!(
            run.err.contains(&format!("line 3: this {kind} statement")),
            "{statement}: {}",
            run.err
        );
        assert!(!run.err.to_lowercase().contains("jansen"), "{}", run.err);
    }
    let ordinary = "CREATE DATABASE /*!32312 IF NOT EXISTS*/ `w` /*!40100 DEFAULT CHARACTER SET gbk COLLATE gbk_chinese_ci */ /*!80016 DEFAULT ENCRYPTION='N' */;
USE `w`;
ALTER DATABASE `w` CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci ;
DROP DATABASE IF EXISTS `x`;
DROP SEQUENCE IF EXISTS `s2`;
CREATE SEQUENCE `s2` as tinyint start with 5 minvalue -1 maxvalue 100 increment by 2 nocache cycle ENGINE=InnoDB;
DO SETVAL(`s2`, 5, 0);
SELECT SETVAL(`s2`, -5, 0, 1);
START TRANSACTION;
FLUSH TABLES;
/*! FLUSH PRIVILEGES */;
ANALYZE TABLE `t`;
UNLOCK TABLES;
COMMIT;
";
    assert_eq!(
        masked(
            "[tables.\"w.t\"]\na = \"number\"\n",
            ordinary.replace("ANALYZE", "CREATE TABLE `t` (`a` int);\nANALYZE")
        )
        .lines()
        .count(),
        15
    );
}

#[test]
fn the_comment_of_a_sequence_and_of_a_database_is_left_out() {
    let dump = format!(
        "CREATE DATABASE `w` COMMENT 'Jan Jansen';\n{TABLE}CREATE SEQUENCE `s` start with 1 nocycle ENGINE=InnoDB COMMENT='Jan Jansen';\n"
    );
    let run = apply(COLUMNS, &dump);
    assert_eq!(run.code, Some(0), "{}", run.err);
    assert!(!run.out.contains("Jansen"), "{}", run.out);
    assert!(run.err.contains("Left out: 2 comments"), "{}", run.err);
}

#[test]
fn a_function_goes_with_its_library() {
    let dump = "CREATE LIBRARY `l` LANGUAGE JAVASCRIPT AS $$ x $$;
CREATE FUNCTION `f`(a int) RETURNS int LANGUAGE JAVASCRIPT USING (`w`.`l` AS `ll`) AS $$ y $$;
CREATE TABLE `t` (`a` int);
";
    let plan = |database: &str| {
        format!("[code]\n\"library {database}l\" = \"drop\"\n\"function {database}f\" = \"keep\"\n")
    };
    for (dump, plan) in [
        (dump.to_owned(), plan("")),
        (format!("USE `w`;\n{dump}"), plan("w.")),
    ] {
        let run = apply(&plan, &dump);
        assert_eq!(run.code, Some(1), "{}", run.out);
        assert!(run.err.contains("l, which is left out"), "{}", run.err);
    }
}

const PEOPLE: &str =
    "CREATE TABLE `users` (`city` varchar(40)) DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `orders` (`city` varchar(60)) DEFAULT CHARSET=latin1;
INSERT INTO `users` VALUES ('José'),('Müller'),('ŠÁRKA'),('Zoe');
INSERT INTO `orders` VALUES ('Jose'),('muller'),('Šárka'),('ZOË');
";

fn cities(out: &str) -> Vec<Vec<String>> {
    out.split("VALUES (")
        .skip(1)
        .map(|rows| {
            let rows = rows.split(");").next().unwrap_or_default();
            rows.split("),(").map(str::to_lowercase).collect()
        })
        .collect()
}

#[test]
fn text_that_is_joined_by_name_follows_and_ignores_accents() {
    let plan = plan_of(PEOPLE, &["--mask-undecided"]);
    assert!(plan.contains("city = \"text\""), "{plan}");
    assert!(plan.contains("city = \"follow users.city\""), "{plan}");
    // The order of the tables makes no difference.
    let (create, insert) = PEOPLE.split_at(PEOPLE.find("INSERT").unwrap());
    let mut lines: Vec<&str> = create.lines().chain(insert.lines()).collect();
    lines.swap(0, 1);
    lines.swap(2, 3);
    let turned = lines.join("\n") + "\n";
    for dump in [PEOPLE, &turned] {
        let plan = plan_of(dump, &["--mask-undecided"]);
        let run = apply_plan(&plan, dump);
        assert_eq!(run.code, Some(0), "{}", run.err);
        let cities = cities(&run.out);
        assert_eq!(cities[0], cities[1], "{}", run.out);
        assert_eq!(cities[0].iter().collect::<HashSet<_>>().len(), 4);
    }
    let old = "CREATE TABLE `a` (`city` varchar(40)) CHARSET=latin1;\nCREATE TABLE `b` (`city` varchar(40)) CHARSET=latin1;\nINSERT INTO `a` VALUES ('José'),('Möller');\nINSERT INTO `b` VALUES ('Jose'),('Moller');\n";
    let run = apply_plan(&plan_of(old, &["--mask-undecided"]), old);
    let cities = cities(&run.out);
    assert_eq!(cities[0][0], cities[1][0], "{}", run.out);
    assert_ne!(cities[0][1], cities[1][1], "{}", run.out);
}

#[test]
fn a_column_that_follows_keeps_what_its_own_key_tells_apart() {
    for (kind, values) in [
        ("varchar(40) COLLATE utf8mb4_bin", ["José", "Jose"]),
        ("varchar(40) CHARACTER SET latin1", ["Müller", "Muller"]),
        (
            "varchar(40) COLLATE utf8mb4_lt_0900_ai_ci",
            ["Žana", "Zana"],
        ),
        ("varchar(40) CHARACTER SET latin1", ["Šana", "šana"]),
    ] {
        for swap in [false, true] {
            let mut tables = [
                "CREATE TABLE a (n varchar(40) COLLATE utf8mb4_0900_ai_ci);\n".to_owned(),
                format!("CREATE TABLE b (n {kind}, UNIQUE KEY u (n));\n"),
            ];
            if swap {
                tables.reverse();
            }
            let dump = format!(
                "{}INSERT INTO b VALUES ('{}'),('{}');\nINSERT INTO a VALUES ('{0}');\n",
                tables.concat(),
                values[0],
                values[1]
            )
            .replace("('José')", &format!("('{}')", values[0]));
            let plan = plan_of(&dump, &["--mask-undecided"]);
            for (follower, root) in [("a", "b"), ("b", "a")] {
                let start = plan.split("[tables").next().unwrap();
                let seen = plan.split("\n# How").nth(1).unwrap();
                let plan = format!(
                    "{start}[tables.{follower}]\nn = \"follow {root}.n\"\n[tables.{root}]\nn = \"text\"\n# How{seen}"
                );
                let run = apply_plan(&plan, &dump);
                assert_eq!(run.code, Some(0), "{}", run.err);
                let own = cities(&run.out)[0].clone();
                assert_ne!(own[0], own[1], "{kind}: {}", run.out);
            }
        }
    }
}

#[test]
fn says_when_spellings_come_apart() {
    let dump = "CREATE TABLE t (n varchar(40)) CHARSET=utf8mb4;\nINSERT INTO t VALUES ('José'),('Jose');\n";
    for mask in ["text", "first-name"] {
        let run = apply(&format!("[tables.t]\nn = \"{mask}\"\n"), dump);
        assert!(run.err.starts_with("IN DOUBT:"), "{}", run.err);
        assert!(
            run.err
                .contains("t.n: some values differ only by an accent"),
            "{}",
            run.err
        );
    }
    let quiet = dump.replace("('José')", "('JOSE')");
    let run = apply("[tables.t]\nn = \"text\"\n", quiet);
    assert!(!run.err.contains("accent"), "{}", run.err);
}

#[test]
fn capitals_far_into_a_value_never_make_two_the_same() {
    for collation in ["utf8mb4_bin", "utf8mb4_0900_as_cs"] {
        let kind = format!("varchar(60) COLLATE {collation} UNIQUE");
        let mut values: Vec<String> = vec!["'order reference numbers'".to_owned()];
        // Every way to write the last eight letters.
        for pattern in 1..256_u32 {
            let text: String = "order reference numbers"
                .chars()
                .enumerate()
                .map(|(place, letter)| {
                    if place >= 15 && pattern >> (place - 15) & 1 == 1 {
                        letter.to_ascii_uppercase()
                    } else {
                        letter
                    }
                })
                .collect();
            values.push(format!("'{text}'"));
        }
        let values: Vec<&str> = values.iter().map(String::as_str).collect();
        let distinct_in = values.iter().collect::<HashSet<_>>().len();
        for _ in 0..5 {
            let out = column(&kind, "text", &values);
            assert_eq!(out.iter().collect::<HashSet<_>>().len(), distinct_in);
            let small: HashSet<String> = out.iter().map(|value| value.to_lowercase()).collect();
            assert_eq!(small.len(), 1, "{small:?}");
        }
    }
}

#[test]
fn stops_with_a_message_before_it_needs_much_memory() {
    let mut dump = String::from("CREATE TABLE t (a char(12) COLLATE utf8mb4_bin UNIQUE);\n");
    for part in 0..41 {
        dump += "INSERT INTO t VALUES ";
        for number in 0..10_000 {
            _ = write!(dump, "('é{:08}'),", part * 10_000 + number);
        }
        dump.pop();
        dump += ";\n";
    }
    let run = apply("[tables.t]\na = \"code\"\n", &dump);
    assert_eq!((run.code, run.out.as_str()), (Some(1), ""));
    assert!(run.err.contains("more than 400000"), "{}", run.err);
}

#[test]
fn a_column_with_few_values_does_not_give_them_away() {
    let decide = |kind: &str, values: &str| {
        let dump = format!("CREATE TABLE t (a {kind});\nINSERT INTO t VALUES {values};\n");
        let plan = plan_of(&dump, &["--mask-undecided"]);
        let line = plan.lines().find(|line| line.starts_with("a = ")).unwrap();
        line.split('"').nth(1).unwrap().to_owned()
    };
    assert_eq!(decide("int", "(0),(1),(0),(1)"), "random");
    assert_eq!(decide("int", "(1),(2),(1),(2)"), "number or same");
    assert_eq!(decide("char(1)", "('Y'),('N'),('Y'),('N')"), "code or same");
    assert_eq!(decide("int", "(1),(2),(3),(4)"), "number");

    // Among many runs a value stays about as often as it becomes any other.
    for (kind, mask, values) in [
        ("int", "number or same", ["1", "2"]),
        ("int", "number or same", ["0", "1"]),
        ("char(1)", "code or same", ["'Y'", "'N'"]),
    ] {
        let mut counts: BTreeMap<bool, u32> = BTreeMap::new();
        for _ in 0..60 {
            let dump = format!(
                "CREATE TABLE t (a {kind});\nINSERT INTO t VALUES ({}),({});\n",
                values[0], values[1]
            );
            let out = masked(&format!("[tables.t]\na = \"{mask}\"\n"), &dump);
            let rows = out
                .split("VALUES (")
                .nth(1)
                .unwrap()
                .trim_end_matches(");\n");
            let invented: Vec<&str> = rows.split("),(").collect();
            assert_ne!(invented[0], invented[1]);
            *counts.entry(invented[0] == values[0]).or_default() += 1;
        }
        assert!(
            counts.get(&true).is_none_or(|stays| *stays < 25),
            "{counts:?}"
        );
        assert!(counts[&false] > 35, "{mask} {values:?}: {counts:?}");
    }
    let stays = (0..80).any(|_| column("int", "number or same", &["1", "2"])[0] == "1");
    assert!(stays, "a value can stay the same");

    let dump = "CREATE TABLE t (sick int);\nINSERT INTO t VALUES (0),(1),(0),(1);\n";
    let run = apply("[tables.t]\nsick = \"number\"\n", dump);
    assert!(
        run.err.contains("t.sick: only a few different values"),
        "{}",
        run.err
    );
    let json = "CREATE TABLE t (a json);\nINSERT INTO t VALUES ('{\\\"sick\\\":0}');\n";
    let moved = (0..40).any(|_| !masked("[tables.t]\na = \"text\"\n", json).contains(":0}"));
    assert!(moved, "a zero inside JSON does not always stay");
}

#[test]
fn a_plan_gives_nothing_away_about_what_is_masked() {
    let dump = "CREATE TABLE t (id int AUTO_INCREMENT PRIMARY KEY, full_name varchar(40) DEFAULT 'Jan Jansen', \
state enum('gold','silver'), v varchar(20) DEFAULT 'something', w int GENERATED ALWAYS AS (length('Jan Jansen')) STORED, \
CONSTRAINT c CHECK ((`full_name` <> 'Jan Jansen'))) CONNECTION='Jan Jansen';
INSERT INTO t (id, full_name, state, v) VALUES (1,'x','gold','a');
CREATE PROCEDURE p() SELECT 'Jan Jansen';
";
    let marks = |plan: &str| -> Vec<String> {
        let seen = plan.split("[seen]").nth(1).unwrap();
        seen.lines()
            .filter_map(|line| {
                line.split_once(" = \"")
                    .map(|(name, _)| name.trim_matches('"').to_owned())
            })
            .collect()
    };
    let plan = plan_of(dump, &["--mask-undecided"]);
    assert_eq!(
        marks(&plan),
        ["salt", "computed t.w", "t.id", "t.w"],
        "{plan}"
    );
    let asked = plan_of(dump, &[]);
    for title in ["procedure p", "options t", "t.v"] {
        assert!(marks(&asked).contains(&title.to_owned()), "{asked}");
    }
    assert!(
        !marks(&asked).contains(&"t.full_name".to_owned()),
        "{asked}"
    );

    // Marks that are left over from a decision of a person are named.
    let decided = asked
        .replace("\"procedure p\" = \"DECIDE\"", "\"procedure p\" = \"drop\"")
        .replace("\"options t\" = \"DECIDE\"", "\"options t\" = \"drop\"")
        .replace(
            "\"computed t.w\" = \"DECIDE\"",
            "\"computed t.w\" = \"keep\"",
        )
        .replace("\nv = \"DECIDE\"", "\nv = \"text\"")
        .replace("\nstate = \"DECIDE\"", "\nstate = \"text\"");
    let run = apply_plan(&decided, dump);
    assert_eq!(run.code, Some(0), "{}", run.err);
    assert!(
        run.err
            .contains("remove their lines under [seen] before you share the plan: ")
            && run.err.contains("procedure p")
            && run.err.contains("t.v"),
        "{}",
        run.err
    );
}

#[test]
fn a_generated_column_of_copied_ones_is_named() {
    let dump = "CREATE TABLE t (a varchar(9), b varchar(9) GENERATED ALWAYS AS (lower(`a`)) STORED);\nINSERT INTO t VALUES ('Jan','jan');\n";
    let run = apply("[tables.t]\na = \"keep\"\nb = \"computed\"\n", dump);
    assert!(run.err.contains("\n  t: a, b\n"), "{}", run.err);
}

#[test]
fn no_word_comes_through_beside_what_is_read() {
    let stand_in = "/*!50001 CREATE VIEW `v` AS SELECT 1 AS `a` /* Jansen */ */;\n";
    let bare = "/*!50001 CREATE TABLE `v` (`a` tinyint /* Jansen */) */;\n";
    for dump in [stand_in, bare] {
        let run = apply(COLUMNS, format!("{TABLE}{dump}"));
        assert_eq!(run.code, Some(0), "{}", run.err);
        assert!(!run.out.contains("Jansen"), "{}", run.out);
        assert!(run.err.contains("Left out: 1 comment"), "{}", run.err);
    }
    for view in [
        "CREATE /* Jansen */ VIEW `v` AS select `t`.`a` AS `a` from `t`;\n",
        "CREATE VIEW `v` /* Jansen */ AS select `t`.`a` AS `a` from `t`;\n",
        "CREATE VIEW `v` AS select (`t`.`a` + 1) AS `a /* Jansen */ + 1` from `t`;\n",
        "CREATE VIEW `v` (`a -- Jansen`) AS select `t`.`a` AS `a` from `t`;\n",
        "CREATE VIEW `v` AS select concat('') AS `concat('Jansen')` from `t`;\n",
    ] {
        let plan = plan_of(&format!("{TABLE}{view}"), &[]);
        assert!(plan.contains("\"view v\" = \"DECIDE\""), "{view}{plan}");
    }
    let hash = "CREATE TABLE t (a int) PARTITION BY HASH (`a`) (PARTITION p ENGINE = Jansen);\n";
    assert!(plan_of(hash, &[]).contains("\"partitions t\" = \"DECIDE\""));
    let ordinary =
        "CREATE TABLE t (a int)\n/*!50100 PARTITION BY LINEAR HASH (`a`)\nPARTITIONS 4 */;\n";
    assert!(plan_of(ordinary, &[]).contains("\"partitions t\" = \"keep\""));
    let kind = run(
        &["plan"],
        b"CREATE TABLE t (a int);\nCREATE TABLE u (a jansen);\n",
    );
    assert_eq!(kind.code, Some(1), "{}", kind.out);
    assert!(kind.err.contains("line 2: this CREATE TABLE statement"));
}
