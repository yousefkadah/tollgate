//! CODEOWNERS files, as GitHub and GitLab read them.
//!
//! Tollgate reads the file from the sealed base revision, not from the agent's work tree,
//! so a change can never pick its own reviewers. The code host still enforces its own
//! rules on the draft pull request; this only tells the approver who owns what, early.
//!
//! Matching follows GitHub's documented rules: the last matching line wins, `*` stops at
//! `/`, `**` spans directories, a pattern with no inner `/` matches at any depth, and
//! `docs/*` matches files directly in `docs` but not deeper. GitLab sections
//! (`[Name]`, `^[Optional]`, default owners after the header) each contribute their own
//! last match.

use std::fs;
use std::path::Path;

/// Where GitHub looks for the file, in order.
pub const GITHUB_LOCATIONS: [&str; 3] = [".github/CODEOWNERS", "CODEOWNERS", "docs/CODEOWNERS"];

/// Where GitLab looks for the file, in order.
pub const GITLAB_LOCATIONS: [&str; 3] = ["CODEOWNERS", "docs/CODEOWNERS", ".gitlab/CODEOWNERS"];

/// Where Bitbucket Cloud looks for the file.
pub const BITBUCKET_LOCATIONS: [&str; 1] = [".bitbucket/CODEOWNERS"];

/// A parsed CODEOWNERS file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CodeOwners {
    sections: Vec<Section>,
    /// Lines that could not be used, with their 1-based line number and the reason.
    pub problems: Vec<(usize, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Section {
    name: Option<String>,
    optional: bool,
    rules: Vec<Rule>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Rule {
    pattern: Vec<String>,
    directory_only: bool,
    owners: Vec<String>,
}

/// Who owns one path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ownership {
    /// The repository-relative path.
    pub path: String,
    /// Its owners (`@user`, `@org/team` or an email address); empty if nobody owns it.
    pub owners: Vec<String>,
    /// Whether every owner comes from an optional GitLab section.
    pub optional: bool,
}

impl CodeOwners {
    /// Reads the first CODEOWNERS file found under `root` at one of `locations`.
    /// Returns the location used, or `None` if there is no such file.
    pub fn find(root: &Path, locations: &[&str]) -> Option<(String, CodeOwners)> {
        locations.iter().find_map(|location| {
            let path = root.join(location);
            let meta = fs::symlink_metadata(&path).ok()?;
            if !meta.is_file() {
                return None;
            }
            let text = fs::read_to_string(&path).ok()?;
            Some((location.to_string(), CodeOwners::parse(&text)))
        })
    }

    /// Parses a CODEOWNERS file. Lines that can't be used are skipped and listed in
    /// [`CodeOwners::problems`], as the code hosts do.
    pub fn parse(text: &str) -> CodeOwners {
        let mut owners = CodeOwners {
            sections: vec![Section::default()],
            problems: Vec::new(),
        };
        let mut defaults: Vec<String> = Vec::new();

        for (index, raw) in text.lines().enumerate() {
            let number = index + 1;
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((name, optional, section_defaults)) = section_header(line) {
                owners.sections.push(Section {
                    name: Some(name),
                    optional,
                    rules: Vec::new(),
                });
                defaults = section_defaults;
                continue;
            }

            let line = strip_comment(line);
            let mut tokens = split_tokens(&line).into_iter();
            let Some(pattern) = tokens.next() else { continue };
            if pattern.starts_with('!') || pattern.contains('[') {
                owners.problems.push((
                    number,
                    format!("`{pattern}`: negation and character ranges are not supported"),
                ));
                continue;
            }
            let mut entry_owners = Vec::new();
            let mut bad_owner = None;
            for token in tokens {
                if is_owner(&token) {
                    entry_owners.push(token);
                } else {
                    bad_owner = Some(token);
                    break;
                }
            }
            if let Some(token) = bad_owner {
                owners
                    .problems
                    .push((number, format!("`{token}` is not a user, team or email address")));
                continue;
            }
            if entry_owners.is_empty() {
                entry_owners = defaults.clone();
            }
            match compile(&pattern) {
                Some((segments, directory_only)) => owners.sections.last_mut().expect("a section").rules.push(Rule {
                    pattern: segments,
                    directory_only,
                    owners: entry_owners,
                }),
                None => owners
                    .problems
                    .push((number, format!("`{pattern}` is not a valid pattern"))),
            }
        }
        owners
    }

    /// The owners of `path`: in each section the last matching line decides, and the
    /// sections' answers are combined.
    pub fn owners_of(&self, path: &str) -> Ownership {
        let parts: Vec<&str> = path.split('/').collect();
        let mut owners: Vec<String> = Vec::new();
        let mut required = false;
        for section in &self.sections {
            let Some(rule) = section.rules.iter().rev().find(|rule| rule.matches(&parts)) else {
                continue;
            };
            if !rule.owners.is_empty() && !section.optional {
                required = true;
            }
            for owner in &rule.owners {
                if !owners.contains(owner) {
                    owners.push(owner.clone());
                }
            }
        }
        Ownership {
            path: path.to_string(),
            optional: !owners.is_empty() && !required,
            owners,
        }
    }

    /// The owners of each path, in the order given.
    pub fn review<'a>(&self, paths: impl IntoIterator<Item = &'a str>) -> Vec<Ownership> {
        paths.into_iter().map(|path| self.owners_of(path)).collect()
    }

    /// The names of the GitLab sections, if any.
    pub fn section_names(&self) -> Vec<&str> {
        self.sections.iter().filter_map(|s| s.name.as_deref()).collect()
    }
}

