# Brief

| Field | Value |
|---|---|
| Size | tool |
| Blueprint | [cli.md](https://github.com/umpty/handbook/blob/main/blueprints/cli.md) |
| Stack | rust |
| Owner | ssl |

## Problem

Developers need a database that behaves like the real one, and get a copy of the real one. Tools that mask a dump work from a list of columns to mask, so whatever is not on the list is copied without a word: a column that was added last month, a JSON field, the default in a definition, a name in a trigger. And a result that no longer loads, because a masked key clashes or a relation broke, is thrown away together with the good intention.

## Users

Developers and administrators of applications on MySQL or MariaDB who hand a dump to somebody else, or load it on a machine that is less well guarded. They know their schema and can make a dump.

## Prior art

Tried on 2026-12-27 with a database of two tables on MariaDB 11.8 and MySQL 8.4 that had a marker in every column, comment, default, list, view, trigger, routine and event.

| Tool | Used or read | Gets right | Gets wrong | We take |
|---|---|---|---|---|
| [dumpveil](https://github.com/celaldrg/dumpveil) 0.1.0 | Used | Finds columns by name and value, leaves every other byte alone, needs no connection | Copied 21 of the 25 kinds of markers. Its `verify` then said "clean: no real emails, phones, ... found" with exit code 0: a column that it does not recognize is not mentioned. Values of generated columns repeat the real name in capitals | Recognizing by value, one binary |
| [nxs-data-anonymizer](https://github.com/nixys/nxs-data-anonymizer) 1.15.0 | Used | Can replace every column without a rule | Then gives every row the key 0, so the result does not load. Names from generated columns, comments, defaults, views, triggers and routines came through without a word | A mask for what is not known, but one that keeps the keys |
| [myanon](https://github.com/ppomes/myanon) 0.8.9 | Used | Fast, JSON by path, can drop the rows of tables that it does not know | A column without a rule in a table with rules is copied without a word. The key is written in the configuration | JSON by path |
| [Greenmask](https://github.com/GreenmaskIO/greenmask) 0.3.2 | Read | The most complete one for PostgreSQL | Support of MySQL is called beta, and a default for columns without a rule is an open wish (#321) | |
| [gdpr-dump](https://github.com/Smile-SA/gdpr-dump) | Read | Ready templates for Magento, Drupal and Shopware | Needs PHP and a connection to the real database | |

## What makes this one worth using

1. It copies nothing that nobody decided on. Every column, path in JSON, view, trigger, routine, event, library and every place outside the rows where text can stand, listed in [definitions.md](definitions.md), needs a decision or is known by its value. All that is copied is named, and what somebody has to look at stands first. What it does not know stops it.
2. The result loads, and its relations hold: keys are replaced by permutations, which cannot clash, and a plan that would break a unique or a foreign key is refused.

## Stack

Rust: untrusted input, many gigabytes as a stream, and one binary for people without a toolchain ([stack.md](https://github.com/umpty/handbook/blob/main/stack.md), step 3). Go was ruled out because its garbage collector makes the budget for memory harder to hold.

## Scope

- `plan` reads a dump and writes a plan with a proposal for each column.
- `apply` writes the dump again with the decisions of the plan.
- Dumps in SQL by `mysqldump` and `mariadb-dump`, with any of their options that change the form of the SQL.

## Non goals

- PostgreSQL, subsets, connections to servers.
- Dumps by other programs, `--tab` and `--xml`.
- A judgement on the law, and the word anonymous.
- Recognizing names of people in free text.

## Updates

One command installs and updates it, with the umpty installer or Homebrew. The plan is the only file that lasts. It starts with `version = 1`, and a version that a program does not know is refused.

## Budgets

| Budget | Target | Measured by |
|---|---|---|
| Start, 99th percentile of 200 runs of `--version` | under 50 ms | `benches/budgets.rs` |
| Resident memory of `apply` on a dump of 1 GB | under 100 MB | `benches/budgets.rs` |
| Work of `apply` with every column masked | at most 22 times the processor time of a fixed job on the same dump, best of three | `benches/budgets.rs` |
| Speed of `apply` with every column masked | at least 10 MB for each second of processor time, on any machine | `benches/budgets.rs` |

Three workers of GitHub and one Mac needed 14 to 18 times. Workers differ by a factor of two in speed, so the first of these two notices a change in the code and the second a collapse. The fixed job hashes the dump in pieces as short as values and counts its quotes. A single value is held in memory as a whole, so a dump with one of 500 MB needs that much more.

## Entry points

| Input | Defended against |
|---|---|
| Arguments | Parsed into types. A result is never written over an existing file, which could be the dump |
| Dump | Every statement, clause, setting and value has to have a known form. A token is at most 1 GB, a statement without its rows 64 MB. Character sets in which a byte of a letter can be a backslash are refused. No message shows a value or a part of an unknown statement, only its kind and its line |
| Names in the dump | Written with escapes for control and invisible characters |
| JSON in a value | At most 128 levels deep. Keys that are not plain names do not appear in the plan |
| Plan | At most 64 MB. Unknown parts, words and duplicates are refused, and so is a plan for something that has changed |
| Key file | From 16 characters to 64 KB |

## Choices

- **A permutation instead of a hash for keys.** Numbers and codes go through a Feistel network of ten rounds as in NIST FF1, with SipHash-2-4 as the keyed round function and a key derived by BLAKE3. Equal in is equal out, two values never clash, and nothing has to be remembered, so memory does not grow with the dump. Where an invented value can be too short to differ for certain, the values are remembered up to a limit, and beyond it the run stops.
- **No value stays the same by chance.** One date in 365 would, and those are birthdays of real people. Where there are few possible values, the permutation is one large circle in which everything moves on. That tells something when a column has only a few values, so those get a mask in which a value can stay.
- **One thread.** Masking rows on several threads would be faster, and costs an order to keep and state to join.
- **The key is random and forgotten.** A hash without one can be undone for a number of nine digits by trying them all.
- **Dates move within a block of 365 days**, also by a permutation. One shift for all would give away every date to somebody who knows one.
- **A kept column is still looked at.** The plan was made on an older dump, and a column of codes can hold mail addresses today.
- **Generated columns become `DEFAULT`.** MariaDB writes their values into a dump, computed from the real ones.
- **Checks, partitions and computed unique keys are proposed to be dropped**, because invented values may not fit in them, and are refused while their columns are masked.
- **What a collation calls equal comes from the servers.** The rules in `src/collation.rs` were read from all collations of MySQL and MariaDB, and `make real` lets the server judge random values in each of them. Where the servers disagree, or two letters are equal in a way that a table cannot say, two spellings become two values: that can lose a row in a join and never breaks a key.
- **Text and mail addresses start with 15 invented letters, also where the real value is shorter.** So the same value is the same in a unique column and in any other.
- **All code is decided on by somebody.** What looks like a program without text can be one in JavaScript, or hold a comment for another server. Only a view can be proposed to be kept, because every word in it can be compared with a list.
- **Columns that follow each other share one rule**, made of all their collations in the plan. The first table in a dump could not know how the last one compares.
- **The plan remembers what it was made for**, as short marks with a salt, and only for what is copied or not decided yet: a mark confirms a guess. A plan written by hand has none, and the report says so.
- **Nothing is written before the run is complete.** In a pipe the result waits in a temporary file. A program that reads the pipe would otherwise load half a dump.
- **The databases `mysql` and `sys` are left out whole.** With their rows gone they would remove the accounts of the server that loads the result.

## Deviations

- **No `--dry-run`.** Nothing that exists is changed.
- **No `--quiet`.** What was copied has to be read, and all messages go to stderr.
- **`plan` exits 0 when it leaves decisions open.** It did what was asked, and `apply` refuses the plan.

## Done

- No marker in the result of a database with one in every kind of place, on each supported server and with each form of dump, and the result loads with all relations intact.
- Random unique values in every collation of the servers stay unique, also when columns with different collations follow each other.
- A join of `José` and `Jose` finds what it found before, in two character sets, when the columns follow each other.
- With everything kept, the result is the same byte for byte.
- A dump cut off at any byte never passes as complete.
- Every option, decision and exit code is documented and tested.
- The budgets are met.
