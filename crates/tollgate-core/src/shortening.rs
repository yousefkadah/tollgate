//! Shortening an instruction file that agents can't take in.
//!
//! Before the agent starts, the old text is moved to a file beside it, so an agent that runs no
//! command has only the short file to write. Nobody reads hundreds of pages to see what was left
//! out, so the change must not be able to lose any of it: the old text goes along word for word,
//! the run may change these two files and no other, and whoever approves it is told whether the
//! old text is still what it was.

use std::fs;
use std::path::Path;

use crate::glob::{self, normalize_path};
use crate::harness::{self, Limit, Reader};
use crate::patch::{Patch, files_of};
use crate::rules::{Denial, EffectiveScope, Mode};
use crate::seal::Seal;
use crate::tree::{self, Change, EntryKind, Manifest};
use crate::{Error, Result, scope};

/// The limit for a file whose readers name none.
const USUAL_LIMIT: usize = 40_000;

/// The instruction file that is shortened, and where its old text goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortening {
    path: String,
    kept: String,
}

/// Why a file's text can't be moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Obstacle {
    /// The project has no such file.
    Gone,
    /// It only links to another file.
    Link,
    /// There is a file already where its old text would go.
    Taken,
}

/// What a run made of the file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Made {
    /// Whether the old text is in its new place exactly as it was.
    pub kept_whole: bool,
    /// How many characters it has, as far as that is certain: only if it was kept whole.
    pub before: Option<usize>,
    /// How many the new file has. `None` as well if nothing was written.
    pub after: Option<usize>,
}

impl Obstacle {
    /// Its name in a page's data.
    pub fn as_str(self) -> &'static str {
        match self {
            Obstacle::Gone => "gone",
            Obstacle::Link => "link",
            Obstacle::Taken => "taken",
        }
    }

    /// What stands in the way of a file that is a `link`, or `None` if there is no such file,
    /// with the place for its old text `taken` or not.
    pub(crate) fn from(link: Option<bool>, taken: bool) -> Option<Obstacle> {
        match link {
            None => Some(Obstacle::Gone),
            Some(true) => Some(Obstacle::Link),
            Some(false) => taken.then_some(Obstacle::Taken),
        }
    }

    fn reason(self) -> &'static str {
        match self {
            Obstacle::Gone => "the file to shorten isn't in the project",
            Obstacle::Link => "the file to shorten only links to another file",
            Obstacle::Taken => "there is already a file where its old text would go",
        }
    }
}

impl Shortening {
    /// For the file at `path`, if it is one that agents are given for its name.
    pub fn of(path: &str) -> Option<Shortening> {
        // A pattern of its own has to mean this file alone.
        let plain = normalize_path(path).is_ok_and(|same| same == path) && !path.contains(['*', '?']);
        if !plain || !harness::is_given_for_its_name(path) {
            return None;
        }
        let (stem, ending) = path.split_at_checked(path.len().checked_sub(3)?)?;
        ending.eq_ignore_ascii_case(".md").then(|| Shortening {
            path: path.to_string(),
            kept: format!("{stem}-in-full{ending}"),
        })
    }

    /// The file that is shortened.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Where its old text goes: beside it, so what it names by a relative path is still there.
    pub fn kept(&self) -> &str {
        &self.kept
    }

    /// From how many characters on agents can't take the file in any more: what the strictest of
    /// those that read a file of this name says. One that counts in bytes is taken at its word.
    pub fn limit(&self) -> usize {
        let limits = Reader::ALL.iter().filter(|reader| reader.reads(&self.path));
        let limits = limits.filter_map(|reader| match reader.limit()? {
            Limit::Warns(most) | Limit::Stops(most) => Some(most),
        });
        limits.min().unwrap_or(USUAL_LIMIT)
    }

    /// How many the new file may have, which leaves it room to grow.
    pub fn most(&self) -> usize {
        self.limit() / 4 * 3 / 1000 * 1000
    }

