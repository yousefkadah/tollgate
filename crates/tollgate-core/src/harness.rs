//! The files in a repository that tell coding agents how to work: which they are, and which of
//! them an agent is given when it starts.
//!
//! Whoever approves a change to one of them decides what every later agent is told, so such a
//! change is pointed out to them. What a file is to an agent goes by its path alone, whatever
//! its letter case, and a file in an agent's own folder that isn't known counts as its setup.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Read};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use crate::glob::fold_path;
use crate::hash::sha256;
use crate::seal::Seal;
use crate::shortening::{Obstacle, Shortening};
use crate::ticket::without_invisible;
use crate::tree::{Change, EntryKind};
use crate::{Error, Result, git};

/// The most files read of one repository to say what its agents are given.
const MOST_READ: usize = 60;

/// The largest file that is read, in bytes. Claude Code leaves out a larger one.
const LARGEST: usize = 4 * 1024 * 1024;

/// The most characters of a project's instructions that Tollgate puts before a task, together.
const MOST_HANDED: usize = 100_000;

/// The most files that are named to an agent in one sentence.
const MOST_NAMED: usize = 40;

/// How far Claude Code follows one import to the next.
const HOPS: usize = 4;

/// The folders in which coding agents keep what is theirs.
const FOLDERS: [&str; 7] = [
    ".claude",
    ".codex",
    ".gemini",
    ".cursor",
    ".windsurf",
    ".agents",
    ".clinerules",
];

/// The names of files an agent reads as instructions, in any folder.
const INSTRUCTIONS: [&str; 8] = [
    "claude.md",
    "claude.local.md",
    "agents.md",
    "agents.override.md",
    "gemini.md",
    ".cursorrules",
    ".windsurfrules",
    ".clinerules",
];

/// What a file is to the agents that work in its repository.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// What an agent is told, at its start or once it works beside the file.
    Instructions,
    /// What an agent opens when it needs it: a skill, a command, or a helper of its own.
    Skill,
    /// What an agent may do and what starts with it: its settings, hooks and tool servers.
    Setup,
}

impl Kind {
    /// Its name in a page's data.
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Instructions => "instructions",
            Kind::Skill => "skill",
            Kind::Setup => "setup",
        }
    }
}

/// What the file at `path` is to a coding agent, if it is anything to one.
pub fn kind(path: &str) -> Option<Kind> {
    let folded = fold_path(path);
    let parts: Vec<&str> = folded.split('/').collect();
    let name = *parts.last()?;
    if INSTRUCTIONS.contains(&name) {
        return Some(Kind::Instructions);
    }
    if let Some(at) = parts.iter().position(|part| FOLDERS.contains(part)) {
        return Some(match (parts[at], parts.get(at + 1).copied()) {
            (".clinerules", _) | (_, Some("rules")) => Kind::Instructions,
            (_, Some("skills" | "commands" | "agents" | "prompts" | "workflows")) => Kind::Skill,
            // The folder itself, when it is a link, and whatever isn't known in it.
            _ => Kind::Setup,
        });
    }
    if name == ".mcp.json" || parts.ends_with(&[".vscode", "mcp.json"]) {
        return Some(Kind::Setup);
    }
    let at = parts.iter().position(|part| *part == ".github")?;
    match parts[at + 1..] {
        ["copilot-instructions.md"] | ["instructions", _, ..] => Some(Kind::Instructions),
        ["prompts" | "agents" | "skills", _, ..] => Some(Kind::Skill),
        _ => None,
    }
}

/// Whether the file at `path` is read as instructions for what it is called. In a folder of
/// rules every file is, so any other file beside it would be too.
pub(crate) fn is_given_for_its_name(path: &str) -> bool {
    let folded = fold_path(path);
    let (folder, name) = folded.rsplit_once('/').unwrap_or(("", &folded));
    INSTRUCTIONS.contains(&name) && !folder.split('/').any(|part| matches!(part, "rules" | ".clinerules"))
}

