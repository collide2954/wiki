# wiki

A wiki where writers edit the same page at the same time. It is built for
the size of a large public encyclopedia. The name of the project is not final.

The project is at an early step. The server saves a page and shows it.
The text of a page is Markdown, as the CommonMark specification 0.31.2
gives it, with wiki links, footnotes and tables. A link to a page that
does not exist is red, and a link to another site has an arrow.
Each page lists the pages that link to it.

A search box is at the top of each page, and it offers page titles as
you type. A saved page is in the search
results within a second. The index is in memory, and the server fills it
from the database when it starts.

More than one person can edit a page at the same time. Each editor sees
the text of the others as they type, with their names and selections.
The page looks rendered while you type, and the Markdown marks show only
on the line with the cursor. The Source button shows all the marks. The
server writes the changes each second, and saves a revision after 5
minutes without typing. Without JavaScript, the edit page is a plain form.

Each save makes a new revision with a short summary. A revision never
changes after it is saved. The history of a page shows a chart of its size
through time and a list of its revisions. Two revisions compare as a diff
of words.

A page has three columns. The contents are on the left, the text is in
the middle, and the notes are on the right. On a narrow screen they follow each
other in one column. The wiki serves its own open fonts, so a page looks
the same on each computer.

## Parts

| Folder | Contents |
|:--|:--|
| `crates/text` | The text model, with proofs by Verus |
| `crates/markdown` | The Markdown parser, with proofs by Verus of its scans |
| `crates/diff` | The word diff, with a proof by Verus of its edit script |
| `crates/render` | HTML output |
| `crates/store` | Pages and revisions in PostgreSQL |
| `crates/sync` | Live sessions, in which writers edit a page together |
| `crates/search` | Search over pages |
| `crates/server` | The HTTP server |
| `crates/cli` | The tool for operators |
| `web` | The editor module, in TypeScript |
| `xtask` | The checks of the project rules |
| `fuzz` | Fuzz targets |
| `docs` | The rule list and the map of checks |

## Requirements

- Rust, from `rustup`. The file `rust-toolchain.toml` sets the version.
- Nightly Rust, for the fuzz targets only.
- `just`, `cargo-deny`, `cargo-vet`, `cargo-llvm-cov`, `cargo-mutants`,
  `cargo-fuzz` and `ast-grep`.
- Node.js 24 or later.
- Vale 3.
- PostgreSQL 19, from Docker or installed on the machine.

`just verus-install` gets the pinned Verus release and checks its SHA-256.

## Run the server

```bash
just db
cargo run -p wiki-server
```

`just db` starts PostgreSQL 19 in Docker. With no Docker, it starts a local
PostgreSQL 19 with its data in `target/pgdata`. The server listens on
`127.0.0.1:8080`. `WIKI_ADDR` and `DATABASE_URL` change the settings.

## Checks

```bash
just ci
```

`just ci` runs each gate. The tests need `just db` first. `just quick` runs
the fast gates. `just selftest`
puts a fault into a copy of the repository for each gate and makes sure
that the gate fails. `CONTRIBUTING.md` gives the rules for a change.

## Rules

`docs/decisions.toml` holds each design rule of the project, with its
number. `docs/enforcement.toml` gives the checks for each rule. The build
fails when a rule of the current milestone has no check and no written
reason.

## License

The Apache License 2.0. See `LICENSE`.
