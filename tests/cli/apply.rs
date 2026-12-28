use proptest::prelude::*;

use super::{DUMPS, Place, apply, first_row, masked, run};

const KEEP: &str = "\"keep email phone iban card json php binary\"";

/// The plan for a dump with everything masked.
fn safe_plan(dump: &[u8]) -> String {
    let run = run(&["plan", "--mask-undecided"], dump);
    assert_eq!(run.code, Some(0), "{}", run.err);
    run.out.replacen("version = 1\n", "", 1)
}

#[test]
fn nothing_real_is_left_in_the_result() {
    for dump in DUMPS {
        let run = apply(&safe_plan(dump), dump);
        assert_eq!(run.code, Some(0), "{}", run.err);
        let out = run.out.to_lowercase();
        for real in [
            "qqmark",
            "corp.nl",
            "887766",
            "1977-07-07",
            "12345678",
            "0417164300",
            "81.2.69",
            "11:12:13",
            "`root`",
            "localhost",
            "mysql dump",
            "comment",
        ] {
            assert!(!out.contains(real), "{real}");
        }
        for named in [
            "  orders: id, user_id, parent_id
",
            "  users: id
",
            "view plain",
            "trigger plain",
            "function plain",
            "names of keys in JSON: users: prefs",
        ] {
            assert!(run.err.contains(named), "{}", run.err);
        }
        assert!(run.err.contains("Left out: ") && run.err.contains("event marked"));
        assert_eq!(run.out.matches("INSERT INTO").count(), 5);
    }
}

#[test]
fn a_run_with_another_key_invents_other_values() {
    let plan = safe_plan(DUMPS[0]);
    assert_ne!(masked(&plan, DUMPS[0]), masked(&plan, DUMPS[0]));
    let place = Place::new();
    let plan = place.file("plan.toml", format!("version = 1\n{plan}").as_bytes());
    let dump = place.file("dump.sql", DUMPS[0]);
    let key = place.file("key", b"a secret of sixteen\n");
    let other = place.file("other", b"a secret of seventeen\n");
    let with = |key: &str| {
        let run = run(&["apply", "--key-file", key, &plan, &dump], b"");
        assert_eq!(run.code, Some(0));
        assert!(run.err.contains("can link the result to real people"));
        run.out
    };
    assert_eq!(with(&key), with(&key));
    assert_ne!(with(&key), with(&other));
}

#[test]
fn keeps_equal_values_equal_in_columns_that_follow() {
    let dump = "CREATE TABLE a (id INT, mail VARCHAR(80), no VARCHAR(9), UNIQUE KEY x (id));
CREATE TABLE b (a_id INT, mail VARCHAR(80), no CHAR(9), CONSTRAINT y FOREIGN KEY (a_id) REFERENCES a (id));
INSERT INTO a VALUES (12345,'Jan@corp.nl','AB-12');
INSERT INTO b VALUES (12345,'jan@corp.nl ','ab-12');
";
    let plan = "[tables.a]\nid = \"number\"\nmail = \"email\"\nno = \"code\"
[tables.b]\na_id = \"follow a.id\"\nmail = \"email\"\nno = \"follow a.NO\"\n";
    let out = masked(plan, dump);
    let rows: Vec<Vec<String>> = out
        .lines()
        .filter(|line| line.starts_with("INSERT"))
        .map(first_row)
        .collect();
    assert_eq!(rows[0][0], rows[1][0]);
    assert_eq!(
        rows[0][1].to_lowercase().replace(" '", "'"),
        rows[1][1].replace(" '", "'")
    );
    assert_eq!(rows[0][2].to_lowercase(), rows[1][2]);
    assert!(rows[0][0] != "12345" && rows[0][0].len() == 5);
}