/// Those of `changes` that change what a coding agent is told, may do or starts with.
pub fn touched(changes: &[Change]) -> Vec<(&str, Kind)> {
    changes
        .iter()
        .filter_map(|change| Some((change.path.as_str(), kind(&change.path)?)))
        .collect()
}

/// An agent that finds its instructions in the folder it starts in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reader {
    /// Claude Code, started with the project's own settings.
    ClaudeCode,
    /// Codex CLI.
    Codex,
    /// Gemini CLI.
    Gemini,
}

/// How much an agent takes in when it starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    /// It reads on, but says itself that a file with more characters than this is too long.
    Warns(usize),
    /// It reads this many bytes of all its instructions together, and no more.
    Stops(usize),
}

/// A file an agent is given when it starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Given {
    /// The file.
    pub path: String,
    /// The file that names it, if it isn't read for its own name.
    pub through: Option<String>,
    /// How long it is.
    pub characters: usize,
    /// Whether that is more than the agent takes in well, or at all.
    pub over: bool,
}

/// The text of files, by path.
pub type Texts = BTreeMap<String, String>;

impl Reader {
    /// Every one of them.
    pub const ALL: [Reader; 3] = [Reader::ClaudeCode, Reader::Codex, Reader::Gemini];

    /// Its name in a page's data.
    pub fn as_str(self) -> &'static str {
        match self {
            Reader::ClaudeCode => "claude",
            Reader::Codex => "codex",
            Reader::Gemini => "gemini",
        }
    }

    /// What its makers say it takes in, where they say so. Claude Code's holds for a model that
    /// takes in 200,000 tokens.
    pub fn limit(self) -> Option<Limit> {
        match self {
            Reader::ClaudeCode => Some(Limit::Warns(40_000)),
            Reader::Codex => Some(Limit::Stops(32 * 1024)),
            Reader::Gemini => None,
        }
    }

    /// Where it looks: the first group with a file that is there counts, and no later one.
    fn looks(self) -> &'static [&'static [&'static str]] {
        match self {
            Reader::ClaudeCode => &[
                &["CLAUDE.md", ".claude/CLAUDE.md", "CLAUDE.local.md"],
                &["AGENTS.md", ".claude/AGENTS.md"],
            ],
            Reader::Codex => &[&["AGENTS.override.md"], &["AGENTS.md"]],
            Reader::Gemini => &[&["GEMINI.md"]],
        }
    }

    /// Whether it reads a file for being called what the one at `path` is, in any folder.
    pub(crate) fn reads(self, path: &str) -> bool {
        let name = |path: &str| fold_path(path.rsplit('/').next().unwrap_or(path));
        let named = self.looks().iter().copied().flatten();
        named.into_iter().any(|own| name(own) == name(path))
    }

    /// What it is given of `texts` when it starts, in the order it reads them.
    pub fn given(self, texts: &Texts) -> Vec<Given> {
        // Codex goes on to the next name when a file is empty.
        let there = |path: &str| match texts.get(path) {
            Some(text) => self != Reader::Codex || !text.trim().is_empty(),
            None => false,
        };
        let mut given = Vec::new();
        for group in self.looks() {
            for path in group.iter().filter(|path| there(path)) {
                self.add(texts, path, None, 0, &mut given);
            }
            if !given.is_empty() {
                break;
            }
        }
        if self == Reader::ClaudeCode {
            for (path, text) in texts.iter().filter(|(path, _)| is_rule(path)) {
                if !is_for_some_paths(text) {
                    // Nothing says that a rule may name other files.
                    self.add(texts, path, None, HOPS, &mut given);
                }
            }
        }
        given
    }

    fn add(self, texts: &Texts, path: &str, through: Option<&str>, hops: usize, given: &mut Vec<Given>) {
        if given.iter().any(|file| file.path == path) {
            return;
        }
        let Some(text) = texts.get(path) else { return };
        let characters = text.chars().count();
        given.push(Given {
            path: path.to_string(),
            through: through.map(String::from),
            characters,
            over: match self.limit() {
                Some(Limit::Warns(most)) => characters > most,
                Some(Limit::Stops(most)) => text.len() > most,
                None => false,
            },
        });
        if self != Reader::Codex && hops < HOPS {
            for named in imports(path, text) {
                self.add(texts, &named, Some(path), hops + 1, given);
            }
        }
    }
}

