//! Thousands of generated hostile inputs for the parts that read untrusted input:
//! path normalization, path patterns, the manifest scanner, the scope check, bundles, tar
//! archives, patches, reviewers' answers, the plans and changes of a team, the two sides of a
//! change with a test writer, and the plan for a wish. Each checks invariants, not examples, and must never panic.
//! Dependency-free, so it runs on stable in CI; the coverage-guided fuzz targets in `fuzz/`
//! run nightly in CI.
//!
//! `TOLLGATE_FUZZ_SEED` and `TOLLGATE_FUZZ_ITERATIONS` replay or widen a run.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use tollgate_core::Error;
use tollgate_core::bundle::Bundle;
use tollgate_core::glob::{Pattern, fold_path, normalize_path};
use tollgate_core::hash::sha256;
use tollgate_core::patch::Patch;
use tollgate_core::review::{Review, ReviewRules, ReviewerRule, Severity, Verdict};
use tollgate_core::rules::{ALWAYS_PROTECTED, EffectiveScope, Mode, ScopeRules};
use tollgate_core::scope::{self, Inspection, ScopeReport, Violation};
use tollgate_core::seal::Seal;
use tollgate_core::team::{Done, Drafted, Plan, join};
use tollgate_core::test_writer::{Side, TestPlaces, carried};
use tollgate_core::tree::{Change, ChangeKind, Entry, EntryKind, Manifest, copy_tree, remove_tree};
use tollgate_core::wish;

/// xorshift64*: small, fast and reproducible from its seed.
struct Rng(u64);