impl Rule {
    fn matches(&self, path: &[&str]) -> bool {
        if !self.directory_only && match_segments(&self.pattern, path) {
            return true;
        }
        let spans_descendants = self.directory_only
            || self
                .pattern
                .last()
                .is_some_and(|last| last == "**" || !last.contains(['*', '?']));
        spans_descendants && (1..path.len()).any(|len| match_segments(&self.pattern, &path[..len]))
    }
}

fn section_header(line: &str) -> Option<(String, bool, Vec<String>)> {
    let (optional, rest) = match line.strip_prefix('^') {
        Some(rest) => (true, rest),
        None => (false, line),
    };
    let rest = rest.strip_prefix('[')?;
    let (name, mut rest) = rest.split_once(']')?;
    if name.trim().is_empty() {
        return None;
    }
    if let Some(after) = rest.strip_prefix('[') {
        let (count, after) = after.split_once(']')?;
        if !count.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        rest = after;
    }
    let defaults = split_tokens(&strip_comment(rest))
        .into_iter()
        .filter(|t| is_owner(t))
        .collect();
    Some((name.trim().to_string(), optional, defaults))
}

fn strip_comment(line: &str) -> String {
    let mut out = String::new();
    let mut escaped = false;
    for c in line.chars() {
        if c == '#' && !escaped {
            break;
        }
        escaped = c == '\\' && !escaped;
        out.push(c);
    }
    out
}

fn split_tokens(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if matches!(chars.peek(), Some(' ') | Some('#')) => current.push(chars.next().expect("peeked")),
            c if c.is_whitespace() => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn is_owner(token: &str) -> bool {
    match token.strip_prefix('@') {
        Some(name) => !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || "-_./".contains(c)),
        None => token
            .split_once('@')
            .is_some_and(|(user, host)| !user.is_empty() && host.contains('.')),
    }
}

fn compile(pattern: &str) -> Option<(Vec<String>, bool)> {
    let directory_only = pattern.ends_with('/');
    let trimmed = pattern.trim_end_matches('/');
    let anchored = trimmed.starts_with('/') || trimmed.trim_start_matches('/').contains('/');
    let body = trimmed.trim_start_matches('/');
    if body.is_empty() {
        return None;
    }
    let mut segments: Vec<String> = Vec::new();
    if !anchored {
        segments.push("**".into());
    }
    for segment in body.split('/') {
        match segment {
            "" | "." | ".." => return None,
            "**" if segments.last().is_some_and(|last| last == "**") => {}
            s => segments.push(s.to_string()),
        }
    }
    Some((segments, directory_only))
}

fn match_segments(pattern: &[String], path: &[&str]) -> bool {
    match pattern.split_first() {
        None => path.is_empty(),
        Some((first, rest)) if first == "**" => (0..=path.len()).any(|skip| match_segments(rest, &path[skip..])),
        Some((first, rest)) => match path.split_first() {
            Some((segment, path_rest)) => {
                match_segment(first.as_bytes(), segment.as_bytes()) && match_segments(rest, path_rest)
            }
            None => false,
        },
    }
}

