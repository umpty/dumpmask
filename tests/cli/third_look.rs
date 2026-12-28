//! What a person meets in a shop schema: the order of what is open, masks for
//! numbers and dates, and clear messages.

use std::fmt::Write as _;

use super::{apply, run};

struct Plan {
    out: String,
    err: String,
}

fn plan_of(dump: &str, arguments: &[&str]) -> Plan {
    let mut all = vec!["plan"];
    all.extend(arguments);
    let run = run(&all, dump.as_bytes());
    assert_eq!(run.code, Some(0), "{}", run.err);
    Plan {
        out: run.out,
        err: run.err,
    }
}

fn decision_in(plan: &str, column: &str) -> String {
    let line = plan
        .lines()
        .find_map(|line| line.strip_prefix(&format!("{column} = ")))
        .unwrap_or_else(|| panic!("{column}: {plan}"));
    line.split('"').nth(1).unwrap_or_default().to_owned()
}

const SHOP: &str = "CREATE TABLE orders_products (orders_products_id int AUTO_INCREMENT PRIMARY KEY, products_id int);
CREATE TABLE products (products_id int AUTO_INCREMENT PRIMARY KEY, name varchar(40));
CREATE TABLE stock (stock_id int AUTO_INCREMENT PRIMARY KEY, products_id int, qty int, price decimal(10,2), created datetime, memo varchar(40), sort_order int);
INSERT INTO products VALUES (1,'a'),(2,'b'),(3,'c');
INSERT INTO orders_products VALUES (1,1),(2,2),(3,3);
INSERT INTO stock VALUES (1,1,5,9.95,'2020-01-02 03:04:05','x',7),(2,2,8,19.95,'2020-02-02 03:04:05','y',9),(3,3,2,4.5,'2021-02-02 03:04:05','z',3);
";

#[test]
fn proposes_masks_for_numbers_and_dates_and_names_the_way_out() {
    let plan = plan_of(SHOP, &[]);
    for (column, mask) in [
        ("qty", "number"),
        ("price", "number"),
        ("created", "date"),
        ("sort_order", "number"),
    ] {
        assert_eq!(decision_in(&plan.out, column), mask, "{}", plan.out);
    }
    assert_eq!(decision_in(&plan.out, "memo"), "DECIDE", "{}", plan.out);
    assert!(plan.err.contains("--mask-undecided"), "{}", plan.err);
}

#[test]
fn asks_about_text_before_numbers() {
    let dump = "CREATE TABLE u (thing_id int, note text, other varchar(40));
INSERT INTO u VALUES (50,'x','y');
";
    let plan = plan_of(dump, &[]).out;
    let place = |name: &str| plan.find(&format!("\n{name} = ")).unwrap();
    assert!(place("note") < place("thing_id"), "{plan}");
    assert!(place("other") < place("thing_id"), "{plan}");
}

#[test]
fn a_column_named_for_a_table_follows_that_table_first() {
    let plan = plan_of(SHOP, &["--mask-undecided"]).out;
    assert!(
        plan.contains("products_id = \"follow products.products_id\""),
        "{plan}"
    );
    let asked = plan_of(SHOP, &[]).out;
    assert!(!asked.contains("follow orders_products."), "{asked}");
}

#[test]
fn kept_text_stands_before_kept_numbers_in_the_report() {
    let dump = "CREATE TABLE t (n int, d date, s varchar(40), m varchar(40));
CREATE TABLE a (n int, s varchar(40));
INSERT INTO t VALUES (1,'2020-01-01','x','y');
INSERT INTO a VALUES (1,'x');
";
    let run = apply(
        "[tables.t]\nn = \"keep\"\nd = \"keep\"\ns = \"keep\"\nm = \"keep\"\n[tables.a]\nn = \"keep\"\ns = \"keep\"\n",
        dump,
    );
    assert!(
        run.err.contains("  t: s, m, n, d\n") && run.err.contains("  a: s, n\n"),
        "{}",
        run.err
    );
}

#[test]
fn says_again_that_a_reference_is_masked_on_its_own() {
    let dump = "CREATE TABLE u (id int AUTO_INCREMENT PRIMARY KEY, thing_id int, big int);
INSERT INTO u VALUES (1,5,5),(2,6,6);
";
    let run = apply(
        "[tables.u]\nid = \"keep\"\nthing_id = \"number\"\nbig = \"number\"\n",
        dump,
    );
    assert_eq!(run.code, Some(0), "{}", run.err);
    assert!(
        run.err
            .contains("u.thing_id: named like a reference, but masked on its own"),
        "{}",
        run.err
    );
    assert!(!run.err.contains("u.big"), "{}", run.err);
    let follows = apply(
        "[tables.u]\nid = \"keep\"\nthing_id = \"follow u.id\"\nbig = \"number\"\n",
        dump,
    );
    assert!(
        !follows.err.contains("named like a reference"),
        "{}",
        follows.err
    );
}

#[test]
fn names_the_encoding_of_a_dump_that_is_not_utf8() {
    let sql = "CREATE TABLE t (a int);\nINSERT INTO t VALUES (1);\n";
    let mut bom = b"\xef\xbb\xbf".to_vec();
    bom.extend(sql.bytes());
    let utf16 = |big: bool, mark: bool| {
        let mut out = match (mark, big) {
            (false, _) => vec![],
            (true, true) => vec![0xfe, 0xff],
            (true, false) => vec![0xff, 0xfe],
        };
        for unit in sql.encode_utf16() {
            out.extend(if big {
                unit.to_be_bytes()
            } else {
                unit.to_le_bytes()
            });
        }
        out
    };
    for (dump, word) in [
        (bom, "byte order mark"),
        (utf16(false, true), "UTF-16"),
        (utf16(true, true), "UTF-16"),
        (utf16(false, false), "UTF-16"),
        (utf16(true, false), "UTF-16"),
    ] {
        let planned = run(&["plan"], &dump);
        assert_eq!(
            (planned.code, planned.out.as_str()),
            (Some(1), ""),
            "{word}"
        );
        assert!(planned.err.contains(word), "{word}: {}", planned.err);
        assert!(planned.err.contains("UTF-8"), "{}", planned.err);
        let run = apply("[tables.t]\na = \"keep\"\n", &dump);
        assert_eq!((run.code, run.out.as_str()), (Some(1), ""), "{word}");
        assert!(run.err.contains(word), "{word}: {}", run.err);
    }
}

#[test]
fn says_before_the_run_that_it_will_stop_at_400000_values() {
    let mut dump = String::from(
        "CREATE TABLE t (a varchar(80) COLLATE utf8mb4_bin UNIQUE, b varchar(80) COLLATE utf8mb4_bin UNIQUE);\n",
    );
    for part in 0..42 {
        dump += "INSERT INTO t VALUES ";
        for number in 0..10_000 {
            let n = part * 10_000 + number;
            _ = write!(
                dump,
                "('customer-address-{n:09}@Example.nl','customer-address-{n:09}@example.nl'),"
            );
        }
        dump.pop();
        dump += ";\n";
    }
    let plan = plan_of(&dump, &["--mask-undecided"]);
    let line = |name: &str| {
        plan.out
            .lines()
            .find(|line| line.starts_with(&format!("{name} = ")))
            .unwrap()
            .to_owned()
    };
    assert!(line("a").contains("400000"), "{}", line("a"));
    assert!(!line("b").contains("400000"), "{}", line("b"));
    let stopped = apply(&plan.out.replacen("version = 1\n", "", 1), &dump);
    assert_eq!(stopped.code, Some(1), "{}", stopped.err);
}
