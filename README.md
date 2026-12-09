# figure

Compact code maps for AI agents. `figure` parses a Rust crate and prints, as plain text,
what an agent would otherwise learn by opening whole files: a module's purpose, file tree,
public API, what it wires up, what it depends on, the rules its tests guard, and the
hand-written "how to" recipes that live next to the code.

No AI and no network on the code path: each command parses the files live (the whole
58k-line crate it was tried on takes about 0.2 s) and exits. The one exception is a release
check: at most once a day a background `figure update --refresh` asks GitHub for the latest
release, and the next run says on stderr when a newer one is out (`FIGURE_NO_UPDATE_CHECK=1`
or `CI` turns it off; it never runs under `hook` or `mcp`).

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/rafalfigura/figure/main/install.sh | sh
```

Installs the latest release binary (Linux and macOS, x86_64 and arm64) to `~/.local/bin`,
after checking its sha256. `FIGURE_VERSION=v0.1.0` pins a version, `FIGURE_INSTALL_DIR`
picks the directory. `~/.local/bin` is often not on `PATH` in a fresh container; the script
prints the `export PATH=...` line when it is not. Releases also carry a Windows build
(`figure-x86_64-pc-windows-msvc.zip`). From source instead: `cargo install --git https://github.com/rafalfigura/figure`.

## Commands

The agent drills down in three levels: module (`map`, `deps`) -> symbol (`show`) -> the item's
lines, which `show` names as `file:start-end`. figure prints no source: the only way to the code
is through the contract first.

