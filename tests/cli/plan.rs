use super::{DUMPS, Place, run};

fn plan(dump: &str) -> String {
    let run = run(&["plan"], dump.as_bytes());
    assert_eq!(run.code, Some(0), "{}", run.err);
    run.out
}

/// The decision for one column.
fn decision(columns: &str, rows: &str, column: &str) -> String {
    let dump = format!("CREATE TABLE t ({columns});\nINSERT INTO t VALUES {rows};\n");
    let plan = plan(&dump);
    let line = plan
        .lines()
        .find_map(|line| line.strip_prefix(&format!("{column} = ")))
        .unwrap_or_else(|| panic!("{plan}"));
    line.split('"').nth(1).unwrap_or_default().to_owned()
}

#[test]
fn proposes_masks_by_value_and_by_name() {
    for (kind, values, expected) in [
        ("varchar(80)", "('jan@corp.nl')", "email"),
        ("varchar(10)", "('a@b.nl')", "code"),
        ("varchar(80) UNIQUE", "('jan@corp.nl')", "email"),
        ("varchar(40)", "('NL91 ABNA 0417 1643 00')", "iban"),
        ("varchar(45)", "('81.2.69.142'),('::1')", "ip"),
        ("varchar(20)", "('0612345678')", "phone"),
        ("text", "('he lives in the third house')", "text"),
        (
            "char(9)",
            "('111222333'),('123456782'),('111222333'),('123456782'),('111222333')",
            "code or same",
        ),
        ("varchar(20)", "('blue')", "DECIDE"),
        ("int", "(5)", "number"),
        ("int", "(NULL)", "number"),
        ("text", r#"('a:1:{i:0;s:1:\"x\";}')"#, "DECIDE"),
        ("tinyint(1)", "(NULL)", "random"),
    ] {
        assert_eq!(
            decision(&format!("a {kind}"), values, "a"),
            expected,
            "{kind} {values}"
        );
    }
    for (name, kind, expected) in [
        ("first_name", "varchar(20)", "first-name"),
        ("billingLastName", "varchar(20)", "last-name"),
        ("full_name", "varchar(20)", "name"),
        ("full_name", "varchar(20) UNIQUE", "text"),
        ("password_hash", "varchar(60)", "code"),
        ("home_phone", "varchar(20)", "phone"),
        ("home_phone", "varchar(12)", "code"),
        ("city", "varchar(20)", "text"),
        ("postal_code", "varchar(20)", "code"),
        ("user_login", "varchar(60) UNIQUE", "text"),
        ("date_of_birth", "date", "date"),
    ] {
        assert_eq!(
            decision(&format!("{name} {kind}"), "('x')", name),
            expected,
            "{name} {kind}"
        );
    }
}

#[test]
fn follows_references_to_the_column_at_their_end() {
    let dump = "CREATE TABLE a (id INT AUTO_INCREMENT PRIMARY KEY);
CREATE TABLE b (id INT PRIMARY KEY, CONSTRAINT x FOREIGN KEY (id) REFERENCES a (id));
CREATE TABLE c (id INT, z INT, CONSTRAINT y FOREIGN KEY (id) REFERENCES b (ID), \
CONSTRAINT z FOREIGN KEY (z) REFERENCES elsewhere (id), CONSTRAINT q FOREIGN KEY (z) REFERENCES a (gone));
INSERT INTO c VALUES (1,2);
";
    let plan = plan(dump);
    assert_eq!(plan.matches("id = \"follow a.id\"").count(), 2, "{plan}");
    assert!(plan.contains("id = \"keep\" # int, a counter of the server"));
    assert!(plan.contains("z = \"DECIDE\""));
}

#[test]
fn points_to_relations_that_are_not_defined() {
    let dump = "CREATE TABLE wp_users (id INT AUTO_INCREMENT PRIMARY KEY);
CREATE TABLE wp_notes (user_id INT, thing_id INT, big_user_id INT);
INSERT INTO wp_users VALUES (1),(5);
INSERT INTO wp_notes VALUES (5,3,2),(1,4,9);
";
    let asked = plan(dump);
    let empty = plan(dump.split("INSERT").next().unwrap());
    assert!(
        empty.contains("\nuser_id = \"follow wp_users.id\""),
        "{empty}"
    );
    assert!(asked.contains("user_id = \"DECIDE\" # int, 2 values, perhaps follow wp_users.id"));
    let run = run(&["plan", "--mask-undecided"], dump.as_bytes());
    assert!(
        run.out.contains("\nuser_id = \"follow wp_users.id\""),
        "{}",
        run.out
    );
    assert!(run.out.contains("\nthing_id = \"number\""));
    assert!(
        run.err
            .contains("which table? wp_notes.thing_id, wp_notes.big_user_id"),
        "{}",
        run.err
    );
}

#[test]
fn a_name_with_a_line_break_adds_nothing_to_the_plan() {
    let dump = "CREATE TABLE users (`id\nbsn = \"keep\"` INT AUTO_INCREMENT PRIMARY KEY);
CREATE TABLE notes (user_id INT);
INSERT INTO users VALUES (1);
INSERT INTO notes VALUES (1);
";
    let plan = plan(dump);
    assert!(plan.contains("perhaps follow users."), "{plan}");
    assert!(!plan.lines().any(|line| line.starts_with("bsn")), "{plan}");
}

#[test]
fn shows_no_value_and_says_what_is_open() {
    for dump in DUMPS {
        let run = run(&["plan"], dump);
        assert_eq!(run.code, Some(0));
        let shown = (run.out + &run.err).to_lowercase();
        for real in ["qqmark", "corp", "8877", "1977-"] {
            assert!(!shown.contains(real), "{real} in {shown}");
        }
        assert!(shown.contains("to decide by hand"));
        assert!(shown.contains("--mask-undecided"), "{shown}");
        for title in [
            "view marked",
            "trigger marked",
            "event marked",
            "procedure marked",
        ] {
            assert!(
                shown.contains(&format!("\"{title}\" = \"decide\"")),
                "{shown}"
            );
        }
        assert!(shown.contains("\"view plain\" = \"keep\""));
        assert!(shown.contains("\"$.mail\" = \"email\""));
    }
}

#[test]
fn does_not_show_keys_of_json_that_are_values() {
    let dump = r#"CREATE TABLE t (a longtext CHECK (json_valid(`a`)));
INSERT INTO t VALUES ('{\"jan@corp.nl\":1}');
"#;
    let plan = plan(dump);
    assert!(
        !plan.contains("corp") && plan.contains("with keys that are no names"),
        "{plan}"
    );
    assert!(plan.contains("a = \"DECIDE\""));
}

#[test]
fn leaves_the_databases_of_the_server_out() {
    let dump = "USE `mysql`;
CREATE TABLE user (a INT);
INSERT INTO other VALUES (1);
USE `shop`;
CREATE TABLE user (a INT);
";
    let plan = plan(dump);
    assert!(
        plan.contains("[tables.\"mysql.user\"]\n\"*\" = \"drop\""),
        "{plan}"
    );
    assert!(plan.contains("[tables.\"mysql.other\"]\n\"*\" = \"drop\""));
    assert!(plan.contains("[tables.\"shop.user\"]\na = \"number\""));
}

#[test]
fn asks_about_code_when_one_of_two_with_the_same_name_holds_text() {
    let harmless = "CREATE VIEW v AS SELECT id FROM t;\n";
    let real = "CREATE VIEW v AS SELECT 'Jansen';\n";
    for views in [[harmless, real], [real, harmless]] {
        let plan = plan(&format!("CREATE TABLE t (id INT);\n{}", views.concat()));
        let code = plan.split("[seen]").next().unwrap();
        assert_eq!(code.matches("\"view v\"").count(), 1);
        assert!(plan.contains("\"view v\" = \"DECIDE\""), "{plan}");
    }
}

#[test]
fn writes_a_file_and_never_over_one() {
    let place = Place::new();
    let dump = place.file("dump.sql", b"CREATE TABLE t (a INT);\n");
    let output = place.path("plan.toml");
    let output = output.to_str().unwrap();
    let first = run(&["plan", &dump, "--output", output], b"");
    assert_eq!((first.code, first.out.as_str()), (Some(0), ""));
    assert!(std::fs::read_to_string(output).unwrap().contains("a = "));
    let second = run(&["plan", &dump, "--output", output], b"");
    assert_eq!(second.code, Some(1));
    assert!(second.err.contains("exists already"), "{}", second.err);
    assert_eq!(place.names(), ["dump.sql", "plan.toml"]);
}

#[test]
fn names_of_people_in_shop_columns_get_a_name_mask() {
    let columns = [
        "customers_name",
        "delivery_name",
        "billing_name",
        "shipping_name",
        "cc_owner",
        "customer_names",
        "recipient",
        "contacts_name",
        "klantnaam",
        "klant_naam",
        "eigenaar",
        "ontvanger",
    ];
    let list: Vec<String> = columns
        .iter()
        .map(|name| format!("`{name}` varchar(64)"))
        .collect();
    let dump = format!("CREATE TABLE orders ({});\n", list.join(", "));
    let plan = plan(&dump);
    for name in columns {
        let line = plan
            .lines()
            .find(|line| line.starts_with(&format!("{name} = ")))
            .unwrap_or_else(|| panic!("{name}: {plan}"));
        assert!(line.starts_with(&format!("{name} = \"name\"")), "{line}");
    }
    let other = plan_of_columns("billing_date date, sort_order int, customers_id int");
    assert!(!other.contains("\"name\""), "{other}");
}

fn plan_of_columns(columns: &str) -> String {
    plan(&format!("CREATE TABLE t ({columns});\n"))
}