#[test]
fn fits_every_type() {
    let columns = "a tinyint(1), b tinyint unsigned, c bigint, d decimal(6,2), e float, f bit(3), \
g date, h timestamp, i time, j year, k char(3), l varbinary(4), m enum('x','y'), n set('x','y'), \
o uuid, p inet4, q inet6, r varchar(40)";
    let row = "1,200,-9223372036854775808,-12.50,3.4e38,b'101','2024-01-02','2038-01-19 03:14:07',\
'12:00:00',1999,'a-1',0xFF00,'y','x,y','6ccd780c-baba-1026-9564-5b8c656024db','10.0.0.1',\
'::ffff:10.0.0.1','NL91 ABNA 0417 1643 00'";
    let plan = "[tables.t]\na = \"random\"\nb = \"number\"\nc = \"number\"\nd = \"number\"\n\
e = \"number\"\nf = \"random\"\ng = \"date\"\nh = \"date\"\ni = \"date\"\nj = \"date\"\n\
k = \"code\"\nl = \"code\"\nm = \"text\"\nn = \"text\"\no = \"code\"\np = \"ip\"\nq = \"ip\"\n\
r = \"iban\"\n";
    let dump = format!("CREATE TABLE t ({columns});\nINSERT INTO t VALUES ({row});\n");
    for _ in 0..20 {
        let out = masked(plan, &dump);
        assert!(out.contains("m enum('value1','value2'), n set('value1','value2')"));
        let values = out
            .split("VALUES (")
            .nth(1)
            .unwrap()
            .trim_end_matches(");\n");
        let values: Vec<&str> = values.split(',').collect();
        assert!(["0", "1"].contains(&values[0]));
        assert!((100..=255).contains(&values[1].parse::<u16>().unwrap()));
        assert!(values[2].parse::<i64>().unwrap() <= -1_000_000_000_000_000_000);
        assert!(
            values[3].starts_with('-') && values[3].len() == 6,
            "{}",
            values[3]
        );
        assert!(values[4].parse::<f64>().unwrap() < 3.41e38, "{}", values[4]);
        assert!(values[5].len() == 6 && values[5].starts_with("b'"));
        assert!(values[7].trim_matches('\'') <= "2038-01-19 03:14:07");
        assert!((1901..=2155).contains(&values[9].parse::<u16>().unwrap()));
        let code = values[10].as_bytes();
        assert!(code[1].is_ascii_lowercase() && code[2] == b'-' && code[3].is_ascii_digit());
        assert!(values[11].starts_with("0x") && values[11].len() == 6);
        assert!(values[12].starts_with("'value"));
        assert_ne!(values[13].trim_matches('\''), values[14].trim_matches('\''));
        assert_eq!(values[15].matches('-').count(), 4);
        assert!(
            values[16]
                .trim_matches('\'')
                .parse::<std::net::Ipv4Addr>()
                .is_ok()
        );
        assert!(values[17].starts_with("'2001:db8:"), "{}", values[17]);
        assert!(values[18].starts_with("'NL") && values[18].len() == 24);
    }
}

#[test]
fn empties_and_drops() {
    let dump = "DROP TABLE IF EXISTS `a`;
CREATE TABLE a (x INT NOT NULL, y VARCHAR(9) DEFAULT 'Jan', m ENUM('Jan') COMMENT 'Jan');
LOCK TABLES `a` WRITE;
INSERT INTO a VALUES (1,'Jan','Jan');
UNLOCK TABLES;
CREATE TABLE b (x INT NOT NULL, d DATETIME, t TEXT, j JSON, p POINT, l POLYGON);
INSERT INTO b VALUES (5,'2024-01-01 00:00:00','Jan','[\\\"Jan\\\"]',0xE610000001010000000000000000001440000000000000F03F,'x');
";
    let blank = "[tables.b]\nx = \"empty\"\nd = \"empty\"\nt = \"empty\"\nj = \"empty\"\n\
p = \"empty\"\nl = \"empty\"\n";
    let out = masked(&format!("[tables.a]\n\"*\" = \"empty\"\n{blank}"), dump);
    assert!(
        !out.contains("Jan") && out.contains("CREATE TABLE a (x INT NOT NULL,"),
        "{out}"
    );
    assert_eq!(out.matches("INSERT").count(), 1);
    assert!(
        out.contains("(0,'1970-01-02 00:00:00','','{}',0xE61000000101000000000000"),
        "{out}"
    );
    let out = masked(&format!("[tables.a]\n\"*\" = \"drop\"\n{blank}"), dump);
    assert!(!out.contains("`a`") && !out.contains("TABLE a"), "{out}");
    let out = masked(
        "[tables.a]\n\"*\" = \"drop\"\n[tables.b]\nx = \"keep\"\nd = \"null\"\nt = \"null\"\n\
j = \"null\"\np = \"null\"\nl = \"null\"\n",
        dump,
    );
    assert!(
        out.contains("VALUES (5,NULL,NULL,NULL,NULL,NULL);"),
        "{out}"
    );
}

