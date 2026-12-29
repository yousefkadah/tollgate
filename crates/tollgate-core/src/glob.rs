//! Repo-relative path patterns.
//!
//! Patterns are anchored at the repository root and use `/` as the separator:
//!
//! - `*` matches any run of characters inside one path segment.
//! - `?` matches exactly one character inside one path segment.
//! - `**` as a whole segment matches zero or more segments.
//!
//! A pattern that matches a directory also matches everything beneath it, so `tests`,
//! `tests/` and `tests/**` all cover `tests/unit/parser.rs`. To match a file name at any
//! depth, write `**/*.lock`.
//!
//! Matching is case-sensitive, like Git. Protected paths also match the way macOS and
//! Windows compare names by default ([`Pattern::matches_any_case`], [`fold_path`]), so a
//! name that differs only in case can't slip past them on such a checkout. Paths must be
//! clean and relative; see [`normalize_path`].

use std::fmt;

use crate::{Error, Result};

/// Checks that a path is a clean, repo-relative path and returns it without a leading
/// `./` or trailing `/`.
///
/// Rejected: empty paths, absolute paths, `.` or `..` segments, empty segments (`a//b`),
/// backslashes and NUL bytes. Rejecting rather than resolving `..` matters: a path that
/// climbs out of the repo must never be compared against rules as if it were inside it.
pub fn normalize_path(path: &str) -> Result<String> {
    let invalid = |reason| Error::InvalidPath {
        path: path.to_string(),
        reason,
    };
    let trimmed = path.strip_prefix("./").unwrap_or(path);
    let trimmed = trimmed.strip_suffix('/').unwrap_or(trimmed);
    if trimmed.is_empty() {
        return Err(invalid("path is empty"));
    }
    if trimmed.starts_with('/') {
        return Err(invalid("path must be relative to the repository root"));
    }
    if trimmed.contains('\\') {
        return Err(invalid("path must use '/' as the separator"));
    }
    if trimmed.contains('\0') {
        return Err(invalid("path contains a NUL byte"));
    }
    for segment in trimmed.split('/') {
        match segment {
            "" => return Err(invalid("path has an empty segment")),
            "." | ".." => return Err(invalid("path has a '.' or '..' segment")),
            _ => {}
        }
    }
    Ok(trimmed.to_string())
}

/// `path` as macOS and Windows compare names by default: letter case ignored, and in each
/// segment the NTFS stream name (`add.rs::$DATA` is `add.rs`) and the trailing dots and
/// spaces Windows drops removed. Two paths with the same folded form can name the same
/// file on such a checkout, so one overwrites the other.
///
/// Where it is unsure it treats more names as the same: each character is upper-cased
/// and then lower-cased, which joins `ſ` with `s` and `ß` with `ss` as case folding does,
/// and also `ı` with `i`, which it doesn't. Unicode normalization isn't applied, apart
/// from the two characters whose canonical form is ASCII punctuation (U+037E is `;`,
/// U+1FEF is `` ` ``); the Kelvin sign already folds to `k`. So a pattern written in
/// ASCII matches a path whatever form its letters take, but two spellings of `é` stay
/// apart. Windows short names (`GITHUB~1`) aren't modeled.
pub fn fold_path(path: &str) -> String {
    path.split('/').map(fold_segment).collect::<Vec<_>>().join("/")
}

