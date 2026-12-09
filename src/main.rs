//! figure: compact, extracted code maps for AI agents.
//!
//! Each command finds the crate, parses its sources live, prints plain text and exits.

mod agent;
mod aliases;
mod changes;
mod commands;
mod docs;
mod generated;
mod graph;
mod index;
mod lang;
mod model;
mod open;
mod project;
mod relations;
mod render;
mod resolve;
mod update;
mod workspace;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};

use crate::open::{open, scope};
use crate::resolve::Found;

#[derive(Parser)]
#[command(
    name = "figure",
    version,
    about = "Compact code maps for AI agents: modules, symbols, recipes, dependencies.",
    after_help = "Run from a package, inside one, or from a Cargo workspace root (commands then \
cover every member).\n\nInstall: install.sh puts the binary in ~/.local/bin, which a fresh \
container may not have on PATH: export PATH=\"$HOME/.local/bin:$PATH\". \
`figure init claude` wires figure into a repository's .claude/settings.json."
)]
struct Cli {
    /// Package root (the directory with Cargo.toml), or a workspace root. Default: found from
    /// the path argument or the current directory.
    #[arg(long, global = true)]
    root: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Module manifest: purpose, tree, public API, relations, dependencies, contracts, recipes.
    /// At a workspace root: the members, what they use and their recipes.
    Map {
        /// A directory, a source file, or a module path (crate::traps).
        path: String,
        /// How many levels of submodules to include.
        #[arg(long, default_value_t = 1)]
        depth: usize,
        /// Show struct fields, enum variants and trait members.
        #[arg(long)]
        fields: bool,
        /// Include private items (and `pub(crate)` ones at crate level).
        #[arg(long)]
        private: bool,
        /// Print only one section; `api` also lists a whole crate's public API.
        #[arg(long, value_enum)]
        only: Option<Section>,
        /// Characters the API, relations and contracts may print; what is cut says how to
        /// see it. 0 prints everything.
        #[arg(long, default_value_t = commands::map::DEFAULT_BUDGET)]
        budget: usize,
    },
    /// One symbol or module: its lines, doc, signature, fields, methods, relations, users.
    /// In a workspace, other members are searched when this one only imports the name.
    Show {
        /// `Harm`, `Harm::new`, `traps::register`, `crate::traps`, or a path on disk.
        symbol: String,
        /// List every field, however many.
        #[arg(long)]
        fields: bool,
    },
    /// Where a text occurs (identifiers, string literals, doc comments, calls into
    /// dependencies, macro arguments), with the item around each hit and its file:start-end.
    Find {
        /// The text; all lowercase matches any case.
        text: String,
    },
    /// List `# How to ...` recipes, or print one with its links checked.
    #[command(visible_alias = "out")]
    Howto {
        /// Words of the recipe topic, e.g. `trap` or `add a trap`.
        topic: Vec<String>,
    },
    /// What a module depends on, or with --reverse, who depends on it (other workspace
    /// members included).
    Deps {
        path: String,
        #[arg(long, default_value_t = 1)]
        depth: usize,
        #[arg(long)]
        reverse: bool,
    },
    /// Serve the commands as MCP tools on stdin/stdout (for agents; see the plugin in plugin/).
    Mcp,
    /// Answer a Claude Code hook: JSON on stdin; exit 2 with a message blocks the call.
    Hook {
        #[arg(value_enum)]
        hook: agent::Hook,
    },
    /// Wire figure into an agent's settings in this repository.
    Init {
        #[arg(value_enum)]
        agent: agent::init::Agent,
    },
    /// Files without a module doc, undocumented public items, broken doc links. At a
    /// workspace root: every member.
    Check {
        /// Limit the check to one module (default: the whole package).
        path: Option<String>,
        /// Exit with status 1 when anything is found.
        #[arg(long)]
        strict: bool,
        /// Only check what changed since a git revision (default HEAD): new files need a
        /// module doc, new or re-signed public items need a doc.
        #[arg(long, value_name = "REF", num_args = 0..=1, default_missing_value = "HEAD")]
        changed: Option<String>,
    },
    /// Install the latest release over this binary. Other commands say, at most once a day
    /// on stderr, when one is out (FIGURE_NO_UPDATE_CHECK=1 turns that off).
    #[command(visible_alias = "autoupdate")]
    Update {
        /// Only say whether a newer release is out.
        #[arg(long)]
        check: bool,
        /// Reinstall even when this is the latest release.
        #[arg(long)]
        force: bool,
        /// Refresh the cached latest version and exit (what the background check runs).
        #[arg(long, hide = true)]
        refresh: bool,
    },
}

/// A section `map --only` prints.
#[derive(ValueEnum, Clone, Copy)]
enum Section {
    /// The public API, at any level.
    Api,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if !matches!(
        cli.command,
        Command::Hook { .. } | Command::Mcp | Command::Update { .. }
    ) && let Some(notice) = update::notice()
    {
        eprint!("{notice}");
    }
    if let Command::Hook { hook } = cli.command {
        let (code, message) = agent::run(hook);
        eprint!("{message}");
        return ExitCode::from(code);
    }
    match run(cli) {
        Ok((text, code)) => {
            print!("{text}");
            ExitCode::from(code)
        }
        Err(e) => {
            eprintln!("figure: {e}");
            ExitCode::from(2)
        }
    }
}