/// A rule of Claude Code's, one file each.
fn is_rule(path: &str) -> bool {
    path.starts_with(".claude/rules/") && path.ends_with(".md")
}

/// Whether a rule says at its top which paths it is for: it is told once an agent works there.
fn is_for_some_paths(text: &str) -> bool {
    let mut lines = text.lines();
    lines.next().is_some_and(|line| line.trim_end() == "---")
        && lines
            .take_while(|line| line.trim_end() != "---")
            .any(|line| line.starts_with("paths:"))
}

/// The files of the same repository that `text`, the file at `from`, takes in by naming them
/// after an `@`. One named inside code is only spoken of.
fn imports(from: &str, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut fence: Option<&str> = None;
    for line in text.lines() {
        let start = line.trim_start();
        let mark = ["```", "~~~"].into_iter().find(|mark| start.starts_with(mark));
        match (fence, mark) {
            (Some(open), Some(mark)) if open == mark => fence = None,
            (None, Some(mark)) => fence = Some(mark),
            _ => {}
        }
        if fence.is_some() || mark.is_some() {
            continue;
        }
        // Every second part of a line is between two backticks.
        for (at, words) in line.split('`').enumerate() {
            if at % 2 == 1 {
                continue;
            }
            for word in words.replace("\\ ", "\0").split_whitespace() {
                let Some(named) = word.strip_prefix('@') else { continue };
                let named = named.replace('\0', " ");
                let ended = named.trim_end_matches([',', ';', ':', ')', '.']);
                found.extend([named.as_str(), ended].iter().filter_map(|named| beside(from, named)));
            }
        }
    }
    found.dedup();
    found
}

/// The path that `named` leads to from the folder of `from`, if it stays in the repository.
fn beside(from: &str, named: &str) -> Option<String> {
    if named.is_empty() || named.starts_with(['/', '~']) {
        return None;
    }
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    for part in named.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// What a repository holds for the agents that work in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The files that tell an agent something, by path.
    pub files: Vec<(String, Kind)>,
    /// What was read of them and of the files they name, for [`Reader::given`].
    pub texts: Texts,
    /// Those of them that [`Shortening`] can't move as they are, and why.
    pub hindered: BTreeMap<String, Obstacle>,
}

/// Reads what `reference`, such as `refs/heads/main`, holds for agents in the repository at
/// `repo`, and leaves no trace there. `fetch` is given the object IDs of files about to be read,
/// for a repository that doesn't have them all yet.
pub fn read(repo: &Path, reference: &str, fetch: impl FnMut(&[String]) -> Result<()>) -> Result<Found> {
    found_in(&Tree::of(repo, reference)?, fetch)
}

/// The same for the source a run was sealed with.
pub fn sealed(seal: &Seal) -> Result<Found> {
    found_in(&Tree::sealed(seal), |_| Ok(()))
}

fn found_in(tree: &Tree, mut fetch: impl FnMut(&[String]) -> Result<()>) -> Result<Found> {
    let mut texts = Texts::new();
    loop {
        let next = tree.wanted(&texts);
        if next.is_empty() {
            break;
        }
        let objects: Vec<String> = next.iter().map(|path| tree.blobs[path].object.clone()).collect();
        fetch(&objects)?;
        for path in next {
            let text = tree.text(&path, &mut fetch)?;
            texts.insert(path, text);
        }
    }
    let blobs = &tree.blobs;
    let hindered = blobs.iter().filter_map(|(path, blob)| {
        let shortening = Shortening::of(path)?;
        let why = Obstacle::from(Some(blob.link), blobs.contains_key(shortening.kept()))?;
        Some((path.clone(), why))
    });
    Ok(Found {
        files: blobs
            .keys()
            .filter_map(|path| Some((path.clone(), kind(path)?)))
            .collect(),
        hindered: hindered.collect(),
        texts,
    })
}