fn fold_segment(segment: &str) -> String {
    let name = match segment.split_once(':') {
        Some((name, _)) if !name.is_empty() => name,
        _ => segment,
    };
    let trimmed = name.trim_end_matches(['.', ' ']);
    let kept = if trimmed.is_empty() { name } else { trimmed };
    kept.chars()
        .map(|c| match c {
            '\u{037E}' => ';',
            '\u{1FEF}' => '`',
            other => other,
        })
        .flat_map(char::to_uppercase)
        .flat_map(char::to_lowercase)
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Segment {
    AnyDepth,
    Glob(String),
}

/// A compiled path pattern.
#[derive(Clone, PartialEq, Eq)]
pub struct Pattern {
    source: String,
    segments: Vec<Segment>,
    /// The segments with [`fold_path`] applied, for [`Pattern::matches_any_case`].
    folded: Vec<Segment>,
}

impl Pattern {
    /// Parses a pattern.
    pub fn new(pattern: &str) -> Result<Pattern> {
        let invalid = |reason| Error::InvalidPattern {
            pattern: pattern.to_string(),
            reason,
        };
        let body = pattern.strip_prefix("./").unwrap_or(pattern);
        let body = body.strip_suffix('/').unwrap_or(body);
        if body.is_empty() {
            return Err(invalid("pattern is empty"));
        }
        if body.starts_with('/') {
            return Err(invalid("patterns are relative to the repository root"));
        }
        if body.contains('\\') || body.contains('\0') {
            return Err(invalid("pattern contains a backslash or NUL byte"));
        }

        let mut segments = Vec::new();
        for segment in body.split('/') {
            match segment {
                "" => return Err(invalid("pattern has an empty segment")),
                "." | ".." => return Err(invalid("pattern has a '.' or '..' segment")),
                "**" => {
                    if segments.last() != Some(&Segment::AnyDepth) {
                        segments.push(Segment::AnyDepth);
                    }
                }
                s if s.contains("**") => {
                    return Err(invalid("'**' must be a whole path segment"));
                }
                s => segments.push(Segment::Glob(s.to_string())),
            }
        }

        let folded = segments
            .iter()
            .map(|segment| match segment {
                Segment::AnyDepth => Segment::AnyDepth,
                Segment::Glob(glob) => Segment::Glob(fold_segment(glob)),
            })
            .collect();
        Ok(Pattern {
            source: pattern.to_string(),
            segments,
            folded,
        })
    }

    /// The pattern as written.
    pub fn as_str(&self) -> &str {
        &self.source
    }

    /// The folder or file its first segments name, up to the first wildcard. Empty if it
    /// starts with one.
    pub(crate) fn root(&self) -> String {
        let named = self.segments.iter().map_while(|segment| match segment {
            Segment::Glob(glob) if !glob.contains(['*', '?']) => Some(glob.as_str()),
            _ => None,
        });
        named.collect::<Vec<_>>().join("/")
    }

    /// Whether the pattern could match some path inside `folder`, going by the segments it
    /// starts with that hold no wildcard. It may say yes where nothing would match.
    pub(crate) fn may_match_in(&self, folder: &str) -> bool {
        let root = self.root();
        root.is_empty()
            || root
                .split('/')
                .zip(folder.split('/'))
                .all(|(named, segment)| named == segment)
    }

    /// Whether the pattern matches `path` itself or one of its ancestor directories.
    ///
    /// `path` must already be normalized (see [`normalize_path`]).
    pub fn matches(&self, path: &str) -> bool {
        let parts: Vec<&str> = path.split('/').collect();
        (1..=parts.len()).any(|len| match_segments(&self.segments, &parts[..len]))
    }

    /// Whether the pattern matches `path` as written, or once both are folded the way
    /// macOS and Windows compare names ([`fold_path`]). Protected paths match this way:
    /// on such a checkout `Tests/add.rs` or `tests./add.rs` would overwrite
    /// `tests/add.rs`.
    ///
    /// `path` must already be normalized (see [`normalize_path`]).
    pub fn matches_any_case(&self, path: &str) -> bool {
        if self.matches(path) {
            return true;
        }
        let folded = fold_path(path);
        let parts: Vec<&str> = folded.split('/').collect();
        (1..=parts.len()).any(|len| match_segments(&self.folded, &parts[..len]))
    }

    /// Whether some path matches this pattern and `other`, both as written.
    pub fn meets(&self, other: &Pattern) -> bool {
        meet(&self.segments, &other.segments, true, any_depth, |one, other| {
            let (one, other) = (one.name(), other.name());
            meet(&one, &other, false, any_run, |a, b| a == b || *a == '?' || *b == '?')
        })
    }

    /// Whether this pattern matches everything that `other` matches, the way protected paths
    /// do ([`Pattern::matches_any_case`]). It says no where it isn't sure.
    pub fn covers(&self, other: &Pattern) -> bool {
        let covers = |wide: &[Segment], narrow: &[Segment]| {
            cover(wide, narrow, true, any_depth, |wide, narrow| {
                cover(&wide.name(), &narrow.name(), false, any_run, |a, b| a == b || *a == '?')
            })
        };
        let loose: Vec<Segment> = other.folded.iter().map(Segment::loosened).collect();
        covers(&self.segments, &other.segments) || covers(&self.folded, &loose)
    }
}

impl Segment {
    /// A folded segment that also matches whatever [`fold_path`] makes of the names this one
    /// matched before. Where a wildcard stands, that can cut a name off or make two letters of
    /// one, so anything may follow there.
    fn loosened(&self) -> Segment {
        match self {
            Segment::AnyDepth => Segment::AnyDepth,
            Segment::Glob(glob) => Segment::Glob(match glob.find(['*', '?']) {
                Some(at) => format!("{}*", glob[..at].trim_end_matches(['.', ' '])),
                None => glob.clone(),
            }),
        }
    }

    fn name(&self) -> Vec<char> {
        match self {
            Segment::AnyDepth => Vec::new(),
            Segment::Glob(glob) => glob.chars().collect(),
        }
    }
}

fn any_depth(segment: &Segment) -> bool {
    *segment == Segment::AnyDepth
}

fn any_run(character: &char) -> bool {
    *character == '*'
}

/// Whether one text can be read along both patterns, given as their steps: segments of a path,
/// or characters of a segment. `any` is a step that stands for any number of others, and `same`
/// says whether two steps go together. A path goes on `beneath` where a pattern ends.
fn meet<T>(one: &[T], other: &[T], beneath: bool, any: fn(&T) -> bool, same: impl Fn(&T, &T) -> bool) -> bool {
    let ends = |rest: &[T]| beneath || rest.iter().all(any);
    // For each step of `other`, whether what follows from there goes with the rest of `one`.
    let mut after: Vec<bool> = (0..=other.len()).map(|at| ends(&other[at..])).collect();
    for (at, step) in one.iter().enumerate().rev() {
        let mut here = vec![ends(&one[at..]); other.len() + 1];
        for (with, beside) in other.iter().enumerate().rev() {
            here[with] = match any(step) || any(beside) {
                true => after[with] || here[with + 1],
                false => same(step, beside) && after[with + 1],
            };
        }
        after = here;
    }
    after[0]
}

/// Whether whatever can be read along `narrow` can be along `wide`, both given as in [`meet`].
/// `holds` says whether a step of `wide` stands for all that one of `narrow` does.
fn cover<T>(wide: &[T], narrow: &[T], beneath: bool, any: fn(&T) -> bool, holds: impl Fn(&T, &T) -> bool) -> bool {
    let mut after: Vec<bool> = (0..=narrow.len()).map(|at| beneath || at == narrow.len()).collect();
    for (at, step) in wide.iter().enumerate().rev() {
        let mut here = vec![wide[at..].iter().all(any); narrow.len() + 1];
        for (with, within) in narrow.iter().enumerate().rev() {
            here[with] = match any(step) {
                true => after[with] || here[with + 1],
                false => !any(within) && holds(step, within) && after[with + 1],
            };
        }
        after = here;
    }
    after[0]
}

impl fmt::Debug for Pattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Pattern({:?})", self.source)
    }
}

