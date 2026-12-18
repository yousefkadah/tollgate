//! Thousands of generated hostile inputs for the parts that read untrusted paths:
//! path normalization, path patterns and the manifest scanner. Each checks invariants,
//! not examples, and must never panic. Dependency-free, so it runs on stable in CI; the
//! coverage-guided fuzz targets in `fuzz/` run nightly in CI.
//!
//! `TOLLGATE_FUZZ_SEED` and `TOLLGATE_FUZZ_ITERATIONS` replay or widen a run.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use tollgate_core::glob::{Pattern, normalize_path};
use tollgate_core::hash::sha256;
use tollgate_core::tree::{EntryKind, Manifest};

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
            }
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
