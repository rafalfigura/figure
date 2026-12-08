//! Finding what a command runs on: the package and the workspace around `--root`, the path
//! argument or the current directory, and the module a path argument names.

use std::path::{Path, PathBuf};

use crate::index::Index;
use crate::model::ModPath;
use crate::workspace::{self, Workspace};
use crate::{lang, project};

/// The package a command runs in, the workspace around it, or both.
pub struct Place {
    /// The package around the starting point, indexed, paths shown from `cwd`.
    pub home: Option<Index>,
    pub workspace: Option<Workspace>,
    /// Where the user stands.
    pub cwd: PathBuf,
}

impl Place {
    /// Every workspace member except `home`, indexed; empty outside a workspace.
    pub fn others(&self) -> Vec<Index> {
        let skip = self.home.as_ref().map(|h| h.project.root.as_path());
        self.workspace
            .as_ref()
            .map(|ws| ws.indexes(&self.cwd, skip))
            .unwrap_or_default()
    }

    /// The package, or an error naming the members to choose from.
    pub fn home(&self, what: &str) -> Result<&Index, String> {
        self.home.as_ref().ok_or_else(|| match &self.workspace {
            Some(ws) => format!(
                "{what} needs a package; pass a path inside one of the {} members (figure map {} lists them)",
                ws.members.len(),
                ws.shown_root(&self.cwd)
            ),
            None => no_project(),
        })
    }
}

fn no_project() -> String {
    format!("no {} found (use --root)", project::manifest_names())
}

/// Finds the package (from `root`, the path argument `hint`, or the current directory) and
/// the workspace around it, and indexes the package.
pub fn open(root: Option<&Path>, hint: Option<&str>) -> Result<Place, String> {
    let cwd = std::env::current_dir().map_err(|e| format!("no current directory: {e}"))?;
    if let Some(r) = root.filter(|r| !r.exists()) {
        return Err(format!("--root {}: no such directory", r.display()));
    }
    let start = match root {
        Some(r) => r.to_path_buf(),
        None => hint
            .map(PathBuf::from)
            .filter(|p| p.exists())
            .unwrap_or_else(|| cwd.clone()),
    };
    let found = workspace::locate(&start);
    if found.package.is_none() && found.workspace.is_none() {
        return Err(no_project());
    }
    let home = match found.package {
        Some(dir) => {
            let mut index = Index::build(project::load(&dir)?)?;
            index.see_from(&cwd);
            Some(index)
        }
        None => None,
    };
    Ok(Place {
        home,
        workspace: found.workspace,
        cwd,
    })
}

/// A path on disk (from the current directory, else from the package root) or a module
/// path -> a module of the index. A path that looks like a file
/// or directory but does not exist is an error, not an empty module.
pub fn scope(index: &Index, arg: &str) -> Result<ModPath, String> {
    let in_root = index.project.root.join(arg);
    let path = if Path::new(arg).exists() {
        Path::new(arg)
    } else {
        in_root.as_path()
    };
    if path.exists() {
        return index
            .module_for_path(path)
            .ok_or_else(|| format!("{arg} is not a module of package {}", index.project.name));
    }
    if let Some(module) = index.module_named(arg) {
        return Ok(module);
    }
    if looks_like_path(arg) {
        Err(format!("{arg}: no such file or directory"))
    } else {
        Err(format!("no module or path named {arg}"))
    }
}

/// True for `src/x`, `./x`, `x.rs`: words a user means as a path.
pub fn looks_like_path(arg: &str) -> bool {
    arg.contains(['/', '\\']) || arg.starts_with('.') || lang::is_source_file(arg)
}
