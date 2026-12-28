//! What is different stays different, and what is equal stays equal. The real
//! servers judge the same in `tests/real`.

use std::collections::{HashMap, HashSet};

use super::{apply, masked, run};

/// Masks one column and returns its invented values in order.
fn column(kind: &str, mask: &str, values: &[&str]) -> Vec<String> {
    let rows: Vec<String> = values.iter().map(|value| format!("('{value}')")).collect();
    let dump = format!(
        "CREATE TABLE t (a {kind});\nINSERT INTO t VALUES {};\n",
        rows.join(",")
    );
    let out = masked(&format!("[tables.t]\na = \"{mask}\"\n"), &dump);
    let rows = out
        .split("VALUES (")
        .nth(1)
        .unwrap()
        .trim_end_matches(");\n");
    rows.split("),(")
        .map(|value| value.trim_matches('\'').to_owned())
        .collect()
}

fn are_distinct(values: &[String]) -> bool {
    values.iter().collect::<HashSet<_>>().len() == values.len()
}

const UNIQUE_BIN: &str = "varchar(9) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin UNIQUE";

#[test]
fn letters_outside_a_to_z_do_not_clash_in_a_unique_column() {
    let accents = ["é", "è", "ê", "ë", "É", "È", "e", "E", "á", "à", "ä", "a"];
    let names = ["張", "王", "李", "趙", "孫", "周", "吳", "鄭", "馮", "陳"];
    for _ in 0..10 {
        assert!(are_distinct(&column(UNIQUE_BIN, "code", &accents)));
        assert!(are_distinct(&column("varchar(9) UNIQUE", "code", &names)));
    }
    let dump = "CREATE TABLE t (a varchar(5) UNIQUE);\nINSERT INTO t VALUES ('張');\n";
    let refused = apply("[tables.t]\na = \"code\"\n", dump);
    assert!(
        refused.err.contains("too short for an invented text"),
        "{}",
        refused.err
    );
    let plan = run(&["plan", "--mask-undecided"], dump.as_bytes());
    assert!(!plan.out.contains("a = \"code\""), "{}", plan.out);
}

#[test]
fn spaces_at_the_end_count_where_they_count() {
    for mask in ["text", "email", "code"] {
        let values = column("varchar(99) UNIQUE", mask, &["jan", "jan ", "jan  "]);
        assert!(are_distinct(&values), "{mask}: {values:?}");
        if mask != "code" {
            assert_eq!(values[0], values[1].trim_end(), "{mask}");
        }
    }
}

#[test]
fn case_and_accents_differ_and_agree_as_the_column_says() {
    let as_ci = "varchar(99) COLLATE utf8mb4_0900_as_ci UNIQUE";
    let values = column(as_ci, "email", &["jose@x.nl", "josé@x.nl"]);
    assert_ne!(values[0].to_lowercase(), values[1].to_lowercase());
    for mask in ["text", "email"] {
        let values = column("varchar(99)", mask, &["jan", "Jan", "JAN", "jan"]);
        assert_eq!(values[0], values[3]);
        assert_eq!(values[0], values[1].to_lowercase());
        assert_eq!(values[0], values[2].to_lowercase());
        assert!(are_distinct(&values[..3]), "{values:?}");
    }
    let turkish = "varchar(20) COLLATE utf8mb4_tr_0900_ai_ci UNIQUE";
    let values = column(turkish, "code", &["isa", "Isa"]);
    let small = |text: &str| text.replace('I', "ı").to_lowercase();
    assert_ne!(small(&values[0]), small(&values[1]));
    let letters: Vec<String> = ('a'..='z')
        .filter(|l| !"hy".contains(*l))
        .map(String::from)
        .collect();
    let letters: Vec<&str> = letters.iter().map(String::as_str).collect();
    let lithuanian = "char(1) COLLATE utf8mb4_lithuanian_ci UNIQUE";
    let values = column(lithuanian, "code", &letters);
    assert!(!values.contains(&"y".to_owned()) && are_distinct(&values));
}

#[test]
fn capitals_that_the_character_set_tells_apart_stay_apart() {
    for (charset, texts) in [
        ("latin1", ["Šana", "šana", "Ž", "ž"]),
        ("latin7", ["Ø", "ø", "Ŗ", "ŗ"]),
        ("cp932", ["Α", "α", "Я", "я"]),
        ("ujis", ["É", "é", "Ł", "ł"]),
        ("hp8", ["É", "é", "Ñ", "ñ"]),
    ] {
        for mask in ["text", "email", "code"] {
            let kind = format!("varchar(40) CHARACTER SET {charset} UNIQUE");
            let values = column(&kind, mask, &texts);
            let small: Vec<String> = values.iter().map(|value| value.to_lowercase()).collect();
            assert!(are_distinct(&small), "{charset} {mask}: {values:?}");
        }
    }
    let dotted = |end: &str| {
        let kind = format!("varchar(40) COLLATE utf8mb4_uca1400_turkish_{end} UNIQUE");
        let values = column(&kind, "text", &["\u{130}zmir", "izmir"]);
        values[0].to_lowercase() == values[1].to_lowercase()
    };
    assert!(dotted("ai_ci") && !dotted("as_ci"));
}