#[test]
fn takes_out_comments_between_the_words_of_a_statement() {
    let dump = "CREATE DATABASE /* Jansen */ d COMMENT 'Jansen';
CREATE TABLE t (a INT -- Jansen
, b INT /* Jansen */ COMMENT 'Jansen', KEY k (a) COMMENT 'Jansen') /*!50100 COMMENT 'Jansen' */;
";
    let run = apply("[tables.t]\na = \"keep\"\nb = \"keep\"\n", dump);
    assert_eq!(run.code, Some(0), "{}", run.err);
    assert!(!run.out.contains("Jansen"), "{}", run.out);
    assert!(run.err.contains("Left out: 7 comments"), "{}", run.err);
}

#[test]
fn reads_text_without_backslashes_when_the_dump_says_so() {
    let dump = "CREATE TABLE t (a VARCHAR(30), b INT);
SET SQL_MODE='NO_BACKSLASH_ESCAPES';
INSERT INTO t VALUES ('C:\\',1),('it''s',2);
";
    let plan = format!("[tables.t]\na = \"text\"\nb = {KEEP}\n");
    let out = masked(&plan, dump);
    assert!(out.contains(",1),(") && out.ends_with(",2);\n"), "{out}");
    let same = masked(&format!("[tables.t]\na = {KEEP}\nb = {KEEP}\n"), dump);
    assert_eq!(same, dump);
}

#[test]
fn copies_every_byte_when_everything_is_kept() {
    let dump = "/*M!999999\\- enable the sandbox mode */ \n-- a\n\n\n# b\nCREATE SEQUENCE q START WITH 88;\nDO SETVAL(q, 5, 0);\nCREATE TABLE t (a INT, \
b TEXT, PRIMARY KEY (a)) /* c */ COMMENT='d';\n INSERT  INTO t (b, a) VALUES ( 'x\\0\\Z' ,\n -5 ),\
(_utf8mb4 'y',0x41), (NULL, DEFAULT);\n/*!50003 CREATE*/ /*!50017 DEFINER=`a`@`b`*/ /*!50003 \
TRIGGER t BEFORE INSERT ON t FOR EACH ROW SET @a = 'z' */;\nCHANGE MASTER TO MASTER_LOG_POS=4;\n";
    let plan = format!(
        "[settings]\ncomments = \"keep\"\ndefiners = \"keep\"\nserver = \"keep\"
[code]\n\"trigger t\" = {KEEP}\n[tables.t]\na = {KEEP}\nb = {KEEP}\n"
    );
    let run = apply(&plan, dump);
    assert_eq!((run.code, run.out.as_str()), (Some(0), dump), "{}", run.err);
    for named in [
        "\n  t: b, a\n  trigger t\n  comments\n  definers\n  statements about the server\n",
        "Copied, with no text of more than two letters: sequence q\n",
    ] {
        assert!(run.err.contains(named), "{named}: {}", run.err);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn a_damaged_dump_never_passes_as_a_whole_one(at in 0_usize..18_000, which in 0_usize..2) {
        let dump = DUMPS[which];
        let run = apply(&safe_plan(dump), &dump[..at]);
        prop_assert_eq!(run.code, Some(1), "{}: {}", at, run.err);
        prop_assert!(!run.err.to_lowercase().contains("qqmark"), "{}", run.err);
    }

    #[test]
    fn different_values_stay_different(numbers in prop::collection::hash_set(0_u32..100_000, 2..200)) {
        let rows: Vec<String> = numbers.iter().map(|n| format!("({n},'u{n}','{n}@corp.nl')")).collect();
        let dump = format!(
            "CREATE TABLE t (a INT PRIMARY KEY, b VARCHAR(9) UNIQUE, c VARCHAR(80) UNIQUE);\n\
INSERT INTO t VALUES {};\n",
            rows.join(",")
        );
        let out = masked("[tables.t]\na = \"number\"\nb = \"code\"\nc = \"email\"\n", &dump);
        let values = out.split("VALUES ").nth(1).unwrap_or_default().trim_end_matches(";\n");
        let rows: Vec<Vec<&str>> = values
            .trim_matches(['(', ')'])
            .split("),(")
            .map(|row| row.split(',').collect())
            .collect();
        prop_assert_eq!(rows.len(), numbers.len());
        for column in 0..3 {
            let distinct: std::collections::HashSet<&str> = rows.iter().map(|row| row[column]).collect();
            prop_assert_eq!(distinct.len(), numbers.len());
        }
    }
}
