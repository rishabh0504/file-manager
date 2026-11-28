//! Pure planning for a dual-pane move: which items may go to the destination, and why not.
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockReason {
    Missing,
    NoDestination,
    Unsupported,
    SameDir,
    IntoSelf,
    Staged,
    QueueTarget(String),
}

impl std::fmt::Display for BlockReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing => write!(f, "no longer exists"),
            Self::NoDestination => write!(f, "the destination folder no longer exists"),
            Self::Unsupported => write!(f, "links and special files cannot be moved"),
            Self::SameDir => write!(f, "already in that folder"),
            Self::IntoSelf => write!(f, "a folder cannot move into itself"),
            Self::Staged => write!(f, "staged for moving; unstage it first"),
            Self::QueueTarget(q) => write!(f, "holds the target folder of queue “{q}”"),
        }
    }
}

#[derive(Debug, Default)]
pub struct MovePlan {
    pub moves: Vec<PathBuf>,
    pub blocked: Vec<(PathBuf, BlockReason)>,
}

/// Canonical form of `path`, following links. Parts that do not exist yet are kept as written.
fn resolve(path: &Path) -> PathBuf {
    if let Ok(p) = path.canonicalize() {
        return p;
    }
    match (path.parent(), path.components().next_back()) {
        (Some(parent), Some(Component::Normal(name))) => resolve(parent).join(name),
        _ => path.to_path_buf(),
    }
}

/// Like [`resolve`], but a link in the last position stays the link itself.
fn resolve_item(path: &Path) -> PathBuf {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => resolve(parent).join(name),
        _ => path.to_path_buf(),
    }
}

/// Same file system object, so different spellings (letter case) still match.
fn same(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(x), Ok(y)) = (a.symlink_metadata(), b.symlink_metadata()) {
            return x.dev() == y.dev() && x.ino() == y.ino();
        }
    }
    false
}

/// `path` is `container` or lies inside it. Both must already be resolved.
fn within(path: &Path, container: &Path) -> bool {
    path.ancestors().any(|a| same(a, container))
}

/// `staged` are queued and Items paths; `queue_targets` are (queue name, destination folder).
pub fn plan(
    sources: &[PathBuf],
    dest: &Path,
    staged: &[PathBuf],
    queue_targets: &[(String, PathBuf)],
) -> MovePlan {
    let mut out = MovePlan::default();
    let dest_ok = dest.is_dir();
    let dest = resolve(dest);
    let staged: Vec<PathBuf> = staged.iter().map(|p| resolve_item(p)).collect();
    for source in sources {
        let item = resolve_item(source);
        let reason = match source.symlink_metadata() {
            Err(_) => Some(BlockReason::Missing),
            Ok(_) if !dest_ok => Some(BlockReason::NoDestination),
            Ok(m) if !m.is_dir() && !m.is_file() => Some(BlockReason::Unsupported),
            Ok(m) => {
                if item.parent().is_some_and(|p| same(p, &dest)) {
                    Some(BlockReason::SameDir)
                } else if m.is_dir() && within(&dest, &item) {
                    Some(BlockReason::IntoSelf)
                } else if staged.iter().any(|s| within(s, &item) || within(&item, s)) {
                    Some(BlockReason::Staged)
                } else {
                    queue_targets
                        .iter()
                        .find(|(_, t)| within(&resolve(t), &item) || within(&resolve_item(t), &item))
                        .map(|(q, _)| BlockReason::QueueTarget(q.clone()))
                }
            }
        };
        match reason {
            Some(r) => out.blocked.push((source.clone(), r)),
            None => out.moves.push(source.clone()),
        }
    }
    out
}