fn run(cli: Cli) -> Result<(String, u8), String> {
    let hint = match &cli.command {
        Command::Map { path, .. } | Command::Deps { path, .. } => Some(path.as_str()),
        Command::Show { symbol, .. } => Some(symbol.as_str()),
        Command::Check { path, .. } => path.as_deref(),
        Command::Howto { .. } | Command::Find { .. } => None,
        Command::Mcp => {
            agent::mcp::serve(cli.root.as_deref())?;
            return Ok((String::new(), 0));
        }
        Command::Init { agent } => return Ok((agent::init::run(*agent)?, 0)),
        Command::Update {
            check,
            force,
            refresh,
        } => {
            if *refresh {
                update::refresh();
                return Ok((String::new(), 0));
            }
            return Ok((update::run(*check, *force)?, 0));
        }
        Command::Hook { .. } => return Err("figure hook runs from main".into()),
    };
    let at = open(cli.root.as_deref(), hint)?;
    Ok(match cli.command {
        Command::Map {
            path,
            depth,
            fields,
            private,
            only,
            budget,
        } => {
            if at.home.is_none()
                && let Some(ws) = &at.workspace
            {
                let target = Path::new(&path).canonicalize().ok();
                if target.as_deref() != Some(ws.root.as_path()) {
                    at.home("map")?;
                }
                let others = at.others();
                let all: Vec<&index::Index> = others.iter().collect();
                let text = commands::members::overview(ws, &ws.shown_root(&at.cwd), &all);
                return Ok((text, 0));
            }
            let index = at.home("map")?;
            let scope = scope(index, &path)?;
            let opts = commands::map::Options {
                depth,
                fields,
                private,
                only_api: matches!(only, Some(Section::Api)),
                budget,
            };
            (commands::map::run(index, &scope, &opts), 0)
        }
        Command::Show { symbol, fields } => {
            let on_disk = Path::new(&symbol).exists();
            if let Some(index) = &at.home
                && on_disk
                && let Some(m) = index.module_for_path(Path::new(&symbol))
            {
                return Ok((commands::show::run(index, &Found::Module(m), fields), 0));
            }
            if lang::is_source_file(&symbol) && !on_disk {
                return Err(format!("{symbol}: no such file or directory"));
            }
            let others = at.others();
            (
                commands::lookup::show(at.home.as_ref(), &others, &symbol, fields)?,
                0,
            )
        }
        Command::Find { text } => {
            let others = at.others();
            let all: Vec<&index::Index> = at.home.iter().chain(&others).collect();
            (commands::find::run(&all, &text), 0)
        }
        Command::Howto { topic } => {
            let topic = (!topic.is_empty()).then(|| topic.join(" "));
            match &at.home {
                Some(index) if at.workspace.is_none() => {
                    (commands::howto::run(index, topic.as_deref())?, 0)
                }
                Some(index) => match commands::howto::run(index, topic.as_deref()) {
                    Ok(text) if topic.is_some() => (text, 0),
                    _ => {
                        let others = at.others();
                        let all: Vec<&index::Index> =
                            Some(index).into_iter().chain(&others).collect();
                        (commands::members::howto(&all, topic.as_deref())?, 0)
                    }
                },
                None => {
                    let others = at.others();
                    let all: Vec<&index::Index> = others.iter().collect();
                    (commands::members::howto(&all, topic.as_deref())?, 0)
                }
            }
        }
        Command::Deps {
            path,
            depth,
            reverse,
        } => {
            let index = at.home("deps")?;
            let scope = scope(index, &path)?;
            let mut text = commands::deps::run(index, &scope, depth, reverse);
            if reverse && at.workspace.is_some() {
                let others = at.others();
                let all: Vec<&index::Index> = others.iter().collect();
                text.push_str(&commands::members::reverse_text(index, &all, &scope));
            }
            (text, 0)
        }
        Command::Check {
            path,
            strict,
            changed,
        } => {
            let Some(index) = &at.home else {
                let others = at.others();
                let all: Vec<&index::Index> = others.iter().collect();
                let (text, findings) = commands::members::check(&all, changed.as_deref())?;
                return Ok((text, u8::from(strict && findings)));
            };
            let scope = match path {
                Some(p) => scope(index, &p)?,
                None => Vec::new(),
            };
            let changes = changed
                .map(|base| changes::since(index, &base))
                .transpose()?;
            let report = commands::check::run(index, &scope, changes.as_ref());
            (report.text, u8::from(strict && report.findings))
        }
        Command::Mcp | Command::Hook { .. } | Command::Init { .. } | Command::Update { .. } => {
            unreachable!("handled before indexing")
        }
    })
}
