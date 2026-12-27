<img src=".github/logo.svg" width="72" height="72" alt="">

# dumpmask

Turns a MySQL or MariaDB dump into one with invented data in which every relation still holds.

Not released yet.

## Install and update

Linux and macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/umpty/install/main/install.sh | sh -s -- dumpmask
```

Windows:

```powershell
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/umpty/install/main/install.ps1))) -Name dumpmask
```

Run the same command again to update. With Homebrew: `brew install umpty/tap/dumpmask` and `brew upgrade`.

## Usage

```sh
mariadb-dump shop > shop.sql
dumpmask plan shop.sql > plan.toml
```

The plan has a decision for every column. It masks what it recognizes and asks where it cannot know:

```toml
[tables.orders]
id = "keep" # int, a counter of the server
user_id = "follow users.id" # int, foreign key
note = "text" # text, looks like free text (3895 of 3895)

[tables.users]
id = "keep" # int, a counter of the server
email = "email" # varchar, looks like mail addresses (5000 of 5000)
full_name = "name" # varchar, 5000 values
level = "DECIDE" # varchar, 5000 values
```

Replace each `DECIDE`, read the rest, and write the new dump:

```sh
dumpmask apply plan.toml shop.sql -o safe.sql
```

```
dumpmask: 9100 rows in 2 tables
dumpmask: copied as it is: orders.id, orders.user_id, users.id, users.level
dumpmask: left out: 18 comments
```

It works in a pipe as well, and never connects to a database:

```sh
mariadb-dump shop | dumpmask apply plan.toml > safe.sql
```

To decide on everything at once, with a mask for each column that you would have to look at: `dumpmask plan --mask-undecided`. `dumpmask help plan` lists the decisions. `dumpmask completions <shell>` prints a completion script and `dumpmask man` the manual page.

### What stops it

Nothing gets into the result because it was overlooked. `apply` ends with exit code 1, and a file named with `-o` does not appear, when

- a column, a path inside JSON, a view, a trigger, a routine, an event or a check has no decision, also when it is new since the plan was made,
- a statement, a value or a part of a definition has a form that it does not know,
- the dump ends early. One made with `--skip-comments` or `--compact` does not tell, and `apply` then says so,
- a column that is kept holds something that looks like a mail address, a phone number, a bank account, card numbers, JSON, serialized PHP or binary data. `keep email` allows one kind,
- a mask does not fit: it could give two rows the same value in a unique key, break a foreign key, or be too long for the column.

Comments, also those of tables and columns, the accounts behind `DEFINER`, statements about replication and accounts, and histograms are left out unless the plan keeps them.

### What stays equal

- The same value becomes the same invented value in all columns with the same one of `email`, `name`, `first-name`, `last-name`, `phone`, `iban`, `ip` and `text`. Case, accents and spaces at the end make no difference where the column ignores them.
- `number`, `code` and `date` belong to one column. Foreign keys follow the column they refer to. Where the database does not define a relation, write `follow table.column`. The plan points to columns that are named like one.
- Different values stay different with `email`, `number`, `code`, `date` and `iban`, so unique keys keep working. `text` adds letters where that is needed.

### What to know

- The result is not free of data about people. Somebody who knows enough about one row can find it by what was kept, by its relations, or by how often a value occurs. In the words of the GDPR it is pseudonymized at best. dumpmask does not judge that for you.
- It recognizes kinds of values, not people. A name or an address in a column that you keep is not noticed. `apply` names all that it copied: read that list.
- Names of tables, columns, keys and JSON keys stay, and so do counters: `AUTO_INCREMENT` and sequences. So does the length of text, the number of digits, punctuation in a `code`, and which values are empty, `NULL` or zero. A date stays within a year of the real one.
- Each run draws a new key and forgets it, so two results cannot be compared. `--key-file` makes runs repeatable, and then the file can link the result to real people.
- Names and numbers are invented, and one can happen to belong to somebody. Mail goes to `example.com` and phone numbers start with the unused country code 999.
- One value at a time is in memory. On a Linux worker of GitHub, a dump of 1 GB with every column masked took 5 MB of memory and 36 seconds.
- It reads what `mysqldump` and `mariadb-dump` write as SQL, those of Percona Server included. Dumps of phpMyAdmin and mydumper, `--tab` and `--xml` are not supported.

## Development

```sh
make check
```

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE)