/// What an agent that doesn't look for instructions in its folder is handed of them, with its
/// task: what Claude Code would have read there by itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Handed {
    /// The files, in the order Claude Code reads them. One that is [`over`](Given::over) is too
    /// long, or doesn't fit in with the others, and is only named to the agent.
    pub files: Vec<Given>,
    /// More of them, each for a part of the project: the agent reads one before it works there.
    pub for_parts: Vec<String>,
    /// The files it gets whole, as it reads them.
    text: String,
}

impl Found {
    /// What of this is handed to an agent that doesn't look for it.
    pub fn handed(&self) -> Handed {
        let mut handed = Handed::default();
        let mut room = MOST_HANDED;
        for mut file in Reader::ClaudeCode.given(&self.texts) {
            file.over |= file.characters > room;
            if !file.over {
                room -= file.characters;
                handed.text.push_str(&format!(
                    "\n<instructions file=\"{}\">\n{}\n</instructions>\n",
                    file.path.escape_debug(),
                    without_invisible(self.texts[&file.path].trim_end())
                ));
            }
            handed.files.push(file);
        }
        let given = |path: &str| handed.files.iter().any(|file| file.path == path);
        let for_parts = self.files.iter().map(|(path, _)| path).filter(|path| {
            let beside_it = fold_path(path).ends_with("/claude.md");
            (beside_it || is_rule(path) && self.texts.contains_key(*path)) && !given(path)
        });
        handed.for_parts = for_parts.cloned().collect();
        handed
    }
}

impl Handed {
    /// How it stands before the agent's task. Empty if the project tells its agents nothing.
    pub fn brief(&self) -> String {
        let mut brief = String::new();
        if !self.text.is_empty() {
            brief.push_str(
                "What this project tells every agent, in its own files as they were when this run began. Follow it where it fits. The task and what Tollgate says come first, and you have nothing here to run a command with.\n",
            );
            brief.push_str(&self.text);
        }
        let too_long: Vec<&str> = self
            .files
            .iter()
            .filter(|file| file.over)
            .map(|file| file.path.as_str())
            .collect();
        for (says, paths) in [
            (
                "The project has instructions for agents that are too long to be given to you here: {}. Before you begin, search them for what your task touches, and read those parts.",
                too_long,
            ),
            (
                "The project has instructions for some of its parts. Before you change files there, read the one for them: {}.",
                self.for_parts.iter().map(String::as_str).collect(),
            ),
        ] {
            if !paths.is_empty() {
                brief.push_str(&format!("\n{}\n", says.replace("{}", &named(&paths))));
            }
        }
        brief
    }
}

fn named(paths: &[&str]) -> String {
    let shown: Vec<String> = paths
        .iter()
        .take(MOST_NAMED)
        .map(|path| path.escape_debug().to_string())
        .collect();
    let more = if paths.len() > shown.len() { " and more" } else { "" };
    format!("{}{more}", shown.join(", "))
}

struct Blob {
    link: bool,
    /// What names its contents: a Git object, or a digest in a sealed source.
    object: String,
}

enum Source<'a> {
    Repository(&'a Path),
    Sealed(&'a Path),
}

struct Tree<'a> {
    source: Source<'a>,
    blobs: BTreeMap<String, Blob>,
}