impl fmt::Display for Pattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.source)
    }
}

/// Parses a list of patterns, failing on the first invalid one.
pub fn patterns<I, S>(sources: I) -> Result<Vec<Pattern>>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    sources.into_iter().map(|s| Pattern::new(s.as_ref())).collect()
}

/// The first pattern in `set` that matches `path`, if any.
pub fn first_match<'a>(set: &'a [Pattern], path: &str) -> Option<&'a Pattern> {
    set.iter().find(|p| p.matches(path))
}

fn match_segments(pattern: &[Segment], path: &[&str]) -> bool {
    match pattern.split_first() {
        None => path.is_empty(),
        Some((Segment::AnyDepth, rest)) => (0..=path.len()).any(|skip| match_segments(rest, &path[skip..])),
        Some((Segment::Glob(glob), rest)) => match path.split_first() {
            Some((first, remaining)) => match_segment(glob, first) && match_segments(rest, remaining),
            None => false,
        },
    }
}

fn match_segment(glob: &str, text: &str) -> bool {
    let glob: Vec<char> = glob.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let (mut g, mut t) = (0, 0);
    let mut backtrack: Option<(usize, usize)> = None;

    while t < text.len() {
        if g < glob.len() && (glob[g] == '?' || glob[g] == text[t]) {
            g += 1;
            t += 1;
        } else if g < glob.len() && glob[g] == '*' {
            backtrack = Some((g, t));
            g += 1;
        } else if let Some((star, consumed)) = backtrack {
            g = star + 1;
            t = consumed + 1;
            backtrack = Some((star, consumed + 1));
        } else {
            return false;
        }
    }
    while g < glob.len() && glob[g] == '*' {
        g += 1;
    }
    g == glob.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(pattern: &str, path: &str) -> bool {
        Pattern::new(pattern).unwrap().matches(path)
    }

    #[test]
    fn folding_joins_names_that_macos_and_windows_treat_as_one() {
        for (path, folded) in [
            ("Tests/Add.rs", "tests/add.rs"),
            ("tests./add.rs. ", "tests/add.rs"),
            ("STRASSE/stra\u{df}e", "strasse/strasse"),
            ("te\u{17f}ts", "tests"),
            ("\u{212a}eys", "keys"),
            ("a\u{37e}b\u{1fef}c", "a;b`c"),
            ("tests/add.rs::$DATA", "tests/add.rs"),
            ("tests. :x/add.rs", "tests/add.rs"),
            (":x", ":x"),
            ("...", "..."),
            ("x/ . /y", "x/ . /y"),
        ] {
            assert_eq!(fold_path(path), folded, "{path:?}");
        }
    }

    #[test]
    fn protected_patterns_can_match_any_case() {
        let tests = Pattern::new("tests/**").unwrap();
        assert!(tests.matches_any_case("tests/add.rs"));
        assert!(tests.matches_any_case("Tests/add.rs"));
        assert!(tests.matches_any_case("TESTS./add.rs"));
        assert!(!tests.matches("Tests/add.rs"));
        assert!(!tests.matches_any_case("tests-old/add.rs"));

        let lock = Pattern::new("**/*.LOCK").unwrap();
        assert!(lock.matches_any_case("crates/x/cargo.lock"));
        assert!(
            Pattern::new("?").unwrap().matches_any_case("\u{df}"),
            "as written still counts"
        );
    }

    #[test]
    fn exact_and_directory_matches() {
        assert!(m("Cargo.toml", "Cargo.toml"));
        assert!(!m("Cargo.toml", "crates/x/Cargo.toml"));
        assert!(m("tests", "tests/unit/parser.rs"));
        assert!(m("tests/", "tests/unit/parser.rs"));
        assert!(m("tests/**", "tests/unit/parser.rs"));
        assert!(!m("tests", "testsuite/a.rs"));
        assert!(!m("src/auth", "src/authz.rs"));
    }

    #[test]
    fn single_segment_wildcards() {
        assert!(m("src/*.rs", "src/lib.rs"));
        assert!(!m("src/*.rs", "src/http/mod.rs"));
        assert!(m("src/?ib.rs", "src/lib.rs"));
        assert!(!m("src/?ib.rs", "src/glib.rs"));
        assert!(m("*.md", "README.md"));
        assert!(m("a*b*c", "aXXbYYc"));
        assert!(!m("a*b*c", "aXXbYY"));
    }

    #[test]
    fn any_depth() {
        assert!(m("**/*.lock", "Cargo.lock"));
        assert!(m("**/*.lock", "web/app/package.lock"));
        assert!(m("src/**/mod.rs", "src/mod.rs"));
        assert!(m("src/**/mod.rs", "src/http/handlers/mod.rs"));
        assert!(m("**", "anything/at/all.txt"));
        assert!(m(".github/**", ".github/workflows/ci.yml"));
    }

    #[test]
    fn two_patterns_meet_where_one_path_matches_both() {
        let meet = |one: &str, other: &str| {
            let (one, other) = (Pattern::new(one).unwrap(), Pattern::new(other).unwrap());
            assert_eq!(one.meets(&other), other.meets(&one), "{one} and {other}");
            one.meets(&other)
        };
        for (one, other) in [
            ("**", "docs/**"),
            ("tests/**", "tests"),
            ("tests", "tests/unit/add.rs"),
            // Neither is inside the other, and `apps/web/tests/a.ts` is in both.
            ("apps/**", "**/tests/**"),
            ("apps/*/src/**", "**/src/db/**"),
            ("**/*.php", "tests/**"),
            ("**/test_*", "**/*.py"),
            ("a*c", "*bc"),
            ("src/?.rs", "src/*.rs"),
        ] {
            assert!(meet(one, other), "{one} and {other}");
        }
        for (one, other) in [
            ("src/**", "tests/**"),
            ("src/*.rs", "src/*.ts"),
            ("tests/unit/**", "tests/api/**"),
            ("packages/*/src/**", "packages/api/docs/**"),
            ("src/??.rs", "src/a.rs"),
            // Files are named exactly, as Git names them.
            ("Tests/**", "tests/**"),
        ] {
            assert!(!meet(one, other), "{one} and {other}");
        }
    }

    #[test]
    fn a_pattern_covers_another_that_matches_nothing_else() {
        let covers = |wide: &str, narrow: &str| Pattern::new(wide).unwrap().covers(&Pattern::new(narrow).unwrap());
        for (wide, narrow) in [
            ("**", "docs/**"),
            ("**", "**"),
            ("tests", "tests/**"),
            ("tests/**", "tests"),
            ("tests/**", "tests/unit/*.rs"),
            ("**/tests/**", "tests/**"),
            ("**/tests/**", "packages/api/tests/unit/**"),
            ("**/*.test.*", "web/**/*.test.ts"),
            ("*", "tests/**"),
            ("t*", "tests/**"),
            ("src/?.rs", "src/a.rs"),
            // A protected path is protected in any case.
            ("Tests/**", "tests/**"),
        ] {
            assert!(covers(wide, narrow), "{wide} and {narrow}");
        }
        for (wide, narrow) in [
            ("docs/**", "**"),
            ("tests/unit/**", "tests/**"),
            ("tests/**", "**/tests/**"),
            ("tests/**", "testing/**"),
            ("src/*.rs", "src/**"),
            ("src/?.rs", "src/*.rs"),
            ("**/*.test.ts", "**/*.test.*"),
        ] {
            assert!(!covers(wide, narrow), "{wide} and {narrow}");
        }
    }

    /// Every text of up to `most` of the `steps`, joined by `between`.
    fn texts(steps: &[&str], most: usize, between: &str) -> Vec<String> {
        let mut all: Vec<String> = steps.iter().map(|step| step.to_string()).collect();
        let mut longest = all.clone();
        for _ in 1..most {
            longest = longest
                .iter()
                .flat_map(|text| steps.iter().map(move |step| format!("{text}{between}{step}")))
                .collect();
            all.extend(longest.iter().cloned());
        }
        all
    }

    /// Compares each pair of patterns with what they say about each path.
    #[test]
    fn two_patterns_say_of_each_other_what_their_paths_say() {
        let folders = (
            texts(&["a", "b", "*", "**", "a*"], 3, "/"),
            texts(&["a", "b", "ab"], 5, "/"),
        );
        let names = (texts(&["a", "b", "*", "?"], 3, ""), texts(&["a", "b"], 6, ""));
        // What macOS and Windows compare in a way of their own.
        let odd = (
            texts(&["a", "A", "ß", "*", "?", ".", ":"], 3, ""),
            texts(&["a", "A", "ß", ".", ":", " "], 4, ""),
        );
        for (patterns, paths) in [folders, names, odd] {
            let patterns: Vec<Pattern> = patterns.iter().filter_map(|text| Pattern::new(text).ok()).collect();
            let said = |says: fn(&Pattern, &str) -> bool| -> Vec<Vec<bool>> {
                let of = |pattern: &Pattern| paths.iter().map(|path| says(pattern, path)).collect();
                patterns.iter().map(of).collect()
            };
            let (written, any_case) = (said(Pattern::matches), said(Pattern::matches_any_case));
            for (one, at) in patterns.iter().zip(0..) {
                for (other, with) in patterns.iter().zip(0..) {
                    let both = written[at]
                        .iter()
                        .zip(&written[with])
                        .any(|(one, other)| *one && *other);
                    assert_eq!(one.meets(other), both, "{one} and {other}");
                    if one.covers(other) {
                        let missed = any_case[at]
                            .iter()
                            .zip(&written[with])
                            .position(|(one, other)| *other && !*one);
                        assert_eq!(missed.map(|path| &paths[path]), None, "{one} and {other}");
                    }
                }
            }
        }
    }

    #[test]
    fn rejects_bad_patterns() {
        for bad in ["", "/etc/passwd", "a/../b", "a//b", "src/a**", "a\\b", "./"] {
            assert!(Pattern::new(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn normalizes_and_rejects_paths() {
        assert_eq!(normalize_path("./src/lib.rs").unwrap(), "src/lib.rs");
        assert_eq!(normalize_path("src/").unwrap(), "src");
        for bad in ["", "/abs", "a/../b", "a//b", "./", "..", "a\\b", "a/./b"] {
            assert!(normalize_path(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn first_match_reports_the_rule() {
        let set = patterns(["docs/**", "src/auth/**"]).unwrap();
        assert_eq!(
            first_match(&set, "src/auth/login.rs").map(Pattern::as_str),
            Some("src/auth/**")
        );
        assert!(first_match(&set, "src/lib.rs").is_none());
    }
}