    /// The first of the two that `scope` doesn't let an agent change, and why.
    pub fn denial(&self, scope: &EffectiveScope) -> Option<(&str, Denial)> {
        [self.path(), self.kept()]
            .into_iter()
            .find_map(|path| Some((path, scope.denial(path)?)))
    }

    /// `scope`, the run's, narrowed to the two files. It never allows more.
    pub fn narrow(&self, scope: &EffectiveScope) -> Result<EffectiveScope> {
        Ok(scope.narrowed("shortening", glob::patterns([&self.path, &self.kept])?))
    }

    /// What keeps the text from being moved in the source that `manifest` lists.
    pub fn obstacle(&self, manifest: &Manifest) -> Option<Obstacle> {
        let link = manifest.get(&self.path).map(|entry| entry.kind == EntryKind::Symlink);
        Obstacle::from(link, manifest.get(&self.kept).is_some())
    }

    /// The change the agent starts from: the old text moved, and nothing in its place. `scope`
    /// holds for it as for everything the agent does. `dir` must not exist; it is removed
    /// afterwards.
    pub fn begin(&self, seal: &Seal, scope: &EffectiveScope, dir: &Path) -> Result<Patch> {
        if let Some(obstacle) = self.obstacle(&seal.manifest) {
            return Err(Error::NotVerified {
                reason: obstacle.reason(),
            });
        }
        fs::create_dir(dir).map_err(|error| Error::io(dir.display().to_string(), error))?;
        let moved = self.moved(seal, scope, dir);
        let _ = tree::remove_tree(dir);
        moved
    }

    fn moved(&self, seal: &Seal, scope: &EffectiveScope, dir: &Path) -> Result<Patch> {
        let tree = dir.join("tree");
        seal.restore(&tree)?;
        fs::rename(tree.join(&self.path), tree.join(&self.kept)).map_err(|error| Error::io(&self.path, error))?;
        let inspection = scope::inspect(Mode::Build, scope, seal, &tree)?;
        Patch::build(seal, &tree, &inspection, &dir.join("scratch"))
    }

    /// What `changes`, whose text is `patch`, made of the file.
    pub fn made(&self, changes: &[Change], patch: &[u8]) -> Made {
        let change = |path: &str| changes.iter().find(|change| change.path == path);
        let old = change(&self.path).and_then(|change| change.before);
        let kept = change(&self.kept).and_then(|change| change.after);
        if old.is_none() || old != kept {
            return Made::default();
        }
        let files = files_of(patch).unwrap_or_default();
        let counted = |path: &str| {
            let header = format!("diff --git a/{path} b/{path}\n");
            let file = files.iter().find(|file| file.starts_with(header.as_bytes()))?;
            Some(lines(&String::from_utf8_lossy(file)))
        };
        let before = counted(&self.kept).map(|(_, added)| added);
        let after = change(&self.path)
            .filter(|change| change.after.is_some())
            .and_then(|_| Some((before?, counted(&self.path)?)))
            // Lines far from any change aren't in a patch.
            .and_then(|(before, (removed, added))| (before + added).checked_sub(removed));
        Made {
            kept_whole: true,
            before,
            after,
        }
    }
}

/// How many characters one file's part of a patch takes out and puts in.
fn lines(file: &str) -> (usize, usize) {
    let mut counted = (0, 0);
    let mut last = None;
    // What stands before it are the names of the file.
    for line in file.split_inclusive('\n').skip_while(|line| !line.starts_with("@@ ")) {
        let side = match line.as_bytes().first() {
            Some(b'-') => Some(&mut counted.0),
            Some(b'+') => Some(&mut counted.1),
            // The line before it ends the file without a line break.
            Some(b'\\') => {
                match last {
                    Some(b'-') => counted.0 -= 1,
                    Some(b'+') => counted.1 -= 1,
                    _ => {}
                }
                None
            }
            _ => None,
        };
        if let Some(side) = side {
            *side += line.chars().count() - 1;
        }
        last = line.as_bytes().first().copied();
    }
    counted
}