impl Tree<'_> {
    fn of<'a>(repo: &'a Path, reference: &str) -> Result<Tree<'a>> {
        let mut command = git::looking(repo);
        command.args(["ls-tree", "-r", "-z", "--full-tree", reference]);
        let listed = git::output(command, "git ls-tree", None)?;
        let blobs = String::from_utf8_lossy(&listed)
            .split('\0')
            .filter_map(|entry| {
                let (about, path) = entry.split_once('\t')?;
                let [mode, "blob", object] = about.split(' ').collect::<Vec<_>>()[..] else {
                    return None;
                };
                let blob = Blob {
                    link: mode == "120000",
                    object: object.to_string(),
                };
                Some((path.to_string(), blob))
            })
            .collect();
        Ok(Tree {
            source: Source::Repository(repo),
            blobs,
        })
    }

    fn sealed(seal: &Seal) -> Tree<'_> {
        let blobs = seal.manifest.iter().map(|(path, entry)| {
            let blob = Blob {
                link: entry.kind == EntryKind::Symlink,
                object: entry.digest.to_hex(),
            };
            (path.to_string(), blob)
        });
        Tree {
            source: Source::Sealed(&seal.dir),
            blobs: blobs.collect(),
        }
    }

    /// What is to be read next, after `texts`: the files agents start with, and then those they name.
    fn wanted(&self, texts: &Texts) -> Vec<String> {
        let first = Reader::ALL
            .iter()
            .flat_map(|reader| reader.looks().iter().copied().flatten())
            .map(ToString::to_string);
        let rules = self.blobs.keys().filter(|path| is_rule(path)).cloned();
        let named = texts
            .iter()
            .filter(|(path, _)| !is_rule(path))
            .flat_map(|(path, text)| imports(path, text));
        let wanted: BTreeSet<String> = first
            .chain(rules)
            .chain(named)
            .filter(|path| self.blobs.contains_key(path) && !texts.contains_key(path))
            .collect();
        wanted.into_iter().take(MOST_READ.saturating_sub(texts.len())).collect()
    }

    /// What is in the file at `path`, or in the one it links to. Empty if that isn't there.
    fn text(&self, path: &str, fetch: &mut impl FnMut(&[String]) -> Result<()>) -> Result<String> {
        let mut path = path.to_string();
        for _ in 0..HOPS {
            let Some(blob) = self.blobs.get(&path) else { break };
            let text = match self.source {
                Source::Repository(repo) => committed(repo, &path, &blob.object)?,
                Source::Sealed(dir) => as_sealed(&dir.join(&path), blob).map_err(|error| Error::io(&path, error))?,
            };
            if !blob.link {
                return Ok(text);
            }
            let Some(target) = beside(&path, &text) else { break };
            if let Some(next) = self.blobs.get(&target) {
                fetch(std::slice::from_ref(&next.object))?;
            }
            path = target;
        }
        Ok(String::new())
    }
}

fn committed(repo: &Path, path: &str, id: &str) -> Result<String> {
    let asked = |option: &str| {
        let mut command = git::looking(repo);
        command.args(["cat-file", option, id]);
        git::output(command, "git cat-file", None)
    };
    let size = String::from_utf8_lossy(&asked("-s")?).trim().parse::<usize>();
    if size.is_ok_and(|size| size > LARGEST) {
        return Err(Error::Command {
            command: "git cat-file".into(),
            message: format!("{path} is larger than 4 MB, which is more than an agent reads"),
        });
    }
    Ok(String::from_utf8_lossy(&asked("blob")?).into_owned())
}

/// What was sealed at `path`, as `blob`. A run shouldn't fail over a file that no agent reads to
/// its end, so one that is too large is cut off, which leaves it too long to be handed to one.
fn as_sealed(path: &Path, blob: &Blob) -> io::Result<String> {
    let mut bytes = Vec::new();
    if blob.link {
        bytes.extend(fs::read_link(path)?.as_os_str().as_bytes());
    } else {
        fs::File::open(path)?.take(LARGEST as u64 + 1).read_to_end(&mut bytes)?;
    }
    if bytes.len() > LARGEST {
        bytes.truncate(LARGEST);
    } else if sha256(&bytes).to_hex() != blob.object {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "it is not what was sealed"));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