| Command | Answers |
| --- | --- |
| `figure map <path>` | Module manifest: purpose, shape, tree, public API, relations, dependencies, contracts, recipes, undocumented count. At crate level the API is one summary line (`--only api` lists it). `--budget N` caps the API, relations and contracts at N characters (default 8000, `0` for all); what is cut says which `figure map` shows it. `--depth N`, `--fields`, `--private`. |
| `figure show <symbol>` | One item or module: its `file:start-end`, doc, signature, fields, methods with their lines, relations, who wires, uses and calls it. Over 12 fields collapse to a count (`--fields` lists them). On a miss: the closest names. |
| `figure find <text>` | Every source line containing the text (string literals, doc comments, calls into dependencies, macro arguments), with the item around it and its `start-end`. All lowercase matches any case. |
| `figure howto [topic]` | Lists `# How to ...` recipes, or prints one with every link resolved to `file:line`. Alias: `figure out [topic]` (`figure out trap`). |
| `figure deps <path>` | What a module depends on (tree with file counts and symbols); `--reverse` for who uses it, with `file:line`. |
| `figure check [path]` | Files without a module doc, undocumented public items, broken doc links. `--strict` exits 1 on any. `--changed [REF]` checks only what changed since a git revision (default `HEAD`). |
| `figure mcp` | Serves `map`, `deps`, `show`, `find`, `howto` and `check` as MCP tools on stdin/stdout; each takes an optional `root` (see [For agents](#for-agents)). |
| `figure init claude` | Adds figure's hooks to `.claude/settings.json`: a `SessionStart` install, the guard and the stop check. Running it again changes nothing. |
| `figure update` | Installs the latest release over the running binary (sha256 checked, needs `curl` and `tar`). `--check` only says whether one is out; `--force` reinstalls. Alias: `figure autoupdate`. |
| `figure hook guard\|stop` | Answers a Claude Code hook: JSON on stdin, exit 2 with a message to block (see [For agents](#for-agents)). |

`<path>` is a directory, a `.rs` file, or a module path (`crate::commands`, `commands::howto`).
`<symbol>` is `Section`, `Section::recipe_topic`, `howto::collect` or `crate::howto::collect`.
`--root <dir>` points at the crate when running from elsewhere. Exit codes: 0 ok,
1 findings under `--strict`, 2 usage error (also for a path argument that does not exist).
Printed paths work from the directory figure runs in (`crates/model/src/lib.rs:6-7`).

### Workspaces

From a Cargo workspace root (a `Cargo.toml` with `[workspace]`), figure reads every member:
`map .` lists the members with their purpose, size and which members each uses; `show`
finds a name in whichever member defines it and lists who in other members uses it;
`howto`, `find` and `check` (also `--changed`) cover all members in one run. Inside a member,
`show` of a name the member only imports answers from the member that defines it, `howto`
falls back to the other members, and `deps --reverse` adds the other members that use the
module. `map` and `deps` take a path into a member.

figure is run on itself. Abridged output of `figure map src/commands`:

```
$ figure map src/commands
MODULE        crate::commands   src/commands/  7 files · 1450 lines · rust
PURPOSE       One module per CLI command; each returns the text to print.
SHAPE         star: 4 parts -> howto, links, no other sibling imports, no cycles

TREE
  check  `figure check [path] [--strict] [--changed [REF]]`: documentation gaps and broken links, ...
  deps   `figure deps <path> [--depth N] [--reverse]`: what a module depends on, or who depends on it.
  howto  `figure howto [topic]`: list recipes, or print one with its links resolved.
  ...

PUBLIC API
## check.rs
  struct Report
      What `check` found.
  fn run(index: &Index, scope: &ModPath, changes: Option<&ChangeSet>) -> Report
      Checks module docs, public item docs and doc links under `scope`.
...
```

A small fixture crate with golden output for every command lives in
[`examples/rust`](examples/rust/README.md).

## Documenting code for figure

figure only extracts; the quality of its output is the quality of your docs. The
convention is plain rustdoc, so the same comments render in `cargo doc`.

Must be documented:

1. Every file: a first `//!` sentence saying what it is.
2. Every `pub` item: a first `///` sentence saying what it does.
3. Every `#[test]` that guards a rule: a `///` line stating the rule.

Optional sections in a `//!` doc:

| Heading | Used for |
| --- | --- |
| `# How to <task>` | a recipe, printed by `figure howto <task>` or `figure out <task>` (`add a command`, `add a language`) |
| `# Invariants` | listed under CONTRACTS in `map` |
| `# Data flow`, `# Gotchas`, anything else | listed in `map`, printed by `show <module>` |

Links use rustdoc intra-doc syntax (``[`Section`]``, ``[`crate::docs::Section`]``) and are
checked by `figure check`. In recipes a bare name must resolve inside the crate. The line
`Example to copy: [`Section`]` also prints the example's file and size.
`#[doc(hidden)]` marks an item as intentionally undocumented; figure skips it.

In a recipe, `[[src/app.rs]]` links a file and `[[howto:add a command]]` another recipe.

## Run it automatically

`figure check --changed` checks only what changed since a git revision (default `HEAD`,
including staged, unstaged and untracked files): new files need a `//!` line, and public
items that are new or whose signature changed need a `///` line. Existing gaps are not
reported, so you can turn it on in an old codebase today and document the backlog later.
With `--strict` it exits 1 when anything is missing, which makes it a gate:

```
$ figure check --changed --strict
since HEAD    2 files changed (1 new)
module docs   0 of 1 new files
  missing: src/extra.rs
public items  1 of 3 new or changed documented
  missing: src/extra.rs:1 struct Extra
           src/lib.rs:8 fn fresh
...
```

Pick where it runs:

**On every commit** (git pre-commit hook):

```sh
printf '#!/bin/sh\nexec figure check --changed --strict\n' > .git/hooks/pre-commit
chmod +x .git/hooks/pre-commit
```

**On every `cargo test`**, like any other test (needs `figure` on `PATH`):

```rust
// tests/docs.rs
/// New or changed public API is documented.
#[test]
fn new_api_documented() {
    let out = std::process::Command::new("figure")
        .args(["check", "--changed", "--strict"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("figure is installed");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
}
```

**Before an AI agent finishes**: the Claude Code plugin (see [For agents](#for-agents)) runs
`figure hook stop`, which blocks the agent once while files it touched in this session have
undocumented new API. Work left uncommitted before the session is not its to document.

**In CI**, against the branch the PR targets: `figure check --changed origin/main --strict`
(fetch enough history for that revision to exist).

## figure.toml (optional)

Only what cannot be inferred from the code:

```toml
# A project's own registration call, shown as a relation: `plugin::build registers Widget`.
[[relations]]
call = "register::<$T>"
name = "registers"

[docs]
fact_prefixes = ["YAML"]   # `/// YAML: ...` lines are shown under items in `map`

# Macros defined elsewhere that make items, and the kind of item each argument name becomes
# (`typed_ids! { InstanceId, EntityId }` -> two structs). A `macro_rules!` in the package whose
# expansion declares `struct $name` (or enum, type, ...) is recognised without this.
[macros]
typed_ids = "struct"

# JavaScript / TypeScript: where the sources are. Default: the first of src/, source/, lib/,
# else the package root (node_modules, dist, coverage and test directories are skipped).
source = "app"
```

The bevy relation pack (systems, observers, resources, plugins, events, states, and
labels such as `component`) switches on when `bevy` is a dependency in `Cargo.toml`.

## For agents

### Claude Code: install the plugin

```sh
curl -fsSL https://raw.githubusercontent.com/rafalfigura/figure/main/install.sh | sh   # the hooks and the MCP server run `figure`
claude plugin marketplace add rafalfigura/figure       # or a local checkout: /path/to/figure
claude plugin install figure@figure                    # --scope project|local for one project
```

The plugin (in `plugin/`) adds, with no per-project setup:

- **MCP tools** `map`, `deps`, `show`, `find`, `howto`, `check`. Agents prefer a dedicated tool to a
  shell command, and the server's instructions, which Claude Code puts in the system prompt,
  give the reading order below.
- **`figure hook guard`** before every `Read`, `Grep` and `Bash` call. It blocks raw reads of
  the crate's source and says what answers the same question:
  - a whole-file `Read` (or `cat`, `head`, `less`) of a file over 100 lines gets the file's
    items with their lines, to Read just one;
  - `sed -n 40,80p src/a.rs` gets the equivalent Read and the items in those lines;
  - a grep whose pattern is only symbols figure knows (`fn spawn\|Harm::new(`) gets
    `figure show` (who uses and calls it) or `figure deps --reverse` for a module.

  Each path finds its own package, so the guard works from a workspace root too, and the
  commands it suggests work from the agent's directory. Long item lists collapse methods
  under their type and stop after 30 lines.

  Everything else passes: text searches, case-insensitive greps, greps of piped output, a
  Read with `offset`/`limit`, and every call outside a Rust crate.
- **`figure hook stop`**, the documentation gate above, for every package the session touched.

Without the plugin, `figure init claude` writes the same hooks into the repository's
`.claude/settings.json`, with a `SessionStart` hook that installs figure when it is missing.

### Other agents, or no plugin

MCP clients run `figure mcp` from the project directory (`{"command": "figure", "args": ["mcp"]}`).
Agents that only have a shell get the same reading order from the project's `CLAUDE.md` /
`AGENTS.md`:

```
## Exploring code: use figure, top down
figure replaces cat, sed, head and grep for reading Rust source. Work top down and go one
level deeper only when the level above cannot answer your question.

1. Connections. `figure map <dir>`: purpose, tree, shape, public API, relations.
   `figure deps <dir>` (`--reverse`): what it uses and who uses it.
   Answers: where does this live, what talks to what, what does a change touch.
2. Contracts. `figure show <symbol>` (or a module): signature, doc, fields, methods,
   who wires, uses and calls it. `figure howto <topic>` (or `figure out <topic>`) before adding anything; follow the recipe.
   Answers: what does it do, how do I call or extend it.
3. Code. `show` names the item's lines (`src/docs.rs:3-12`). Only when step 2 left a
   question the doc does not answer, or to edit it, read that range of the file, not the
   whole file.

- Before each call, know the question it answers; stop when it is answered.
- Output is compact and says what it cut and how to see it: do not pipe it through head,
  sed or grep.
- Reading the code of more than ~3 items for one task means you are reading, not navigating:
  go back to `map`, `deps` and `show`.
- For text that is not a symbol (a string literal, a log message): `figure find <text>`.
- After a change, run `figure check --changed`.
```

### Measuring it

`scripts/usage.py [project]` reads the project's Claude Code transcripts and counts, per
session, figure calls against raw source reads (whole-file Reads, `cat`/`sed`/`grep` of `.rs`
files) and guard blocks. Run it before and after a change to how agents are set up.

## Limits

- Rust and TypeScript/JavaScript (`package.json` projects with a `src/` directory; docs are JSDoc, `export` means public). Other languages plug in behind `LanguageAdapter` (`figure howto add a language`).
- TypeScript names: modules print as `store/cart`, methods as `Cart.add`; queries accept `::`, `/` and `.`. tsconfig/jsconfig `paths` and `baseUrl` and `package.json` `imports` aliases are followed.
- TypeScript gaps: `namespace` blocks and test files (`*.test.ts`) are not indexed; a monorepo root is not one project (point `--root` at a package). The agent grep guard matches identifiers only, not `Cart.add`.
- Resolution is syntactic: macros are not expanded (items an item-level macro call makes are
  found when its `macro_rules!` declares them from a metavariable, or `figure.toml` says so),
  and paths are resolved
  from `use` declarations and module layout, not by the compiler. `called by` lists path
  calls (`helper()`, `Type::new()`, `Self::new()`); calls through a receiver (`x.push()`)
  need types and are not listed. Methods of trait impls are not items.
- Files under `src/bin/` are not indexed.

## Development

```sh
cargo test                                  # unit, CLI and golden tests
FIGURE_BLESS=1 cargo test --test golden     # regenerate expected outputs, then review the diff
cargo run -- check --strict                 # figure checks its own docs
```

A language counts as supported when its golden suite on `examples/<language>/` passes.

## License

MIT
