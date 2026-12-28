# Text in a definition

A `CREATE TABLE` holds more than names and types. This is every place in it where a text, a number or a word can stand, and what happens there. What is in no line of this list stops the run.

## In every definition

| Place | What happens |
|---|---|
| Names of databases, tables, columns, keys, constraints, partitions and tablespaces | They stay. A plan refers to them |
| SQL comments, `/* */`, `--` and `#` | Left out, unless `comments = "keep"` |
| Comments that a server runs, `/*!80023 ... */` | Read like everything else |

## In a column

| Place | What happens |
|---|---|
| Type, length, `UNSIGNED`, `NOT NULL` and other words without a value | They stay. An unknown word stops the run |
| List of an `ENUM` or `SET` | With `text` the values get other names in an order that only the key tells. With every other mask and with `keep` it stays, and the report names it |
| `CHARACTER SET`, `COLLATE` | One that a server has, or the run stops |
| `DEFAULT` with a value | Masked like the values. With `keep` it stays |
| `DEFAULT` with an expression | `default t.c` in the plan, when it holds a text or a number |
| `GENERATED ALWAYS AS` | `computed t.c` in the plan, when it holds a text or a number |
| `CHECK` | `check t.c` in the plan, always. Only `json_valid` of one column is known |
| `COMMENT` | Left out, unless `comments = "keep"` |
| `ON UPDATE` | Only the current time is known |
| `SRID`, `COLUMN_FORMAT`, `STORAGE`, `COMPRESSED` | Known with their own values. Another value is `options t.c` in the plan |
| Any other setting, such as `ENGINE_ATTRIBUTE` | `options t.c` in the plan |

## In a key or a constraint

| Place | What happens |
|---|---|
| Columns and lengths | They stay |
| An expression as a part | `key t.k` in the plan, when it holds a text or a number |
| A unique key with an expression, or with a generated column | When that is one column in small or capital letters, the column has to stay distinct. Otherwise `key t.k` in the plan |
| `COMMENT` | Left out, unless `comments = "keep"` |
| `USING`, `KEY_BLOCK_SIZE`, `WITH PARSER`, visibility, settings of a vector | Known with their own values. Another value is `options t.k` in the plan |
| Any other setting | `options t.k` in the plan |
| `FOREIGN KEY` | Its columns have to follow each other. After `ON DELETE` and `ON UPDATE` only the known rules pass |
| `CHECK` | `check t.k` in the plan, always |

## Behind the columns

| Place | What happens |
|---|---|
| `AUTO_INCREMENT` | It stays, and the README says so |
| `ENGINE`, `ROW_FORMAT`, `COMPRESSION`, `ENCRYPTION` and the other settings of a server that have a fixed set of values or a number | Known with those values. Another value is `options t` in the plan |
| `CONNECTION`, `DATA DIRECTORY`, `ENGINE_ATTRIBUTE` and any setting that is not known | `options t` in the plan |
| `COMMENT` | Left out, unless `comments = "keep"` |
| `PARTITION BY`, with everything in it | `partitions t` in the plan, always |
| `AS SELECT` | Stops the run |

## What the plan can say

A place in the plan is `keep` or `drop`. The plan proposes

- `drop` for a check, for partitions and for a unique key that is computed, because an invented value may not fit. `keep` is refused while a column that it is about is masked. Partitions by `HASH` and `KEY` take every value and are kept.
- `keep` for texts of at most two letters and numbers of at most four digits. The report names them.
- `DECIDE` for everything else.

A plan also has a mark for everything that can be kept: the type of each column with its list and its default, and the text of each piece of code. When one of these is not the same any more, `apply` stops. The marks are made with a random salt and are too short to find the text with.

A view that needs a view, a function or a table that is left out is left out too, and so is a trigger of such a table. `apply` refuses to keep one, because it could not be made again.
