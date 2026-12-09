//! Cargo workspaces and git worktrees: commands run from a workspace root, inside a member,
//! or from a git hook, on small workspaces written to a temporary directory.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn figure(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_figure"))
        .env("FIGURE_NO_UPDATE_CHECK", "1")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("figure runs")
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .env_remove("GIT_DIR")
        .env_remove("GIT_INDEX_FILE")
        .status()
        .expect("git runs")
        .success();
    assert!(ok, "git {}", args.join(" "));
}

/// A workspace with members `model` (defines `EntityRef`, a recipe, an undocumented
/// `legacy`) and `command` (uses `model::EntityRef`), written below a fresh directory.
pub fn workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("figure-ws-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let files: &[(&str, &str)] = &[
        ("Cargo.toml", "[workspace]\nmembers = [\"crates/*\"]\n"),
        (
            "crates/model/Cargo.toml",
            "[package]\nname = \"model\"\nversion = \"0.1.0\"\n",
        ),
        (
            "crates/model/src/lib.rs",
            "//! The data model.\n//!\n//! # How to add an entity\n//! Copy [`EntityRef`].\n\n\
             /// A reference to an entity.\npub struct EntityRef(pub u32);\n\n\
             impl EntityRef {\n    /// The raw id.\n    pub fn raw(&self) -> u32 {\n        self.0\n    }\n}\n\n\
             pub fn legacy() {}\n",
        ),
        (
            "crates/command/Cargo.toml",
            "[package]\nname = \"command\"\nversion = \"0.1.0\"\n\n[dependencies]\nmodel = { path = \"../model\" }\n",
        ),
        (
            "crates/command/src/lib.rs",
            "//! Commands on the model.\n\nuse model::EntityRef;\n\n\
             /// Deletes `e`.\npub fn delete(e: EntityRef) -> u32 {\n    e.raw()\n}\n",
        ),
    ];
    for (path, body) in files {
        let path = dir.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }
    dir
}

