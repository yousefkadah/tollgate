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
//! Matching is case-sensitive, like Git. Paths must be clean and relative; see
//! [`normalize_path`].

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

        Ok(Pattern {
            source: pattern.to_string(),
            segments,
        })
    }

    /// The pattern as written.
    pub fn as_str(&self) -> &str {
        &self.source
    }

    /// Whether the pattern matches `path` itself or one of its ancestor directories.
    ///
    /// `path` must already be normalized (see [`normalize_path`]).
    pub fn matches(&self, path: &str) -> bool {
        let parts: Vec<&str> = path.split('/').collect();
        (1..=parts.len()).any(|len| match_segments(&self.segments, &parts[..len]))
    }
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