#[test]
fn ch_never_takes_the_place_of_c_in_lithuanian() {
    let texts: Vec<String> = ('a'..='g')
        .flat_map(|first| ('i'..='x').map(move |second| format!("{first}{second}")))
        .collect();
    let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
    let old = "varchar(9) COLLATE utf8mb3_lithuanian_ci UNIQUE";
    for _ in 0..10 {
        let values = column(old, "code", &texts);
        assert!(!values.contains(&"ch".to_owned()), "{values:?}");
    }
    let values = column(old, "code", &["ch", "d", "liga", "lyga"]);
    assert!(values[0].len() > 2 && values[2] == values[3], "{values:?}");
}

#[test]
fn the_same_value_is_the_same_in_every_column_with_the_same_mask() {
    let dump = "CREATE TABLE users (login varchar(60), mail varchar(80), UNIQUE KEY l (login)) COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE logs (login varchar(40) COLLATE utf8mb4_bin, mail varchar(90) COLLATE utf8mb4_bin, note text);
INSERT INTO users VALUES ('José','Jan@corp.nl');
INSERT INTO logs VALUES ('José','Jan@corp.nl','José');
";
    let plan = "[tables.users]\nlogin = \"text\"\nmail = \"email\"
[tables.logs]\nlogin = \"text\"\nmail = \"email\"\nnote = \"text\"\n";
    let out = masked(plan, dump);
    let rows: Vec<Vec<&str>> = out
        .lines()
        .filter_map(|line| line.split_once("VALUES ("))
        .map(|(_, row)| row.trim_end_matches(");").split(',').collect())
        .collect();
    assert_eq!(rows[0][0], rows[1][0]);
    assert_eq!(rows[0][0], rows[1][2]);
    assert_eq!(rows[0][1], rows[1][1]);
    assert!(rows[0][1].ends_with("@example.com'"));
}

#[test]
fn the_column_behind_a_unique_computed_one_stays_distinct() {
    let table = |key: &str, more: &str| {
        format!(
            "CREATE TABLE t (n varchar(40), g varchar(40) AS (lower(`n`)) VIRTUAL{more}, UNIQUE KEY k ({key}));\n"
        )
    };
    for key in ["g", "(lower(`n`))"] {
        let plan = |mask: &str| format!("[tables.t]\nn = \"{mask}\"\ng = \"computed\"\n");
        let refused = apply(&plan("first-name"), table(key, ""));
        assert_eq!(refused.code, Some(1), "{key}");
        assert!(
            refused.err.contains("two rows could get the same value"),
            "{}",
            refused.err
        );
        assert_eq!(apply(&plan("text"), table(key, "")).code, Some(0), "{key}");
    }
    for key in ["(left(`n`, 3))", "h"] {
        let dump = table(key, ", h varchar(3) AS (`n`) STORED");
        let plan = run(&["plan", "--mask-undecided"], dump.as_bytes());
        assert!(
            plan.out.contains("\"key t.k\" = \"drop\""),
            "{key}: {}",
            plan.out
        );
        let columns = "[tables.t]\nn = \"MASK\"\ng = \"computed\"\nh = \"computed\"\n";
        let with = |mask: &str, code: &str| {
            let columns = columns.replace("MASK", mask);
            apply(
                &format!("[code]\n\"key t.k\" = \"{code}\"\n{columns}"),
                &dump,
            )
        };
        let dropped = with("text", "drop");
        assert_eq!(dropped.code, Some(0), "{}", dropped.err);
        assert!(!dropped.out.contains("UNIQUE"));
        assert!(with("text", "keep").err.contains("also keep n"));
        assert_eq!(with("keep", "keep").code, Some(0));
    }
}

#[test]
fn numbers_do_not_become_the_same_one() {
    let values: Vec<String> = (1..100).map(|n| format!("{}.{}", n / 10, n % 10)).collect();
    let longer: Vec<String> = (1..1000)
        .map(|n| format!("{}.{:02}", n / 100, n % 100))
        .collect();
    let all: Vec<&str> = values
        .iter()
        .chain(&longer)
        .map(String::as_str)
        .filter(|value| !value.ends_with('0'))
        .collect();
    let invented = column("double UNIQUE", "number", &all);
    let numbers: HashSet<String> = invented
        .iter()
        .map(|value| value.parse::<f64>().unwrap().to_string())
        .collect();
    assert_eq!(numbers.len(), all.len());
}

#[test]
fn the_new_names_of_a_list_do_not_give_its_order_away() {
    let mut orders = HashMap::new();
    for _ in 0..60 {
        let list = "enum('none','hiv','diabetes')";
        let order = column(list, "text", &["none", "hiv", "diabetes"]);
        assert!(are_distinct(&order));
        *orders.entry(order).or_insert(0) += 1;
    }
    assert_eq!(orders.len(), 6, "{orders:?}");
}

#[test]
fn no_name_and_no_letter_stays_what_it_was() {
    for _ in 0..40 {
        let values = column(
            "varchar(20)",
            "first-name",
            &["Emma", "Lars", "Rosa", "timo"],
        );
        for (value, real) in values.iter().zip(["emma", "lars", "rosa", "timo"]) {
            assert_ne!(value.to_lowercase(), real);
        }
        assert_ne!(column("varchar(20)", "text", &["m"]), ["m"]);
        assert_ne!(column("char(1)", "code", &["m"]), ["m"]);
    }
}
