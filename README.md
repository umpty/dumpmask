<img src=".github/logo.svg" width="72" height="72" alt="">

# dumpmask

Turns a MySQL or MariaDB dump into one with invented data in which every relation still holds.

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
LOOK AT THIS. The plan says to copy it as it is:
  users: level

Done: 9100 rows in 2 tables
Counters and what refers to them, copied:
  orders: id, user_id
  users: id
Left out: 18 comments
```

What somebody chose to copy stands first, with everything that is in doubt.

It works in a pipe as well, and never connects to a database:

```sh
mariadb-dump shop | dumpmask apply plan.toml > safe.sql
```

To let it decide on everything that it can, with a mask for each column that you would have to look at: `dumpmask plan --mask-undecided`. `dumpmask help plan` lists the decisions. `dumpmask completions <shell>` prints a completion script and `dumpmask man` the manual page.

### What stops it

Nothing gets into the result because it was overlooked. `apply` ends with exit code 1 and writes nothing, not even a part of the result, when

- a column, a path inside JSON, a view, a trigger, a routine, an event or a part of a definition has no decision. [docs/definitions.md](docs/definitions.md) lists every place outside the rows where text can stand,
- something that is kept is not what the plan was made for: another type, another list, another default, other code,
- a statement or a value has a form that it does not know,
- the dump ends early. One made with `--skip-comments` or `--compact` does not tell, and the report then says so,
- a column that is kept holds mail addresses, phone numbers, bank accounts, card numbers, JSON, serialized PHP or binary data. `keep email` allows one kind,
- a mask does not fit: it could give two rows the same value in a unique key, break a foreign key, or be too long for the column. The same goes for a check or partitions that are kept while their columns are masked.

Comments, also those of tables and columns, the accounts behind `DEFINER`, statements about replication and accounts, and histograms are left out unless the plan keeps them.

### What stays equal

- The same value becomes the same invented value in all columns with the same one of `text`, `email`, `name`, `first-name`, `last-name`, `phone`, `iban` and `ip`. Values that differ in case only become values that differ in case only, where the collation has both as one letter: `Š` and `š` are two in `latin1`.
- `number`, `code` and `date` belong to one column. Foreign keys follow the column they refer to. Where the database does not define a relation, write `follow table.column`. The plan points to columns that are named like one.
- Different values stay different with `text`, `email`, `number`, `code`, `date` and `iban`, so unique keys keep working. What counts as different is what the collation of the column says. All collations of MySQL 8.4 and MariaDB 11.8 were asked.
- **An accent makes another value, also where the server ignores it.** Nearly every default collation calls `José` and `Jose` equal. Masked with `text` or a name they become two values, and a join of the two loses the row. `GROUP BY` and `DISTINCT` see one more. With `follow` they stay equal, so `plan` proposes it for columns with the same name and kind of text, and the report says it when spellings in one column come apart.
- Columns that follow each other share one rule for what is equal, and no unique key may break by it. When one of them tells accents apart, all do. In a few languages, such as Croatian, Czech and Turkish, and for `ß` and `ss`, `æ` and `ae`, two spellings can become two values also with `follow`.

### What to know

- The result is not free of data about people. Somebody who knows enough about one row can find it by what was kept, by its relations, or by how often a value occurs. In the words of the GDPR it is pseudonymized at best. dumpmask does not judge that for you.
- It recognizes kinds of values, not people. A name or an address in a column that you keep is not noticed. `apply` names all that it copied: read that list.
- Names of tables, columns, keys and JSON keys stay, and so do counters: `AUTO_INCREMENT` and sequences. So does the length of a text from 15 letters on, where its capitals are, the number of digits, punctuation in a `code`, and which values are empty, `NULL` or zero. A date stays within a year of the real one.
- Each run draws a new key and forgets it, so two results cannot be compared. `--key-file` makes runs repeatable, and then the file can link the result to real people.
- **A few values can be guessed.** `number` and `code` never leave a value as it is, and a zero stays zero. So in a column with only 1 and 2, a 2 was a 1 before. For such columns `plan` proposes `random`, which draws 0 or 1 for each row, or `number or same` and `code or same`, where a value can stay by chance and nothing follows from what stands there. How often each value occurs still shows.
- A plan holds names, kinds and counts. For what is copied it also holds short marks, and a mark can confirm a guess about a text in a definition. There are none for what is masked or left out.
- Names and numbers are invented, and one can happen to belong to somebody. Mail goes to `example.com` and phone numbers start with the unused country code 999.
- The result first stands in a temporary file, so it needs the space of a dump. With `-o` that file is next to the result, otherwise in the directory for temporary files, which `TMPDIR` changes.
- A generated column is computed again, from invented values. An expression that fails on them, such as one that reads a date from a text, fails when the result is loaded.
- One value at a time is in memory. Only two kinds of unique values are remembered to compare them, up to 400,000 in a column, after which the run stops: a mail address where capitals count, with one behind its 15th letter, and a `code` with letters outside a to z in a column for fewer than 15. `plan` says so at that column beforehand. On Linux workers of GitHub, a dump of 1 GB with every column masked took 5 MB of memory and 55 to 70 seconds, depending on the machine.
- It reads what `mysqldump` and `mariadb-dump` write as SQL, those of Percona Server included. Dumps of phpMyAdmin and mydumper, `--tab` and `--xml` are not supported.

## Development

```sh
make check
```

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE)