impl Rng {
    fn from_env() -> (Rng, u64) {
        let seed = std::env::var("TOLLGATE_FUZZ_SEED")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0x5EED_7011_6A7E);
        (Rng(seed.max(1)), seed)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

fn iterations() -> usize {
    std::env::var("TOLLGATE_FUZZ_ITERATIONS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(20_000)
}

/// Pieces that have broken path handling somewhere before.
const PIECES: &[&str] = &[
    "a",
    "src",
    "tests",
    "lib.rs",
    ".",
    "..",
    "...",
    "",
    "/",
    "//",
    "\\",
    "\0",
    "*",
    "**",
    "?",
    "***",
    "*.rs",
    "a*b",
    "?x",
    " ",
    "é",
    "日本",
    "-",
    "~",
    ".git",
    "./",
    "../",
    "%2e%2e",
    "\u{202e}",
    "\u{feff}",
    "C:",
    "con",
    "A",
    "SRC",
    "tests/",
    "/etc/passwd",
    "\n",
];

fn random_text(rng: &mut Rng) -> String {
    (0..rng.below(8))
        .map(|_| {
            if rng.chance(20) {
                char::from_u32(rng.below(0x3000) as u32)
                    .map(String::from)
                    .unwrap_or_default()
            } else {
                rng.pick(PIECES).to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(if rng.chance(70) { "/" } else { "" })
}

fn assert_clean(path: &str, input: &str) {
    assert!(!path.is_empty(), "{input:?} normalized to nothing");
    assert!(!path.starts_with('/') && !path.ends_with('/'), "{input:?} -> {path:?}");
    assert!(!path.contains('\\') && !path.contains('\0'), "{input:?} -> {path:?}");
    assert!(
        path.split('/').all(|segment| !matches!(segment, "" | "." | "..")),
        "{input:?} -> {path:?}"
    );
}

#[test]
fn normalized_paths_are_always_clean_and_stable() {
    let (mut rng, seed) = Rng::from_env();
    for _ in 0..iterations() {
        let input = random_text(&mut rng);
        if let Ok(path) = normalize_path(&input) {
            assert_clean(&path, &input);
            assert_eq!(
                normalize_path(&path).ok().as_deref(),
                Some(path.as_str()),
                "seed {seed}: {input:?}"
            );
        }
    }
}

#[test]
fn patterns_never_panic_and_never_match_by_prefix_alone() {
    let (mut rng, seed) = Rng::from_env();
    let everything = Pattern::new("**").unwrap();
    for _ in 0..iterations() {
        let pattern = random_text(&mut rng);
        let path = random_text(&mut rng);
        let compiled = Pattern::new(&pattern);
        let Ok(path) = normalize_path(&path) else {
            continue;
        };
        if let Ok(compiled) = &compiled {
            compiled.matches(&path);
        }
        assert!(everything.matches(&path), "seed {seed}: ** must match {path:?}");

        // A literal path covers itself and what is beneath it, and nothing that merely
        // starts with the same letters.
        if !path.contains(['*', '?']) {
            let literal = Pattern::new(&path).unwrap_or_else(|e| panic!("seed {seed}: {path:?}: {e}"));
            assert!(literal.matches(&path), "seed {seed}: {path:?}");
            assert!(literal.matches(&format!("{path}/child")), "seed {seed}: {path:?}");
            assert!(
                !literal.matches(&format!("{path}x")),
                "seed {seed}: {path:?} matched {path}x"
            );
            if let Some((parent, _)) = path.rsplit_once('/') {
                assert!(!literal.matches(parent), "seed {seed}: {path:?} matched its parent");
            }
        }
    }
}

/// Removes the generated trees, even when an assertion fails.
struct Trees(PathBuf);

impl Drop for Trees {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const NAMES: &[&str] = &[
    "a",
    "b",
    "src",
    "lib.rs",
    ".hidden",
    "...",
    "with space",
    "é",
    "日本",
    "-flag",
    "~tmp",
    "x.lock",
    ".git",
    "\u{202e}txt",
    "trailing.",
    "CON",
];

const TARGETS: &[&str] = &[
    "/etc/passwd",
    "../../outside",
    "..",
    "/",
    "missing",
    "a",
    "src",
    "/var/run/docker.sock",
];

#[test]
fn the_scanner_reports_exactly_what_is_there_and_never_follows_links() {
    let (mut rng, seed) = Rng::from_env();
    let base = std::env::temp_dir().join(format!("tollgate-random-trees-{}", std::process::id()));
    let _cleanup = Trees(base.clone());

    for tree in 0..(iterations() / 200).max(20) {
        let root = base.join(tree.to_string());
        fs::create_dir_all(&root).unwrap();
        let mut expected: BTreeMap<String, (EntryKind, Vec<u8>)> = BTreeMap::new();
        build(&mut rng, &root, "", 0, &mut expected);
        // A backslash can't be told from a separator, so the scan must refuse the tree.
        let unreadable = expected.keys().any(|path| path.contains('\\'));

        match Manifest::scan(&root) {
            Err(_) => assert!(unreadable, "seed {seed}, tree {tree}: a valid tree failed to scan"),
            Ok(manifest) => {
                assert!(!unreadable, "seed {seed}, tree {tree}: a backslash name was accepted");
                let found: BTreeSet<&str> = manifest.iter().map(|(path, _)| path).collect();
                let wanted: BTreeSet<&str> = expected.keys().map(String::as_str).collect();
                assert_eq!(found, wanted, "seed {seed}, tree {tree}");
                for (path, entry) in manifest.iter() {
                    assert_clean(path, path);
                    let (kind, bytes) = &expected[path];
                    assert_eq!(&entry.kind, kind, "seed {seed}, tree {tree}: {path}");
                    assert_eq!(entry.digest, sha256(bytes), "seed {seed}, tree {tree}: {path}");
                }
                a_kept_list_is_the_tree_or_nothing(&mut rng, &manifest, &format!("seed {seed}, tree {tree}"));
            }
        }
    }
}

/// Changes random bytes of the list kept of `manifest`: it is refused, or still says the same.
fn a_kept_list_is_the_tree_or_nothing(rng: &mut Rng, manifest: &Manifest, about: &str) {
    let list = manifest.to_list();
    let hash = manifest.tree_hash();
    assert_eq!(&Manifest::from_list(&list, hash).unwrap(), manifest, "{about}");
    for _ in 0..20 {
        let mut hostile = list.clone();
        for _ in 0..1 + rng.below(3) {
            if hostile.is_empty() {
                break;
            }
            let at = rng.below(hostile.len());
            match rng.below(3) {
                0 => hostile[at] = u8::try_from(rng.below(256)).unwrap(),
                1 => hostile.truncate(at),
                _ => hostile.insert(at, u8::try_from(rng.below(256)).unwrap()),
            }
        }
        if let Ok(read) = Manifest::from_list(&hostile, hash) {
            let said = |manifest: &Manifest| -> Vec<_> {
                manifest
                    .iter()
                    .map(|(path, entry)| (path.to_string(), entry.kind, entry.digest))
                    .collect()
            };
            assert_eq!(said(&read), said(manifest), "{about}: {hostile:?}");
        }
    }
}

fn build(rng: &mut Rng, dir: &Path, prefix: &str, depth: usize, expected: &mut BTreeMap<String, (EntryKind, Vec<u8>)>) {
    // Case-insensitive file systems would merge names that differ only in case.
    let mut taken = BTreeSet::new();
    for _ in 0..rng.below(6) {
        let mut name = rng.pick(NAMES).to_string();
        if rng.chance(3) {
            name.push('\\');
        }
        if !taken.insert(name.to_lowercase()) {
            continue;
        }
        let path = dir.join(&name);
        let relative = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        match rng.below(10) {
            0..=1 if depth < 3 => {
                fs::create_dir(&path).unwrap();
                build(rng, &path, &relative, depth + 1, expected);
            }
            2..=3 => {
                let target = rng.pick(TARGETS).to_string();
                symlink(&target, &path).unwrap();
                expected.insert(relative, (EntryKind::Symlink, target.into_bytes()));
            }
            _ => {
                let bytes: Vec<u8> = (0..rng.below(300)).map(|_| rng.next() as u8).collect();
                fs::write(&path, &bytes).unwrap();
                let executable = rng.chance(30);
                if executable {
                    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
                }
                expected.insert(relative, (EntryKind::File { executable }, bytes));
            }
        }
    }
}

/// Segments chosen to collide: case variants, a trailing dot, a protected built-in.
const SEGMENTS: &[&str] = &[
    "src",
    "SRC",
    "Src",
    "tests",
    "Tests",
    "tests.",
    "docs",
    "a",
    "b",
    "lib.rs",
    "LIB.RS",
    "x.lock",
    ".git",
    ".GIT",
    ".tollgate",
    "é",
    "É",
    "a.",
    "a:b",
    "ß",
];

const GLOBS: &[&str] = &[
    "*", "**", "*.rs", "?", "t*", "*.LOCK", "A*", "A?", "src", "tests", "docs", "a", ".git", "é",
];

fn random_path(rng: &mut Rng) -> String {
    (0..1 + rng.below(3))
        .map(|_| *rng.pick(SEGMENTS))
        .collect::<Vec<_>>()
        .join("/")
}

fn random_patterns(rng: &mut Rng) -> Vec<String> {
    (0..rng.below(4))
        .map(|_| {
            (0..1 + rng.below(3))
                .map(|_| *rng.pick(GLOBS))
                .collect::<Vec<_>>()
                .join("/")
        })
        .collect()
}

fn random_level(rng: &mut Rng, name: String) -> ScopeRules {
    let writable = rng.chance(70).then(|| random_patterns(rng));
    let protected = random_patterns(rng);
    fn as_strs(list: &[String]) -> Vec<&str> {
        list.iter().map(String::as_str).collect()
    }
    ScopeRules::new(
        &name,
        writable.as_deref().map(as_strs).as_deref(),
        &as_strs(&protected),
        rng.chance(30).then(|| 1 + rng.below(6) as u32),
    )
    .unwrap()
}

fn random_changes(rng: &mut Rng) -> Vec<Change> {
    let paths: BTreeSet<String> = (0..rng.below(9)).map(|_| random_path(rng)).collect();
    paths
        .into_iter()
        .map(|path| {
            let kind = *rng.pick(&[ChangeKind::Added, ChangeKind::Modified, ChangeKind::Deleted]);
            let entry = Entry {
                kind: if rng.chance(15) {
                    EntryKind::Symlink
                } else {
                    EntryKind::File { executable: false }
                },
                digest: sha256(path.as_bytes()),
                size: 1,
            };
            Change {
                path,
                kind,
                before: (kind != ChangeKind::Added).then_some(entry),
                after: (kind != ChangeKind::Deleted).then_some(entry),
            }
        })
        .collect()
}

/// Each violation as (path, kind), so reports compare whatever their order.
fn kinds(violations: &[Violation]) -> BTreeSet<(String, &'static str)> {
    violations
        .iter()
        .map(|violation| match violation {
            Violation::Protected { path, .. } => (path.clone(), "protected"),
            Violation::NotWritable { path, .. } => (path.clone(), "not writable"),
            Violation::NothingWritable { path } => (path.clone(), "nothing writable"),
            Violation::Symlink { path } => (path.clone(), "symlink"),
            Violation::TooManyFiles { .. } => (String::new(), "too many"),
            Violation::ReadOnlyRun { path } => (path.clone(), "read-only run"),
            Violation::SameName { path, .. } => (path.clone(), "same name"),
            Violation::Submodule { path, .. } => (path.clone(), "submodule"),
            Violation::SubmoduleSources { path } => (path.clone(), "submodule sources"),
        })
        .zip(violations)
        .map(|(kind, violation)| {
            assert_eq!(violation.path().unwrap_or_default(), kind.0);
            kind
        })
        .collect()
}

/// The rules as the docs state them, written out directly.
fn read_plainly(levels: &[ScopeRules], changes: &[Change]) -> BTreeSet<(String, &'static str)> {
    let built_in: Vec<Pattern> = ALWAYS_PROTECTED.iter().map(|p| Pattern::new(p).unwrap()).collect();
    let mut expected = BTreeSet::new();
    let limit = levels.iter().filter_map(|level| level.max_changed_files).min();
    if limit.is_some_and(|limit| changes.len() > limit as usize) {
        expected.insert((String::new(), "too many"));
    }
    for change in changes {
        let path = change.path.clone();
        if change.kind != ChangeKind::Deleted && change.after.is_some_and(|e| e.kind == EntryKind::Symlink) {
            expected.insert((path.clone(), "symlink"));
        }
        let protected = built_in
            .iter()
            .chain(levels.iter().flat_map(|level| &level.protected))
            .any(|pattern| pattern.matches_any_case(&path));
        let declaring: Vec<&Vec<Pattern>> = levels.iter().filter_map(|level| level.writable.as_ref()).collect();
        if protected {
            expected.insert((path, "protected"));
        } else if declaring.is_empty() {
            expected.insert((path, "nothing writable"));
        } else if declaring.iter().any(|list| !list.iter().any(|p| p.matches(&path))) {
            expected.insert((path, "not writable"));
        }
    }
    expected
}

#[test]
fn the_scope_check_says_what_the_rules_say_in_any_order() {
    let (mut rng, seed) = Rng::from_env();
    for round in 0..iterations() / 4 {
        let levels: Vec<ScopeRules> = (0..rng.below(4))
            .map(|i| random_level(&mut rng, format!("level-{i}")))
            .collect();
        let scope = EffectiveScope::resolve(&levels).unwrap();
        let mut changes = random_changes(&mut rng);

        let report = scope::check(&scope, &changes);
        assert_eq!(report.changed, changes.len());
        assert_eq!(
            kinds(&report.violations),
            read_plainly(&levels, &changes),
            "seed {seed}, round {round}: {levels:?} {changes:?}"
        );

        changes.reverse();
        assert_eq!(
            kinds(&scope::check(&scope, &changes).violations),
            kinds(&report.violations),
            "seed {seed}, round {round}: the order of changes mattered"
        );
    }
}

// The rules' promise: once any level allows writes, a further level can only take
// things away. (With no writable list anywhere, nothing is writable at all.)
#[test]
fn a_further_level_only_tightens() {
    let (mut rng, seed) = Rng::from_env();
    for round in 0..iterations() / 4 {
        let mut levels: Vec<ScopeRules> = (0..1 + rng.below(3))
            .map(|i| random_level(&mut rng, format!("level-{i}")))
            .collect();
        if levels.iter().all(|level| level.writable.is_none()) {
            levels[0].writable = Some(vec![Pattern::new("**").unwrap()]);
        }
        let changes = random_changes(&mut rng);
        let before = scope::check(&EffectiveScope::resolve(&levels).unwrap(), &changes);

        levels.insert(rng.below(levels.len() + 1), random_level(&mut rng, "extra".into()));
        let after = scope::check(&EffectiveScope::resolve(&levels).unwrap(), &changes);

        let blocked = |report: &scope::ScopeReport| -> BTreeSet<String> {
            kinds(&report.violations).into_iter().map(|(path, _)| path).collect()
        };
        assert!(
            blocked(&before).is_subset(&blocked(&after)),
            "seed {seed}, round {round}: a further level let {:?} through",
            blocked(&before).difference(&blocked(&after)).collect::<Vec<_>>()
        );
    }
}

// A run is refused before it starts only where nothing it wants could be written.
#[test]
fn what_is_shut_for_certain_is_shut() {
    let (mut rng, seed) = Rng::from_env();
    let (mut shut, mut open) = (0, 0);
    for round in 0..iterations() / 2 {
        let levels: Vec<ScopeRules> = (0..1 + rng.below(3))
            .map(|i| random_level(&mut rng, format!("level-{i}")))
            .collect();
        let scope = EffectiveScope::resolve(&levels).unwrap();
        let wanted: Vec<Pattern> = random_patterns(&mut rng)
            .iter()
            .map(|pattern| Pattern::new(pattern).unwrap())
            .collect();
        let reasons = scope.closed_to(&wanted);
        for _ in 0..20 {
            let path = random_path(&mut rng);
            let matching: Vec<&Pattern> = wanted.iter().filter(|pattern| pattern.matches(&path)).collect();
            for (at, one) in matching.iter().enumerate() {
                for other in &matching[at..] {
                    assert!(
                        one.meets(other),
                        "seed {seed}, round {round}: {one} and {other}, {path:?}"
                    );
                }
                for wide in wanted.iter().filter(|wide| wide.covers(one)) {
                    assert!(
                        wide.matches_any_case(&path),
                        "seed {seed}, round {round}: {wide} and {one}, {path:?}"
                    );
                }
            }
            if matching.is_empty() {
                continue;
            }
            if scope.denial(&path).is_none() {
                assert_eq!(reasons, [], "seed {seed}, round {round}: {path:?} under {levels:?}");
                open += 1;
            } else if !reasons.is_empty() {
                shut += 1;
            }
        }
    }
    assert!(shut > 100 && open > 100, "seed {seed}: {shut} shut and {open} open");
}

// THREAT-MODEL.md, T8: a protected path stays protected however its letters are cased.
#[test]
fn protection_ignores_letter_case() {
    let (mut rng, seed) = Rng::from_env();
    for round in 0..iterations() / 4 {
        let levels = [random_level(&mut rng, "level".into())];
        let scope = EffectiveScope::resolve(&levels).unwrap();
        let path = random_path(&mut rng);
        if !path.is_ascii() || path.split('/').any(|s| s.ends_with(['.', ' '])) {
            continue;
        }
        let swapped: String = path
            .chars()
            .map(|c| {
                if rng.chance(50) {
                    c.to_ascii_uppercase()
                } else {
                    c.to_ascii_lowercase()
                }
            })
            .collect();
        assert_eq!(fold_path(&path), fold_path(&swapped));
        assert_eq!(
            scope.is_protected(&path),
            scope.is_protected(&swapped),
            "seed {seed}, round {round}: {path:?} and {swapped:?} under {levels:?}"
        );
    }
}

/// Distinct paths (and directories) that would be one file on macOS or Windows.
fn clashes(manifest: &Manifest) -> Vec<(String, String)> {
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    let mut found = Vec::new();
    for (path, _) in manifest.iter() {
        let segments: Vec<&str> = path.split('/').collect();
        for end in 1..=segments.len() {
            let prefix = segments[..end].join("/");
            match seen.get(&fold_path(&prefix)) {
                Some(other) if *other != prefix => found.push((prefix.clone(), other.clone())),
                Some(_) => {}
                None => {
                    seen.insert(fold_path(&prefix), prefix);
                }
            }
        }
    }
    found
}

// Checking only new paths is enough: a tree with no clashes keeps none.
#[test]
fn a_tree_without_clashes_keeps_none() {
    let (mut rng, seed) = Rng::from_env();
    let file = Entry {
        kind: EntryKind::File { executable: false },
        digest: sha256(b"x"),
        size: 1,
    };
    let directories = ["src", "Src", "docs", "DOCS", "tests.", "a"];
    let files = ["x.rs", "X.rs", "readme.md", "README.md", "b", "b."];
    for round in 0..iterations() / 4 {
        let path = |rng: &mut Rng| format!("{}/{}", rng.pick(&directories), rng.pick(&files));
        let mut sealed = Manifest::new();
        for _ in 0..rng.below(6) {
            sealed.insert(&path(&mut rng), file).unwrap();
        }
        if !clashes(&sealed).is_empty() {
            continue;
        }
        let mut after = sealed.clone();
        for _ in 0..rng.below(4) {
            after.insert(&path(&mut rng), file).unwrap();
        }
        let changes = sealed.diff(&after);
        let reported = scope::same_names(&after, &[], &changes);
        assert_eq!(
            reported.is_empty(),
            clashes(&after).is_empty(),
            "seed {seed}, round {round}: {changes:?} reported {reported:?}"
        );
    }
}

// One path touches another exactly when all the segments of the shorter one, folded, are
// the first ones of the longer.
#[test]
fn a_link_is_touched_by_what_is_at_inside_or_in_place_of_it() {
    let (mut rng, seed) = Rng::from_env();
    let names = [
        "vendor",
        "Vendor",
        "lib",
        "LIB.",
        "lib2",
        "a",
        ".gitmodules",
        ".GitModules",
    ];
    let mut touched = 0;
    for round in 0..iterations() / 4 {
        let path = |rng: &mut Rng| -> String {
            let segments: Vec<&str> = (0..1 + rng.below(3)).map(|_| *rng.pick(&names)).collect();
            segments.join("/")
        };
        let links: Vec<String> = (0..rng.below(4)).map(|_| path(&mut rng)).collect();
        let changes = [Change {
            path: path(&mut rng),
            kind: *rng.pick(&[ChangeKind::Added, ChangeKind::Modified, ChangeKind::Deleted]),
            before: None,
            after: None,
        }];
        let changed = &changes[0].path;
        let folded = |path: &str| -> Vec<String> { path.split('/').map(fold_path).collect() };
        let touches = |link: &String| folded(link).iter().zip(&folded(changed)).all(|(a, b)| a == b);
        let sources = !links.is_empty() && changed.to_lowercase() == ".gitmodules";

        let reported = scope::submodules_touched(&links, &changes);
        assert_eq!(
            !reported.is_empty(),
            sources || links.iter().any(touches),
            "seed {seed}, round {round}: {changed} among {links:?} reported {reported:?}"
        );
        touched += reported.len();
    }
    assert!(touched > 0);
}

/// A tree `build` made, or `None` if it holds a name the scanner refuses.
fn random_tree(rng: &mut Rng, root: &Path) -> Option<Manifest> {
    fs::create_dir_all(root).unwrap();
    let mut expected = BTreeMap::new();
    build(rng, root, "", 0, &mut expected);
    Manifest::scan(root).ok()
}

#[test]
fn bundles_carry_any_change_and_hostile_bytes_never_change_more_than_they_promise() {
    let (mut rng, seed) = Rng::from_env();
    let base = std::env::temp_dir().join(format!("tollgate-random-bundles-{}", std::process::id()));
    let _cleanup = Trees(base.clone());
    let (mut carried, mut parsed_hostile) = (0, 0);

    for case in 0..(iterations() / 500).max(20) {
        let dir = base.join(case.to_string());
        let (before, after) = (dir.join("before"), dir.join("after"));
        let (Some(sealed), Some(wanted)) = (random_tree(&mut rng, &before), random_tree(&mut rng, &after)) else {
            continue;
        };
        let seal = Seal {
            base_commit: "0".repeat(40),
            included: Vec::new(),
            manifest: sealed.clone(),
            submodules: Vec::new(),
            dir: before.clone(),
        };
        let context = format!("seed {seed}, case {case}");

        let bundle = Bundle::changes(&sealed, &after).unwrap();
        let bytes = bundle.to_bytes();
        assert_eq!(Bundle::from_bytes(&bytes).unwrap(), bundle, "{context}");
        let copy = dir.join("copy");
        assert_eq!(bundle.apply(&seal, &copy).unwrap(), wanted, "{context}");
        carried += 1;

        for attempt in 0..20 {
            let mut hostile = bytes.clone();
            match rng.below(3) {
                0 => {
                    for _ in 0..1 + rng.below(4) {
                        let at = rng.below(hostile.len());
                        hostile[at] = rng.next() as u8;
                    }
                }
                1 => hostile.truncate(rng.below(hostile.len())),
                _ => {
                    let at = rng.below(hostile.len());
                    let piece = rng.pick(PIECES).as_bytes().to_vec();
                    hostile.splice(at..at, piece);
                }
            }
            let Ok(parsed) = Bundle::from_bytes(&hostile) else {
                continue;
            };
            parsed_hostile += 1;
            let dest = dir.join(format!("hostile-{attempt}"));
            match parsed.apply(&seal, &dest) {
                Ok(manifest) => assert_eq!(manifest.tree_hash(), parsed.tree_hash(), "{context}"),
                Err(_) => assert!(
                    !dest.exists(),
                    "{context}, attempt {attempt}: a refused bundle left files"
                ),
            }
            assert_eq!(Manifest::scan(&before).unwrap(), sealed, "{context}: the seal changed");
        }
    }
    eprintln!("bundles: {carried} carried, {parsed_hostile} hostile ones parsed and applied");
    assert!(
        carried >= 10 && parsed_hostile > 0,
        "seed {seed}: the cases ran out before testing much"
    );
}

// A sandbox that only takes files gets the tree as a tar and sends one back, which the
// agent controls. Any tree survives the trip; altered archives either read as a tree
// that unpacks to exactly what it promised, or are refused and leave nothing.
#[test]
fn trees_survive_tar_and_hostile_archives_unpack_to_what_they_promise_or_nothing() {
    let (mut rng, seed) = Rng::from_env();
    let base = std::env::temp_dir().join(format!("tollgate-random-tars-{}", std::process::id()));
    let _cleanup = Trees(base.clone());
    let (mut carried, mut parsed_hostile) = (0, 0);

    for case in 0..(iterations() / 500).max(20) {
        let dir = base.join(case.to_string());
        let tree = dir.join("tree");
        let Some(manifest) = random_tree(&mut rng, &tree) else {
            continue;
        };
        let context = format!("seed {seed}, case {case}");
        let bundle = Bundle::tree(&tree).unwrap();
        let archive = bundle.to_tar().unwrap();
        let read = Bundle::from_tar(&archive).unwrap();
        assert_eq!(read.tree_hash(), manifest.tree_hash(), "{context}");
        assert_eq!(read.unpack(&dir.join("copy")).unwrap(), manifest, "{context}");
        carried += 1;

        for attempt in 0..20 {
            let mut hostile = archive.clone();
            match rng.below(3) {
                0 => {
                    for _ in 0..1 + rng.below(4) {
                        let at = rng.below(hostile.len());
                        hostile[at] = rng.next() as u8;
                    }
                }
                1 => hostile.truncate(rng.below(hostile.len())),
                _ => {
                    let at = rng.below(hostile.len() / 512) * 512;
                    let piece = rng.pick(PIECES).as_bytes().to_vec();
                    hostile.splice(at..at, piece);
                }
            }
            let Ok(parsed) = Bundle::from_tar(&hostile) else {
                continue;
            };
            parsed_hostile += 1;
            let dest = dir.join(format!("hostile-{attempt}"));
            match parsed.unpack(&dest) {
                Ok(unpacked) => assert_eq!(unpacked.tree_hash(), parsed.tree_hash(), "{context}"),
                Err(_) => assert!(
                    !dest.exists(),
                    "{context}, attempt {attempt}: a refused archive left files"
                ),
            }
            assert_eq!(
                Bundle::from_tar(&parsed.to_tar().unwrap()).unwrap().tree_hash(),
                parsed.tree_hash(),
                "{context}: a tree read from a tar doesn't survive another trip"
            );
        }
    }
    eprintln!("tars: {carried} carried, {parsed_hostile} hostile ones read and unpacked");
    assert!(carried >= 10, "seed {seed}: the cases ran out before testing much");
}

/// Pieces of a reviewer's answer, valid and not.
const ANSWER_PIECES: &[&str] = &[
    r#"{"findings": ["#,
    r#"{"severity": "low", "message": "a"}"#,
    r#"{"severity": "critical", "path": "src/lib.rs", "line": 7, "message": "b"}"#,
    r#""severity""#,
    r#""high""#,
    r#""path": "../x""#,
    r#""approved": true"#,
    r#""score": 0"#,
    "]}",
    "}",
    "{",
    "[",
    ",",
    ":",
    "\"",
    "\\u0000",
    "```json\n",
    "\n```",
    "Looks fine. ",
    "\u{feff}",
    "é",
];

// Whatever a reviewer answers, reading it never panics, reads the same twice, and can
// only add to what the change needs.
#[test]
fn a_reviewers_answer_only_ever_adds_to_what_a_change_needs() {
    let (mut rng, seed) = Rng::from_env();
    let mut seal = Manifest::default();
    let file = |text: &str| Entry {
        kind: EntryKind::File { executable: false },
        digest: sha256(text.as_bytes()),
        size: text.len() as u64,
    };
    seal.insert("src/lib.rs", file("a - b")).unwrap();
    let mut after = seal.clone();
    after.insert("src/lib.rs", file("a + b")).unwrap();
    let changes = seal.diff(&after);
    let patch = Patch::new(b"+a + b".to_vec(), after.tree_hash());
    let org = || ReviewRules::new("org");
    let base = Review::resolve(vec![org()])
        .unwrap()
        .assess(&seal, &changes, &patch, 1, &[])
        .unwrap();
    let review = Review::resolve(vec![
        org().reviewer(ReviewerRule::new("security", Some(Severity::High), 2, None).unwrap()),
    ])
    .unwrap();

    for _ in 0..iterations() / 10 {
        let mut text = String::new();
        for _ in 0..rng.below(12) {
            text.push_str(rng.pick(ANSWER_PIECES));
        }
        let verdict = Verdict::read("security", patch.tree(), Some(&text), None);
        assert_eq!(
            verdict,
            Verdict::read("security", patch.tree(), Some(&text), None),
            "seed {seed}: {text:?}"
        );
        let assessment = review
            .assess(&seal, &changes, &patch, 1, std::slice::from_ref(&verdict))
            .unwrap_or_else(|e| panic!("seed {seed}: {text:?}: {e}"));
        assert!(assessment.score >= base.score, "seed {seed}: {text:?}");
        for factor in &base.factors {
            assert!(assessment.factors.contains(factor), "seed {seed}: {text:?}");
        }
        for requirement in &base.requirements {
            assert!(assessment.requirements.contains(requirement), "seed {seed}: {text:?}");
        }
        let flagged = verdict.failure().is_some() || verdict.findings().iter().any(|f| f.severity >= Severity::High);
        assert_eq!(
            assessment.requirements.len(),
            base.requirements.len() + usize::from(flagged),
            "seed {seed}: {text:?}"
        );
        for finding in verdict.findings() {
            assert!(!finding.message.trim().is_empty() && finding.message.chars().count() <= 1000);
            if let Some(path) = &finding.path {
                assert_eq!(normalize_path(path).ok().as_deref(), Some(path.as_str()), "seed {seed}");
            }
        }
    }
}

/// Random paths a part may write.
fn random_reaches(rng: &mut Rng) -> Vec<String> {
    (0..1 + rng.below(3))
        .map(|_| match (rng.chance(4), rng.chance(60)) {
            (true, _) => "**".to_string(),
            (_, true) => format!("{}/**", random_path(rng)),
            _ => random_path(rng),
        })
        .collect()
}

// Two agents work at the same time only if their paths can't meet, so nothing one may
// write is ever something the other may write, not even by another spelling of its name.
#[test]
fn parts_that_work_at_once_never_own_the_same_file() {
    let (mut rng, seed) = Rng::from_env();
    let scope = EffectiveScope::resolve(&[ScopeRules::new("org", Some(&["**"]), &[], None).unwrap()]).unwrap();
    let (mut apart, mut met) = (0, 0);
    for round in 0..iterations() / 4 {
        let parts: Vec<Drafted> = (0..2)
            .map(|i| Drafted {
                title: format!("part {i}"),
                task: "Do it.".into(),
                paths: random_reaches(&mut rng),
                step: 1,
            })
            .collect();
        let Ok(plan) = Plan::new("Two parts.", parts.clone(), &scope, 4) else {
            met += 1;
            continue;
        };
        apart += 1;
        let narrowed: Vec<EffectiveScope> = plan.parts().iter().map(|part| part.narrow(&scope).unwrap()).collect();
        for _ in 0..20 {
            // A file of the first part's, spelled as it likes, or anything at all.
            let path = random_path(&mut rng);
            let twin = match rng.below(3) {
                0 => path.to_uppercase(),
                1 => path.to_lowercase(),
                _ => path.clone(),
            };
            assert!(
                narrowed[0].denial(&path).is_some() || narrowed[1].denial(&twin).is_some(),
                "seed {seed}, round {round}: {path} and {twin} belong to both of {parts:?}"
            );
        }
    }
    assert!(apart > 0 && met > 0, "seed {seed}: {apart} apart, {met} met");
}

fn json_text(text: &str) -> String {
    let escaped: String = text
        .chars()
        .map(|c| match c {
            '"' | '\\' => format!("\\{c}"),
            c if c.is_control() => format!("\\u{:04x}", c as u32),
            c => c.to_string(),
        })
        .collect();
    format!("\"{escaped}\"")
}

/// A plan with up to 13 tasks that wait for any of each other, for projects it may not know.
fn random_wish_plan(rng: &mut Rng, projects: &[&str], wild: bool) -> (String, usize, usize) {
    let (tasks, later) = (1 + rng.below(if wild { 13 } else { 12 }), rng.below(5));
    let project = |rng: &mut Rng| match wild && rng.chance(5) {
        true => json_text(&random_text(rng)),
        false => json_text(rng.pick(projects)),
    };
    let listed = |all: Vec<String>| all.join(",");
    let first = listed(
        (1..=tasks)
            .map(|own| {
                let below = if wild && rng.chance(5) { 14 } else { own };
                let waits = (0..rng.below(4)).map(|_| rng.below(below)).filter(|one| wild || *one > 0);
                let waits: BTreeSet<String> = waits.map(|one| one.to_string()).collect();
                let waits = listed(waits.into_iter().collect());
                let mut what = format!("Do it. {}", random_text(rng));
                what.retain(|c| wild || !c.is_control());
                let what = json_text(&what);
                let project = project(rng);
                format!(
                    r#"{{"project":{project},"title":"Task {own}","what":{what},"done_when":["It works"],"keep":[],"builds_on":[],"waits_for":[{waits}]}}"#
                )
            })
            .collect(),
    );
    let pieces = listed(
        (0..later)
            .map(|own| {
                format!(
                    r#"{{"project":{},"title":"Later {own}","what":"Do it too."}}"#,
                    project(rng)
                )
            })
            .collect(),
    );
    let plan = format!(
        r#"{{"plan":{{"wish":"A wish.","first":"A first version.","missing":[],"questions":[],"tasks":[{first}],"unchanged":[],"by_hand":[],"later":[{pieces}]}}}}"#
    );
    (plan, tasks, later)
}

// Whatever an agent plans and whatever a person takes out of it or adds: a task waits only for
// earlier ones, and two tasks of one project are never at work at once.
#[test]
fn the_tasks_of_a_wish_never_wait_in_circles_or_meet_in_a_project() {
    let (mut rng, seed) = Rng::from_env();
    let projects = ["shop-api", "shop-app", "infra"];
    let (mut read, mut refused) = (0, 0);
    for round in 0..iterations() / 4 {
        let wild = rng.chance(50);
        let (answer, tasks, later) = random_wish_plan(&mut rng, &projects, wild);
        let about = format!("seed {seed}, round {round}: {answer}");
        let end = (0..=rng.below(answer.len()))
            .rev()
            .find(|at| answer.is_char_boundary(*at));
        assert!(
            wish::Plan::read(&answer[..end.unwrap_or(0)], &projects).is_err(),
            "{about}"
        );
        let plan = match wish::Plan::read(&answer, &projects) {
            Ok(plan) => plan,
            Err(why) => {
                assert!(wild, "{why}: {about}");
                refused += 1;
                continue;
            }
        };
        read += 1;
        let some = |rng: &mut Rng, most: usize| -> BTreeSet<usize> { (1..=most).filter(|_| rng.chance(30)).collect() };
        let chosen = wish::Chosen {
            without: some(&mut rng, tasks),
            added: some(&mut rng, later),
            ..wish::Chosen::default()
        };
        let context = wish::Context {
            wish: "A wish.",
            unnamed: &[],
        };
        let left = tasks - chosen.without.len() + chosen.added.len();
        let Ok(jobs) = plan.jobs(&chosen, &context) else {
            assert_eq!(left, 0, "{about}");
            continue;
        };
        assert_eq!(jobs.len(), left, "{about}");
        // All that have to be merged before each one starts.
        let mut before: Vec<BTreeSet<usize>> = Vec::new();
        for (index, job) in jobs.iter().enumerate() {
            assert!(projects.contains(&job.project.as_str()), "{about}");
            assert!(job.waits_for.iter().all(|one| (1..=index).contains(one)), "{about}");
            let mut all = job.waits_for.clone();
            for one in &job.waits_for {
                all.extend(&before[one - 1]);
            }
            for (other, earlier) in jobs[..index].iter().enumerate() {
                assert!(earlier.project != job.project || all.contains(&(other + 1)), "{about}");
            }
            before.push(all);
        }
    }
    assert!(read > 0 && refused > 0, "seed {seed}: {read} read, {refused} refused");
}

// Whatever a few agents do to their own folders at the same time, the joined tree is the
// one all of their changes give, and the patch of the whole is that change.
#[test]
fn a_joined_tree_is_every_parts_change_and_nothing_else() {
    let (mut rng, seed) = Rng::from_env();
    let base = std::env::temp_dir().join(format!("tollgate-random-teams-{}", std::process::id()));
    let _cleanup = Trees(base.clone());
    let anywhere = EffectiveScope::resolve(&[ScopeRules::new("org", Some(&["**"]), &[], None).unwrap()]).unwrap();
    let folders = ["api", "web", "docs"];
    let mut joined = 0;

    for case in 0..(iterations() / 1000).clamp(20, 200) {
        let dir = base.join(case.to_string());
        let context = format!("seed {seed}, case {case}");
        let sealed = dir.join("sealed");
        let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        files.insert("README.md".into(), b"start\n".to_vec());
        for folder in folders {
            for i in 0..rng.below(5) {
                files.insert(format!("{folder}/{i}/file"), random_bytes(&mut rng));
            }
        }
        write_all(&sealed, &files);
        let seal = Seal {
            base_commit: "0".repeat(40),
            included: Vec::new(),
            manifest: Manifest::scan(&sealed).unwrap(),
            submodules: Vec::new(),
            dir: sealed,
        };
        let plan = Plan::new(
            "By folder.",
            folders
                .iter()
                .map(|folder| Drafted {
                    title: format!("the {folder}"),
                    task: "Change it.".into(),
                    paths: vec![format!("{folder}/**")],
                    step: 1,
                })
                .collect(),
            &anywhere,
            4,
        )
        .unwrap();

        let mut wanted = files.clone();
        let mut patches = Vec::new();
        for (part, folder) in plan.parts().iter().zip(folders) {
            let mut mine = files.clone();
            for _ in 0..rng.below(6) {
                let path = format!("{folder}/{}/file", rng.below(8));
                match rng.chance(30) {
                    true => mine.remove(&path),
                    false => mine.insert(path, random_bytes(&mut rng)),
                };
            }
            wanted.retain(|path, _| !path.starts_with(&format!("{folder}/")));
            wanted.extend(
                mine.iter()
                    .filter(|(path, _)| path.starts_with(&format!("{folder}/")))
                    .map(|(path, bytes)| (path.clone(), bytes.clone())),
            );
            let work = dir.join(folder);
            write_all(&work, &mine);
            let scope = part.narrow(&anywhere).unwrap();
            let inspection = scope::inspect(Mode::Build, &scope, &seal, &work).unwrap();
            assert!(inspection.report.passed(), "{context}: {:?}", inspection.report);
            patches.push(Patch::build(&seal, &work, &inspection, &dir.join("scratch")).unwrap());
        }
        let done: Vec<Done<'_>> = plan
            .parts()
            .iter()
            .zip(&patches)
            .map(|(part, patch)| Done { part, patch })
            .collect();
        let out = dir.join("joined");
        let made = join(&seal, &done, &out, &dir.join("joining")).unwrap();
        let expected = dir.join("expected");
        write_all(&expected, &wanted);
        assert_eq!(made, Manifest::scan(&expected).unwrap(), "{context}");
        joined += usize::from(made != seal.manifest);
    }
    assert!(joined > 0, "seed {seed}: no case changed anything");
}

/// A file with its execute bit, or a symlink with its target.
#[derive(Clone, PartialEq)]
enum Node {
    File(Vec<u8>, bool),
    Link(&'static str),
}

/// Names that sort around `a/`, need quoting in a patch, or mean something to Git.
const PATCHED_NAMES: &[&str] = &[
    "a",
    "a-",
    "a.b",
    "a0",
    "b",
    "src",
    "lib.rs",
    "x.bin",
    "é",
    "sp ace ",
    "q\"uote",
    "new\nline",
    "-flag",
    ".gitattributes",
    ".gitignore",
    ".gitmodules",
];

const ATTRIBUTES: &[&str] = &[
    "* text=auto eol=crlf",
    "* text eol=lf",
    "* binary",
    "* -diff",
    "* -text diff",
    "* ident",
    "* filter=lfs diff=lfs merge=lfs -text",
    "* working-tree-encoding=UTF-16",
    "*.rs diff=rust",
    "x.bin diff",
    "[attr]odd -diff",
    "a* odd",
    "* whitespace=cr-at-eol export-ignore",
];

const LINES: &[&str] = &[
    "fn one() {",
    "fn two() {",
    "    let x = 1;",
    "}",
    "",
    "$Id$",
    "\ttab",
    "caf\u{e9}",
    "trailing  ",
    "-- a/b",
];

fn patched_text(rng: &mut Rng) -> Vec<u8> {
    let end = if rng.chance(25) { "\r\n" } else { "\n" };
    let mut text: String = (0..rng.below(60))
        .map(|_| format!("{}{end}", rng.pick(LINES)))
        .collect();
    if rng.chance(20) {
        text.push_str("no newline at the end");
    }
    text.into_bytes()
}

fn patched_bytes(rng: &mut Rng, name: &str) -> Vec<u8> {
    match (name, rng.below(10)) {
        (".gitattributes", 0..=8) => (0..1 + rng.below(3))
            .map(|_| format!("{}\n", rng.pick(ATTRIBUTES)))
            .collect::<String>()
            .into_bytes(),
        (".gitignore", 0..=8) => b"*\n".to_vec(),
        (_, 0) => Vec::new(),
        (_, 1..=2) => random_bytes(rng),
        // Git looks for a NUL byte only at the start of a file.
        (_, 3) => {
            let mut late = b"a line of text\n".repeat(540 + rng.below(20));
            late.push(0);
            late
        }
        _ => patched_text(rng),
    }
}

/// Puts `node` at `path`, in place of whatever a tree can't hold beside it.
fn put(tree: &mut BTreeMap<String, Node>, path: String, node: Node) {
    let under = |path: &str, folder: &str| path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'));
    tree.retain(|other, _| !under(other, &path) && !under(&path, other));
    tree.insert(path, node);
}

fn patched_path(rng: &mut Rng) -> String {
    let segments: Vec<&str> = (0..1 + rng.below(3)).map(|_| *rng.pick(PATCHED_NAMES)).collect();
    segments.join("/")
}

fn patched_node(rng: &mut Rng, path: &str) -> Node {
    Node::File(patched_bytes(rng, path.rsplit('/').next().unwrap()), rng.chance(20))
}

/// What an agent may leave of `sealed`: anything but a new or changed symlink.
fn changed_tree(rng: &mut Rng, sealed: &BTreeMap<String, Node>) -> BTreeMap<String, Node> {
    let mut tree = sealed.clone();
    for _ in 0..1 + rng.below(5) {
        let known: Vec<String> = tree.keys().cloned().collect();
        let path = match known.is_empty() || rng.chance(30) {
            true => patched_path(rng),
            false => rng.pick(&known).clone(),
        };
        let old = tree.get(&path).cloned();
        match (rng.below(8), old) {
            (0, Some(_)) => drop(tree.remove(&path)),
            (1, Some(Node::File(bytes, executable))) => put(&mut tree, path, Node::File(bytes, !executable)),
            (2..=4, Some(Node::File(mut bytes, executable))) if !bytes.is_empty() => {
                let at = rng.below(bytes.len());
                let to = (at + rng.below(12)).min(bytes.len());
                bytes.splice(at..to, rng.pick(LINES).bytes());
                put(&mut tree, path, Node::File(bytes, executable));
            }
            // Moved, which must not become a rename in the patch.
            (5, Some(Node::File(bytes, executable))) => {
                tree.remove(&path);
                put(&mut tree, patched_path(rng), Node::File(bytes, executable));
            }
            // A file, or a symlink, becomes a folder.
            (6, _) => {
                let inside = format!("{path}/{}", rng.pick(PATCHED_NAMES));
                let node = patched_node(rng, &inside);
                put(&mut tree, inside, node);
            }
            // A folder becomes a file.
            (7, _) if path.contains('/') => {
                let folder = path.rsplit_once('/').unwrap().0.to_string();
                let node = patched_node(rng, &folder);
                put(&mut tree, folder, node);
            }
            _ => {
                let node = patched_node(rng, &path);
                put(&mut tree, path, node);
            }
        }
    }
    tree
}

fn write_nodes(root: &Path, tree: &BTreeMap<String, Node>) {
    fs::create_dir_all(root).unwrap();
    for (path, node) in tree {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        match node {
            Node::File(bytes, executable) => {
                fs::write(&path, bytes).unwrap();
                let mode = if *executable { 0o755 } else { 0o644 };
                fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
            }
            Node::Link(target) => symlink(target, &path).unwrap(),
        }
    }
}

/// The patch as it was built up to 1.0.0, with every sealed file in the throwaway repository,
/// or `None` where that refused. Approvals bind to these bytes, so they stay what they were.
fn patch_of_the_whole_tree(seal: &Seal, work: &Path, changes: &[Change], scratch: &Path) -> Option<Vec<u8>> {
    let tree = scratch.join("tree");
    let git = |args: &[&str]| {
        let mut command = Command::new("git");
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("GIT_") {
                command.env_remove(key);
            }
        }
        command
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .stdin(Stdio::null());
        for setting in [
            "core.autocrlf=false",
            "core.safecrlf=false",
            "core.precomposeUnicode=false",
            "core.fileMode=true",
            "core.symlinks=true",
            "core.excludesFile=/dev/null",
            "core.hooksPath=/dev/null",
            "core.fsmonitor=false",
            "gc.auto=0",
            "user.name=Tollgate",
            "user.email=tollgate@localhost",
            "commit.gpgSign=false",
        ] {
            command.args(["-c", setting]);
        }
        let output = command
            .arg("--git-dir")
            .arg(scratch.join("git"))
            .arg("--work-tree")
            .arg(&tree)
            .arg("--attr-source=4b825dc642cb6eb9a060e54bf8d69288fbee4904")
            .args(args)
            .output()
            .unwrap();
        output.status.success().then_some(output.stdout)
    };

    fs::create_dir(scratch).unwrap();
    copy_tree(&seal.dir, &tree).unwrap();
    git(&["init", "--quiet"])?;
    git(&["add", "--all", "--force"])?;
    git(&["commit", "--quiet", "--no-verify", "--allow-empty", "-m", "sealed"])?;
    for change in changes {
        let target = tree.join(&change.path);
        fs::create_dir_all(target.parent().unwrap()).ok()?;
        if change.kind != ChangeKind::Added {
            fs::remove_file(&target).ok()?;
        }
        if change.after.is_some() {
            // A folder is still there when a file takes its place, and that is refused.
            if fs::symlink_metadata(&target).is_ok() {
                return None;
            }
            fs::copy(work.join(&change.path), &target).unwrap();
        }
    }
    assert_eq!(
        Manifest::scan(&tree).unwrap().tree_hash(),
        Manifest::scan(work).unwrap().tree_hash()
    );
    git(&["add", "--all", "--force"])?;
    git(&[
        "diff",
        "--cached",
        "--binary",
        "--full-index",
        "--no-renames",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "HEAD",
    ])
}

// Approvals bind to a patch's bytes. Whatever is in the tree and whatever changed, they are
// the ones a repository with every sealed file gives, and a source or work tree that changed
// since the inspection is refused. A file in place of a folder got no patch that way, so there
// applying it has to show that it is right.
#[test]
fn a_patch_has_the_bytes_the_whole_tree_gives() {
    let (mut rng, seed) = Rng::from_env();
    let base = std::env::temp_dir().join(format!("tollgate-random-patches-{}", std::process::id()));
    let _cleanup = Trees(base.clone());
    let (mut built, mut refused, mut files_for_folders, mut folders, mut links, mut tampered) = (0, 0, 0, 0, 0, 0);

    for case in 0..(iterations() / 400).max(20) {
        let dir = base.join(case.to_string());
        let context = format!("seed {seed}, case {case}");
        let mut files = BTreeMap::new();
        for _ in 0..rng.below(16) {
            let mut path = patched_path(&mut rng);
            // Git refuses this name, and a symlink at or in `.gitmodules`.
            if rng.chance(1) {
                path.push_str("/git~1");
            }
            let node = match rng.chance(15) {
                true => Node::Link(rng.pick(TARGETS)),
                false => patched_node(&mut rng, &path),
            };
            put(&mut files, path, node);
        }
        let changed = changed_tree(&mut rng, &files);
        let (sealed, work, scratch) = (dir.join("sealed"), dir.join("work"), dir.join("scratch"));
        write_nodes(&sealed, &files);
        write_nodes(&work, &changed);
        let seal = Seal {
            base_commit: "0".repeat(40),
            included: Vec::new(),
            manifest: Manifest::scan(&sealed).unwrap(),
            submodules: Vec::new(),
            dir: sealed.clone(),
        };
        let wanted = Manifest::scan(&work).unwrap();
        let changes = seal.manifest.diff(&wanted);
        let inspection = Inspection {
            report: ScopeReport {
                changed: changes.len(),
                violations: Vec::new(),
            },
            changes,
        };
        let paths: Vec<&str> = inspection.changes.iter().map(|change| change.path.as_str()).collect();

        let before = patch_of_the_whole_tree(&seal, &work, &inspection.changes, &dir.join("whole"));
        let now = Patch::build(&seal, &work, &inspection, &scratch);
        assert!(!scratch.exists(), "{context}: the throwaway repository was left behind");
        let for_a_folder = inspection.changes.iter().any(|change| {
            change.after.is_some() && paths.iter().any(|path| path.starts_with(&format!("{}/", change.path)))
        });
        if let Ok(now) = &now {
            assert_eq!(now.tree(), wanted.tree_hash(), "{context}");
            let applied = now.apply(&seal, &dir.join("applied")).unwrap();
            assert_eq!(applied.tree_hash(), wanted.tree_hash(), "{context}: {paths:?}");
        }
        match (&before, &now) {
            (Some(before), Ok(now)) => {
                assert_eq!(
                    String::from_utf8_lossy(now.bytes()),
                    String::from_utf8_lossy(before),
                    "{context}: {paths:?}"
                );
                assert_eq!(now.bytes(), before, "{context}: {paths:?}");
                built += 1;
            }
            (None, Ok(_)) if for_a_folder => files_for_folders += 1,
            (None, Err(Error::InvalidPath { reason, .. })) if reason.starts_with("Git doesn't take") => refused += 1,
            _ => panic!("{context}: {paths:?} gave {before:?} before and {now:?} now"),
        }
        folders += usize::from(
            now.is_ok()
                && inspection.changes.iter().any(|change| {
                    change.before.is_some() && paths.iter().any(|path| path.starts_with(&format!("{}/", change.path)))
                }),
        );
        links += usize::from(
            now.is_ok()
                && inspection
                    .changes
                    .iter()
                    .any(|change| change.before.is_some_and(|entry| entry.kind == EntryKind::Symlink)),
        );

        for (root, tree) in [(&sealed, &files), (&work, &changed)] {
            let known: Vec<&String> = tree
                .iter()
                .filter(|(_, node)| matches!(node, Node::File(..)))
                .map(|(path, _)| path)
                .collect();
            if known.is_empty() {
                continue;
            }
            let path = root.join(rng.pick(&known));
            let bytes = fs::read(&path).unwrap();
            fs::write(&path, [bytes.as_slice(), b"\n"].concat()).unwrap();
            let late = Patch::build(&seal, &work, &inspection, &scratch);
            assert!(
                matches!(late, Err(Error::TreeMismatch { .. })),
                "{context}: {path:?} changed and gave {late:?}"
            );
            assert!(!scratch.exists(), "{context}: a refused patch left files");
            fs::write(&path, bytes).unwrap();
            tampered += 1;
        }
        remove_tree(&dir).unwrap();
    }
    eprintln!(
        "patches: {built} the same, {refused} refused by both, {files_for_folders} with a file in a folder's place, \
         {folders} with a folder in a file's place, {links} that replace or remove a symlink, {tampered} refused after a late change"
    );
    assert!(
        built > 10 && files_for_folders > 0 && folders > 0 && links > 0 && tampered > 10,
        "seed {seed}: the cases ran out before testing much"
    );
}

const PLACES: &[&str] = &[
    "tests/**",
    "**/tests/**",
    "**/*.test.*",
    "**/*_test.*",
    "spec",
    "src/*/checks/**",
    "src/tests/unit/**",
    "?.rs",
    "**",
];

const TESTISH: &[&str] = &[
    "src",
    "tests",
    "Tests",
    "spec",
    "checks",
    "unit",
    "a.test.ts",
    "b_TEST.go",
    "c.rs",
    "d.",
    "e",
];

// Whatever the rules name as places for tests, no file is one that both the test writer and
// whoever writes the code may change, not even by another spelling of its name. And neither
// may change anything the run's own rules don't allow.
#[test]
fn no_file_belongs_to_a_test_writer_and_a_coder() {
    let (mut rng, seed) = Rng::from_env();
    let (mut tests, mut code) = (0, 0);
    for round in 0..iterations() / 4 {
        let mut some = |list: &[&'static str], most: usize| -> Vec<&'static str> {
            (0..1 + rng.below(most)).map(|_| *rng.pick(list)).collect()
        };
        let (first, second) = (some(PLACES, 3), some(PLACES, 3));
        let (writable, protected) = (
            some(&["**", "src/**", "tests/**"], 2),
            some(&["src/tests/**", "docs/**"], 1),
        );
        let levels: Vec<(&str, &[&str])> = match rng.below(3) {
            0 => Vec::new(),
            1 => vec![("org", &first)],
            _ => vec![("org", &first), ("repo", &second)],
        };
        let places = TestPlaces::resolve(&levels).unwrap();
        let rules = ScopeRules::new("org", Some(&writable), &protected, None).unwrap();
        let scope = EffectiveScope::resolve(&[rules]).unwrap();
        let (writer, coder) = (places.writer(&scope), places.coder(&scope));
        places.refusal(&scope);
        for _ in 0..20 {
            let path = (0..1 + rng.below(4))
                .map(|_| *rng.pick(TESTISH))
                .collect::<Vec<_>>()
                .join("/");
            let twin = match rng.below(3) {
                0 => path.to_uppercase(),
                1 => path.to_lowercase(),
                _ => path.clone(),
            };
            let context = format!("seed {seed}, round {round}: {path} and {twin} under {levels:?}");
            assert!(
                writer.denial(&path).is_some() || coder.denial(&twin).is_some(),
                "{context}"
            );
            for one in [&writer, &coder] {
                assert!(
                    one.denial(&path).is_some() || scope.denial(&path).is_none(),
                    "{context}"
                );
            }
            tests += usize::from(writer.denial(&path).is_none());
            code += usize::from(coder.denial(&path).is_none());
        }
    }
    assert!(tests > 0 && code > 0, "seed {seed}: {tests} tests, {code} code");
}

// An earlier change, carried on one side after the other, is that change again.
#[test]
fn the_two_sides_of_a_change_add_up_to_it() {
    let (mut rng, seed) = Rng::from_env();
    let base = std::env::temp_dir().join(format!("tollgate-random-sides-{}", std::process::id()));
    let _cleanup = Trees(base.clone());
    let anywhere = EffectiveScope::resolve(&[ScopeRules::new("org", Some(&["**"]), &[], None).unwrap()]).unwrap();
    let places = TestPlaces::resolve(&[("org", &["tests/**", "**/*.test.*"])]).unwrap();
    let paths: Vec<String> = ["tests", "src", "web"]
        .iter()
        .flat_map(|folder| (0..4).flat_map(move |i| [format!("{folder}/{i}/file"), format!("{folder}/{i}.test.ts")]))
        .collect();
    let mut both = 0;

    for case in 0..(iterations() / 1000).clamp(20, 200) {
        let dir = base.join(case.to_string());
        let context = format!("seed {seed}, case {case}");
        let mut some = |of: &mut BTreeMap<String, Vec<u8>>| {
            for path in &paths {
                match rng.below(4) {
                    0 => drop(of.remove(path)),
                    1 => drop(of.insert(path.clone(), random_bytes(&mut rng))),
                    _ => {}
                }
            }
        };
        let mut files = BTreeMap::from([("README.md".to_string(), b"start\n".to_vec())]);
        some(&mut files);
        write_all(&dir.join("sealed"), &files);
        some(&mut files);
        write_all(&dir.join("whole"), &files);
        let seal = |dir: PathBuf| Seal {
            base_commit: "0".repeat(40),
            included: Vec::new(),
            manifest: Manifest::scan(&dir).unwrap(),
            submodules: Vec::new(),
            dir,
        };
        let source = seal(dir.join("sealed"));
        let scratch = dir.join("scratch");
        let inspection = scope::inspect(Mode::Build, &anywhere, &source, &dir.join("whole")).unwrap();
        let whole = Patch::build(&source, &dir.join("whole"), &inspection, &scratch).unwrap();

        let tests = carried(&source, &whole, &source, &places, Side::Tests, &scratch).unwrap();
        let made = tests.apply(&source, &dir.join("tests")).unwrap();
        assert!(
            source
                .manifest
                .diff(&made)
                .iter()
                .all(|change| places.holds(&change.path)),
            "{context}"
        );
        let after = seal(dir.join("tests"));
        let code = carried(&source, &whole, &after, &places, Side::Code, &scratch).unwrap();
        let made = code.apply(&after, &dir.join("code")).unwrap();
        assert!(
            after
                .manifest
                .diff(&made)
                .iter()
                .all(|change| !places.holds(&change.path)),
            "{context}"
        );
        assert_eq!(made, Manifest::scan(&dir.join("whole")).unwrap(), "{context}");
        both += usize::from(!tests.is_empty() && !code.is_empty());
    }
    assert!(both > 0, "seed {seed}: no case changed both sides");
}

fn random_bytes(rng: &mut Rng) -> Vec<u8> {
    (0..rng.below(60)).map(|_| rng.next() as u8).collect()
}

fn write_all(root: &Path, files: &BTreeMap<String, Vec<u8>>) {
    for (path, bytes) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
}