/// `check --changed` inside a git hook of a worktree (`GIT_DIR` set, no work tree) compares
/// the right files: an untouched member reports no change, not every file as new.
#[test]
fn changed_ignores_hook_git_dir() {
    let repo = workspace("gitdir");
    git(&repo, &["init", "-q"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "base"]);
    let tree = repo.with_file_name(format!(
        "{}-tree",
        repo.file_name().unwrap().to_string_lossy()
    ));
    let _ = fs::remove_dir_all(&tree);
    git(&repo, &["worktree", "add", "-q", tree.to_str().unwrap()]);
    let git_dir = String::from_utf8(
        Command::new("git")
            .args(["rev-parse", "--absolute-git-dir"])
            .current_dir(&tree)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_figure"))
        .env("FIGURE_NO_UPDATE_CHECK", "1")
        .args([
            "check",
            "--changed",
            "HEAD",
            "--strict",
            "--root",
            "crates/model",
        ])
        .current_dir(&tree)
        .env("GIT_DIR", git_dir.trim())
        .env("GIT_INDEX_FILE", format!("{}/index", git_dir.trim()))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(
        text(&out).contains("no source files changed"),
        "{}",
        text(&out)
    );
    git(
        &repo,
        &["worktree", "remove", "--force", tree.to_str().unwrap()],
    );
    fs::remove_dir_all(repo).unwrap();
}

/// Runs figure in `dir` with `stdin`: (exit code, stdout + stderr).
fn piped(dir: &Path, args: &[&str], stdin: &str) -> (i32, String) {
    use std::io::Write;
    let mut child = Command::new(env!("CARGO_BIN_EXE_figure"))
        .env("FIGURE_NO_UPDATE_CHECK", "1")
        .args(args)
        .current_dir(dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("figure runs");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    (out.status.code().unwrap_or(-1), text(&out))
}

/// From the workspace root every command answers: the overview lists members, `show`
/// finds a name in the member that defines it, `check`, `howto` and `find` cover all
/// members, and paths are typed from the root.
#[test]
fn commands_from_workspace_root() {
    let ws = workspace("root");
    let map = figure(&ws, &["map", "."]);
    assert_eq!(map.status.code(), Some(0), "{}", text(&map));
    assert!(
        text(&map).contains("2 members") && text(&map).contains("command  model"),
        "{}",
        text(&map)
    );
    let show = text(&figure(&ws, &["show", "EntityRef"]));
    assert!(show.contains("crates/model/src/lib.rs:6-7"), "{show}");
    assert!(
        show.contains("fn EntityRef::raw(&self) -> u32   10-13"),
        "{show}"
    );
    assert!(
        show.contains("command  crates/command/src/lib.rs:3"),
        "{show}"
    );
    let miss = text(&figure(&ws, &["show", "Entityref"]));
    assert!(miss.contains("close: EntityRef (model)"), "{miss}");
    let check = figure(&ws, &["check", "--strict"]);
    assert_eq!(check.status.code(), Some(1));
    assert!(
        text(&check).contains("crates/model/src/lib.rs:16 fn legacy"),
        "{}",
        text(&check)
    );
    assert!(
        text(&figure(&ws, &["howto"])).contains("add an entity  crates/model/src/lib.rs:3 (model)")
    );
    let find = text(&figure(&ws, &["find", "e.raw"]));
    assert!(
        find.contains("crates/command/src/lib.rs") && find.contains("fn delete 5-8"),
        "{find}"
    );
    let deps = text(&figure(&ws, &["deps", "crates/model/src", "--reverse"]));
    assert!(
        deps.contains("command  crates/command/src/lib.rs:3"),
        "{deps}"
    );
    let missing = figure(&ws, &["map", "crates/model/src/nope.rs"]);
    assert_eq!(missing.status.code(), Some(2), "{}", text(&missing));
    fs::remove_dir_all(ws).unwrap();
}

/// Inside a member, `show` of a name it only imports answers from the member that defines
/// it, with paths typed from where the user stands.
#[test]
fn show_follows_imports_to_members() {
    let ws = workspace("follow");
    let show = text(&figure(&ws.join("crates/command"), &["show", "EntityRef"]));
    assert!(show.starts_with("crate model (../model)"), "{show}");
    assert!(show.contains("../model/src/lib.rs:6-7"), "{show}");
    fs::remove_dir_all(ws).unwrap();
}

/// The guard finds the package from the file, not from `cwd`: from the workspace root a
/// whole-file read and a symbol grep are blocked, with commands that work from the root.
#[test]
fn guard_works_from_workspace_root() {
    let ws = workspace("guard");
    let mut big = String::from("//! Big.\n");
    for n in 0..40 {
        big.push_str(&format!(
            "/// T.\npub struct T{n};\nimpl T{n} {{\n    /// A.\n    pub fn a(&self) {{}}\n}}\n"
        ));
    }
    fs::write(ws.join("crates/model/src/big.rs"), big).unwrap();
    let call = |tool: &str, input: serde_json::Value| {
        let payload = serde_json::json!({ "tool_name": tool, "cwd": ws, "tool_input": input });
        piped(&ws, &["hook", "guard"], &payload.to_string())
    };
    let (code, msg) = call(
        "Read",
        serde_json::json!({ "file_path": "crates/model/src/big.rs" }),
    );
    assert_eq!(code, 2, "{msg}");
    assert!(msg.contains("figure map crates/model/src/big.rs"), "{msg}");
    assert!(msg.contains("impl T0: 1 method 5-6"), "{msg}");
    assert!(
        msg.contains("more: figure map crates/model/src/big.rs"),
        "{msg}"
    );
    let (code, msg) = call(
        "Bash",
        serde_json::json!({ "command": "grep -rn \"fn raw\" crates" }),
    );
    assert_eq!(code, 2, "{msg}");
    assert!(msg.contains("figure show raw"), "{msg}");
    let (code, _) = call(
        "Bash",
        serde_json::json!({ "command": "grep -rn \"not a symbol here\" ." }),
    );
    assert_eq!(code, 0);
    fs::remove_dir_all(ws).unwrap();
}

/// `hook stop` run from the workspace root checks the member the session edited.
#[test]
fn stop_checks_members_from_root() {
    let ws = workspace("stop");
    git(&ws, &["init", "-q"]);
    git(&ws, &["add", "."]);
    git(&ws, &["commit", "-q", "-m", "base"]);
    let lib = ws.join("crates/command/src/lib.rs");
    let edited = fs::read_to_string(&lib).unwrap() + "pub fn fresh() {}\n";
    fs::write(&lib, edited).unwrap();
    let transcript = ws.join("transcript.jsonl");
    let edit = serde_json::json!({ "message": { "content": [{ "type": "tool_use", "name": "Edit", "input": { "file_path": lib.canonicalize().unwrap() } }] } });
    fs::write(&transcript, format!("{edit}\n")).unwrap();
    let payload =
        serde_json::json!({ "cwd": ws, "stop_hook_active": false, "transcript_path": transcript });
    let (code, msg) = piped(&ws, &["hook", "stop"], &payload.to_string());
    assert_eq!(code, 2, "{msg}");
    assert!(msg.contains("fn fresh") && !msg.contains("legacy"), "{msg}");
    fs::remove_dir_all(ws).unwrap();
}

/// Names passed to a macro whose `macro_rules!` makes structs, or that `figure.toml`
/// declares, are items `show` finds.
#[test]
fn macro_made_items() {
    let ws = workspace("macros");
    let lib = "//! Ids.\n\nmacro_rules! typed_ids {\n    ($($n:ident),*) => { $(pub struct $n(pub u64);)* };\n}\n\n\
               typed_ids! { InstanceId, EntityId }\n\nextern_ids!(LayerId);\n";
    fs::write(ws.join("crates/model/src/lib.rs"), lib).unwrap();
    let show = text(&figure(&ws, &["show", "InstanceId"]));
    assert!(
        show.contains("crates/model/src/lib.rs:7-7") && show.contains("from typed_ids!"),
        "{show}"
    );
    assert_eq!(figure(&ws, &["show", "LayerId"]).status.code(), Some(2));
    fs::write(
        ws.join("crates/model/figure.toml"),
        "[macros]\nextern_ids = \"struct\"\n",
    )
    .unwrap();
    assert!(text(&figure(&ws, &["show", "LayerId"])).contains("struct LayerId"));
    fs::remove_dir_all(ws).unwrap();
}

/// MCP tools take a `root`, and `figure init claude` writes the hooks once.
#[test]
fn mcp_root_and_init() {
    let ws = workspace("mcp");
    let call = serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "map", "arguments": { "path": "src", "root": "crates/model", "only_api": true } } });
    let (_, out) = piped(&ws, &["mcp"], &format!("{call}\n"));
    assert!(out.contains("struct EntityRef"), "{out}");
    let first = text(&figure(&ws, &["init", "claude"]));
    assert!(
        first.contains("added SessionStart, PreToolUse, Stop hooks"),
        "{first}"
    );
    let settings = fs::read_to_string(ws.join(".claude/settings.json")).unwrap();
    assert!(
        settings.contains("figure hook guard") && settings.contains("install.sh"),
        "{settings}"
    );
    assert!(text(&figure(&ws, &["init", "claude"])).contains("nothing changed"));
    fs::remove_dir_all(ws).unwrap();
}
