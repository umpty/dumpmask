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
    assert!(
        plan.err.trim_end().ends_with("masked on their own, so a join through one finds fewer rows: stock.qty, stock.sort_order")
            || plan.err.contains("stock.qty"),
        "{}",
        plan.err
    );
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

const REFERENCES: &str = "CREATE TABLE orders_status (orders_status_id int PRIMARY KEY, label varchar(20));
CREATE TABLE orders (orders_id int PRIMARY KEY, orders_status int, qty int);
CREATE TABLE dept (dept_no int PRIMARY KEY);
CREATE TABLE emp (emp_id int PRIMARY KEY, dept_no int, works_in int, age int);
CREATE TABLE users (id int PRIMARY KEY);
CREATE TABLE logs (id int PRIMARY KEY, created_by int, parent int, user_ref int, hits int, level_nr int, owner_key int);
INSERT INTO orders_status VALUES (1,'a'),(2,'b'),(3,'c');
INSERT INTO orders VALUES (1,1,9),(2,2,8),(3,3,7);
INSERT INTO dept VALUES (10),(20),(30);
INSERT INTO emp VALUES (1,10,20,31),(2,20,10,41),(3,30,30,52);
INSERT INTO users VALUES (1),(2),(3);
INSERT INTO logs VALUES (1,1,1,2,100,5,6),(2,2,1,3,200,6,7),(3,3,2,1,300,7,8);
";

#[test]
fn a_whole_number_that_can_be_a_reference_is_asked_about() {
    let plan = plan_of(REFERENCES, &[]);
    for column in [
        "orders_status",
        "dept_no",
        "works_in",
        "created_by",
        "parent",
        "user_ref",
        "level_nr",
        "owner_key",
    ] {
        assert_eq!(
            decision_in(&plan.out, column),
            "DECIDE",
            "{column}: {}",
            plan.out
        );
    }
    for (column, mask) in [("qty", "number"), ("age", "number"), ("hits", "number")] {
        assert_eq!(
            decision_in(&plan.out, column),
            mask,
            "{column}: {}",
            plan.out
        );
    }
    let last = plan.err.trim_end().lines().last().unwrap_or_default();
    assert!(
        last.contains("masked on their own") && last.contains("orders.qty"),
        "{}",
        plan.err
    );
    for column in ["orders_status", "dept_no", "works_in"] {
        assert!(!last.contains(column), "{last}");
    }
    let by_name =
        "[tables.orders]\norders_id = \"keep\"\norders_status = \"number\"\nqty = \"number\"\n";
    let dump = "CREATE TABLE orders_status (orders_status_id int PRIMARY KEY);
CREATE TABLE orders (orders_id int PRIMARY KEY, orders_status int, qty int);
INSERT INTO orders_status VALUES (1),(2);
INSERT INTO orders VALUES (1,1,5),(2,2,6);
";
    let run = apply(
        &format!("[tables.orders_status]\norders_status_id = \"keep\"\n{by_name}"),
        dump,
    );
    assert_eq!(run.code, Some(0), "{}", run.err);
    assert!(
        run.err
            .contains("orders.orders_status: named like a reference, but masked on its own"),
        "{}",
        run.err
    );
    assert!(!run.err.contains("orders.qty"), "{}", run.err);
}

#[test]
fn values_that_all_stand_in_a_key_ask_for_a_decision() {
    let dump = "CREATE TABLE a (id int PRIMARY KEY);
CREATE TABLE b (id int PRIMARY KEY, hits int, age int);
INSERT INTO a VALUES (1),(2),(3);
INSERT INTO b VALUES (10,1,7),(11,2,8),(12,3,50);
";
    let plan = plan_of(dump, &[]).out;
    assert_eq!(decision_in(&plan, "hits"), "DECIDE", "{plan}");
    assert_eq!(decision_in(&plan, "age"), "number", "{plan}");
}

#[test]
fn the_warning_about_400000_fits_short_columns_and_nulls() {
    let mut dump = String::from(
        "CREATE TABLE t (a varchar(14) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL UNIQUE, b varchar(14) COLLATE utf8mb4_bin UNIQUE);\n",
    );
    for part in 0..42 {
        dump += "INSERT INTO t VALUES ";
        for number in 0..10_000 {
            let n = part * 10_000 + number;
            _ = write!(dump, "('\u{f8}l{n:07}','\u{f8}m{n:07}'),");
        }
        dump.pop();
        dump += ";\n";
    }
    let plan = plan_of(&dump, &["--mask-undecided"]).out;
    let line = |name: &str| {
        plan.lines()
            .find(|line| line.starts_with(&format!("{name} = ")))
            .unwrap()
            .to_owned()
    };
    assert!(
        line("a").contains("400000") && line("a").contains("keep it"),
        "{}",
        line("a")
    );
    assert!(
        line("b").contains("400000") && line("b").ends_with("use null"),
        "{}",
        line("b")
    );
    let stopped = apply(&plan.replacen("version = 1\n", "", 1), &dump);
    assert_eq!(stopped.code, Some(1), "{}", stopped.err);
}