fn match_segment(pattern: &[u8], text: &[u8]) -> bool {
    match pattern.split_first() {
        None => text.is_empty(),
        Some((b'*', rest)) => (0..=text.len()).any(|skip| match_segment(rest, &text[skip..])),
        Some((b'?', rest)) => !text.is_empty() && match_segment(rest, &text[1..]),
        Some((c, rest)) => text.first() == Some(c) && match_segment(rest, &text[1..]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owners(file: &CodeOwners, path: &str) -> Vec<String> {
        file.owners_of(path).owners
    }

    #[test]
    fn follows_githubs_documented_examples() {
        let file = CodeOwners::parse(
            "# Example from GitHub's documentation\n\
             *       @global-owner1 @global-owner2\n\
             *.js    @js-owner #This is an inline comment.\n\
             *.go docs@example.com\n\
             *.txt @octo-org/octocats\n\
             /build/logs/ @doctocat\n\
             docs/*  docs@example.com\n\
             apps/ @octocat\n\
             /docs/ @doctocat\n\
             /scripts/ @doctocat @octocat\n\
             **/logs @octocat\n\
             /apps/ @octocat\n\
             /apps/github\n",
        );
        assert!(file.problems.is_empty(), "{:?}", file.problems);
        assert_eq!(owners(&file, "README.md"), ["@global-owner1", "@global-owner2"]);
        assert_eq!(owners(&file, "src/app.js"), ["@js-owner"]);
        assert_eq!(owners(&file, "cmd/main.go"), ["docs@example.com"]);
        assert_eq!(owners(&file, "notes/a.txt"), ["@octo-org/octocats"]);
        assert_eq!(
            owners(&file, "build/logs/today.log"),
            ["@octocat"],
            "**/logs comes later and wins"
        );
        assert_eq!(owners(&file, "docs/getting-started.md"), ["@doctocat"]);
        assert_eq!(owners(&file, "docs/build-app/troubleshooting.md"), ["@doctocat"]);
        assert_eq!(owners(&file, "scripts/deploy.sh"), ["@doctocat", "@octocat"]);
        assert_eq!(owners(&file, "deeply/nested/logs/x"), ["@octocat"]);
        assert_eq!(owners(&file, "apps/web/index.html"), ["@octocat"]);
        assert!(
            owners(&file, "apps/github/index.html").is_empty(),
            "a line without owners clears them"
        );
    }

    #[test]
    fn a_star_after_a_directory_matches_only_its_direct_files() {
        let file = CodeOwners::parse("docs/* @docs\n");
        assert_eq!(owners(&file, "docs/a.md"), ["@docs"]);
        assert!(owners(&file, "docs/deep/a.md").is_empty());
        assert!(
            owners(&file, "other/docs/a.md").is_empty(),
            "an inner slash anchors the pattern"
        );
    }

    #[test]
    fn a_bare_name_matches_at_any_depth_and_below() {
        let file = CodeOwners::parse("migrations @dba\n");
        assert_eq!(owners(&file, "migrations/001.sql"), ["@dba"]);
        assert_eq!(owners(&file, "services/api/migrations/002.sql"), ["@dba"]);
        assert!(owners(&file, "src/migrations.rs").is_empty());
    }

    #[test]
    fn directory_patterns_never_match_a_file_of_the_same_name() {
        let file = CodeOwners::parse("apps/ @apps\n");
        assert!(owners(&file, "apps").is_empty());
        assert_eq!(owners(&file, "apps/x"), ["@apps"]);
    }

    #[test]
    fn bad_lines_are_reported_not_used() {
        let file = CodeOwners::parse("*.rs @rust\n!*.md @docs\nsrc/ not-an-owner\nsrc/[ab].rs @x\n");
        assert_eq!(file.problems.len(), 3);
        assert_eq!(file.problems[0].0, 2);
        assert_eq!(owners(&file, "src/main.rs"), ["@rust"]);
    }

    #[test]
    fn gitlab_sections_each_add_their_last_match() {
        let file = CodeOwners::parse(
            "* @everyone\n\
             [Backend] @backend-team\n\
             src/\n\
             src/payments/ @payments\n\
             ^[Docs][2] @docs-team\n\
             *.md\n",
        );
        assert_eq!(file.section_names(), ["Backend", "Docs"]);
        let payments = file.owners_of("src/payments/refund.rs");
        assert_eq!(payments.owners, ["@everyone", "@payments"]);
        assert!(!payments.optional);
        assert_eq!(owners(&file, "src/lib.rs"), ["@everyone", "@backend-team"]);
        assert_eq!(
            owners(&file, "src/README.md"),
            ["@everyone", "@backend-team", "@docs-team"]
        );

        let only_docs = CodeOwners::parse("^[Docs] @docs-team\n*.md\n").owners_of("guide.md");
        assert!(only_docs.optional);
    }

    #[test]
    fn escapes_and_comments() {
        let file = CodeOwners::parse("my\\ file.txt @spaces # trailing comment\n\\#notes @hash\n");
        assert_eq!(owners(&file, "my file.txt"), ["@spaces"]);
        assert_eq!(owners(&file, "#notes"), ["@hash"]);
    }

    #[test]
    fn find_reads_the_first_location_that_exists() {
        let root = std::env::temp_dir().join(format!("tollgate-codeowners-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join(".github")).unwrap();
        fs::write(root.join("CODEOWNERS"), "* @root\n").unwrap();
        fs::write(root.join(".github/CODEOWNERS"), "* @github\n").unwrap();
        let (location, file) = CodeOwners::find(&root, &GITHUB_LOCATIONS).unwrap();
        assert_eq!(location, ".github/CODEOWNERS");
        assert_eq!(owners(&file, "x"), ["@github"]);
        let (location, _) = CodeOwners::find(&root, &GITLAB_LOCATIONS).unwrap();
        assert_eq!(location, "CODEOWNERS");
        assert!(CodeOwners::find(&root, &BITBUCKET_LOCATIONS).is_none());
        fs::create_dir_all(root.join(".bitbucket")).unwrap();
        fs::write(root.join(".bitbucket/CODEOWNERS"), "* @bitbucket\n").unwrap();
        let (location, file) = CodeOwners::find(&root, &BITBUCKET_LOCATIONS).unwrap();
        assert_eq!(location, ".bitbucket/CODEOWNERS");
        assert_eq!(owners(&file, "x"), ["@bitbucket"]);
        crate::tree::remove_tree(&root).unwrap();
        assert!(CodeOwners::find(&root, &GITHUB_LOCATIONS).is_none());
    }
}
