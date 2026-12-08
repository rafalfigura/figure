//! Workspaces: a root manifest that lists member packages (a Cargo `[workspace]`).
//!
//! From the workspace root every command looks at all members; from inside a member, `show`,
//! `howto` and `deps --reverse` also look at the other members when the answer lies there.
//! Which directories are members is the language adapter's call.

use std::path::{Path, PathBuf};

use rayon::prelude::*;

use crate::index::Index;
use crate::{lang, project};

/// A workspace root and its member packages.
pub struct Workspace {
    pub root: PathBuf,
    /// Member package directories, absolute and sorted.
    pub members: Vec<PathBuf>,
}

/// Where a command stands: the package around a path, and the workspace around that.
pub struct Location {
    /// The nearest package at or above the path, unless a workspace root comes first.
    pub package: Option<PathBuf>,
    pub workspace: Option<Workspace>,
}

/// Looks up from `start` for the package and the workspace it belongs to.
pub fn locate(start: &Path) -> Location {
    let Ok(start) = start.canonicalize() else {
        return Location {
            package: None,
            workspace: None,
        };
    };
    let mut package = None;
    let mut workspace = None;
    let mut dir = Some(if start.is_file() {
        start.parent().map_or(start.clone(), Path::to_path_buf)
    } else {
        start
    });
    while let Some(d) = dir {
        if let Some(members) = members_of(&d) {
            if package.is_none() && members.contains(&d) {
                package = Some(d.clone());
            }
            workspace = Some(Workspace { root: d, members });
            break;
        }
        if package.is_none() && lang::all().iter().any(|a| a.detect(&d)) {
            package = Some(d.clone());
        }
        dir = d.parent().map(Path::to_path_buf);
    }
    Location { package, workspace }
}

/// The members when some adapter sees a workspace root in `dir`.
fn members_of(dir: &Path) -> Option<Vec<PathBuf>> {
    lang::all().iter().find_map(|a| a.workspace_members(dir))
}

impl Workspace {
    /// Indexes every member except `skip`, in parallel, with paths shown from `cwd`. A
    /// member that cannot be read is left out.
    pub fn indexes(&self, cwd: &Path, skip: Option<&Path>) -> Vec<Index> {
        self.members
            .par_iter()
            .filter(|m| skip.is_none_or(|s| s != m.as_path()))
            .filter_map(|m| {
                let mut index = Index::build(project::load(m).ok()?).ok()?;
                index.see_from(cwd);
                Some(index)
            })
            .collect()
    }

    /// The workspace root as the user can type it from `cwd`.
    pub fn shown_root(&self, cwd: &Path) -> String {
        let cwd = cwd.canonicalize().unwrap_or_default();
        match self.root.strip_prefix(&cwd) {
            Ok(rel) if rel.as_os_str().is_empty() => ".".to_string(),
            Ok(rel) => crate::index::slash(rel),
            Err(_) => crate::index::slash(&self.root),
        }
    }
}

/// The name source in other packages uses for `index`'s package (`structa_model`).
pub fn ident(index: &Index) -> String {
    index.adapter().package_ident(&index.project.name)
}

/// True when `user` depends on the package `index`.
pub fn depends_on(user: &Index, index: &Index) -> bool {
    !std::ptr::eq(user, index) && user.project.externals.contains(&ident(index))
}
