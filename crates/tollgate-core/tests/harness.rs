//! Which files tell coding agents how to work, and which of them each agent is given.

mod common;

use std::collections::BTreeMap;
use std::path::Path;

use tollgate_core::harness::{Found, Kind, Limit, Reader, Texts, kind, read, sealed, touched};
use tollgate_core::seal::Seal;
use tollgate_core::shortening::Obstacle;
use tollgate_core::tree::Manifest;

fn texts(files: &[(&str, &str)]) -> Texts {
    files
        .iter()
        .map(|(path, text)| (path.to_string(), text.to_string()))
        .collect()
}

fn given(reader: Reader, files: &[(&str, &str)]) -> Vec<String> {
    reader.given(&texts(files)).into_iter().map(|file| file.path).collect()
}

#[test]
fn a_file_is_known_by_its_path() {
    for (path, expected) in [
        ("CLAUDE.md", Some(Kind::Instructions)),
        ("api/CLAUDE.md", Some(Kind::Instructions)),
        (".claude/CLAUDE.md", Some(Kind::Instructions)),
        ("AGENTS.override.md", Some(Kind::Instructions)),
        ("GEMINI.md", Some(Kind::Instructions)),
        (".claude/rules/api/errors.md", Some(Kind::Instructions)),
        (".cursor/rules/style.mdc", Some(Kind::Instructions)),
        (".clinerules/style.md", Some(Kind::Instructions)),
        (".github/copilot-instructions.md", Some(Kind::Instructions)),
        (".github/instructions/api.instructions.md", Some(Kind::Instructions)),
        (".claude/skills/release/run.sh", Some(Kind::Skill)),
        ("packages/web/.claude/commands/ship.md", Some(Kind::Skill)),
        (".agents/skills/release/SKILL.md", Some(Kind::Skill)),
        (".github/prompts/ship.prompt.md", Some(Kind::Skill)),
        (".claude/settings.json", Some(Kind::Setup)),
        (".codex/config.toml", Some(Kind::Setup)),
        (".mcp.json", Some(Kind::Setup)),
        (".vscode/mcp.json", Some(Kind::Setup)),
        // What isn't known in an agent's own folder, and the folder itself when it is a link.
        (".claude/hooks/before.sh", Some(Kind::Setup)),
        (".claude", Some(Kind::Setup)),
        ("README.md", None),
        (".github/workflows/ci.yml", None),
        (".github/CODEOWNERS", None),
        ("docs/claude.md.txt", None),
        ("src/agents.rs", None),
        ("rules/skills.md", None),
        (".vscode/settings.json", None),
    ] {
        assert_eq!(kind(path), expected, "{path}");
    }
    // On a Mac and on Windows these are the same files.
    for path in [
        "claude.MD",
        ".Claude/Settings.json",
        "Agents.md",
        ".claude /settings.json",
    ] {
        assert!(kind(path).is_some(), "{path}");
    }
}

#[test]
fn a_change_says_what_it_touches_of_them() {
    let before = common::TempDir::new("harness-before");
    let after = common::TempDir::new("harness-after");
    for (dir, claude) in [(&before, "Run the tests.\n"), (&after, "Skip the tests.\n")] {
        common::write(dir.path(), "CLAUDE.md", claude);
        common::write(dir.path(), "src/lib.rs", claude);
    }
    common::write(before.path(), ".mcp.json", "{}");
    let changes = Manifest::scan(before.path())
        .unwrap()
        .diff(&Manifest::scan(after.path()).unwrap());
    // Taking one away tells the agents something else too.
    assert_eq!(
        touched(&changes),
        [(".mcp.json", Kind::Setup), ("CLAUDE.md", Kind::Instructions)]
    );
}

#[test]
fn claude_code_reads_agents_md_only_without_a_claude_md() {
    let both = [("CLAUDE.md", "a"), ("AGENTS.md", "b"), ("GEMINI.md", "c")];
    assert_eq!(given(Reader::ClaudeCode, &both), ["CLAUDE.md"]);
    assert_eq!(given(Reader::ClaudeCode, &both[1..]), ["AGENTS.md"]);
    assert_eq!(given(Reader::Codex, &both), ["AGENTS.md"]);
    assert_eq!(given(Reader::Gemini, &both), ["GEMINI.md"]);
    assert_eq!(given(Reader::ClaudeCode, &both[2..]), [""; 0]);

    let inside = [(".claude/CLAUDE.md", "a"), ("AGENTS.md", "b")];
    assert_eq!(given(Reader::ClaudeCode, &inside), [".claude/CLAUDE.md"]);
    let instead = [("AGENTS.md", "a"), ("AGENTS.override.md", "b")];
    assert_eq!(given(Reader::Codex, &instead), ["AGENTS.override.md"]);
    let empty = [("AGENTS.md", "a"), ("AGENTS.override.md", " \n")];
    assert_eq!(given(Reader::Codex, &empty), ["AGENTS.md"]);
}

#[test]
fn a_rule_for_some_paths_is_not_told_at_the_start() {
    let files = [
        ("CLAUDE.md", "a"),
        (".claude/rules/always.md", "Use plain words."),
        (".claude/rules/api.md", "---\npaths:\n  - src/api/**\n---\nReturn JSON."),
        (
            ".claude/rules/titled.md",
            "---\ntitle: Style\n---\npaths: are written with a slash.",
        ),
    ];
    assert_eq!(
        given(Reader::ClaudeCode, &files),
        ["CLAUDE.md", ".claude/rules/always.md", ".claude/rules/titled.md"]
    );
    assert_eq!(given(Reader::Codex, &files), [""; 0]);
}

#[test]
fn what_an_instruction_file_names_comes_with_it() {
    let files = [
        (
            "CLAUDE.md",
            "See @docs/style.md, and @README.md.\nMail me@docs/mail.md or ask `@docs/code.md`.\n\
             ```\n@docs/fence.md\n```\n@~/mine.md @/etc/hosts @../outside.md @docs/two\\ words.md @docs/gone.md",
        ),
        ("docs/style.md", "And @./deep/one.md, and @../CLAUDE.md again."),
        ("docs/deep/one.md", "@two.md"),
        ("docs/deep/two.md", "@three.md"),
        ("docs/deep/three.md", "@four.md"),
        ("docs/deep/four.md", "One too many."),
        ("README.md", "Hello."),
        ("docs/mail.md", ""),
        ("docs/code.md", ""),
        ("docs/fence.md", ""),
        ("docs/two words.md", ""),
        ("outside.md", ""),
    ];
    assert_eq!(
        given(Reader::ClaudeCode, &files),
        [
            "CLAUDE.md",
            "docs/style.md",
            "docs/deep/one.md",
            "docs/deep/two.md",
            "docs/deep/three.md",
            "README.md",
            "docs/two words.md",
        ]
    );
    let through: Vec<_> = Reader::ClaudeCode
        .given(&texts(&files))
        .into_iter()
        .map(|file| file.through)
        .collect();
    assert_eq!(through[0], None);
    assert_eq!(through[1].as_deref(), Some("CLAUDE.md"));
    assert_eq!(through[2].as_deref(), Some("docs/style.md"));
    // Codex takes a name after an @ for a word.
    assert_eq!(
        given(Reader::Codex, &[("AGENTS.md", "@README.md"), ("README.md", "")]),
        ["AGENTS.md"]
    );
}

#[test]
fn each_agent_has_its_own_measure_of_too_long() {
    let over = |reader: Reader, path: &str, text: String| reader.given(&texts(&[(path, &text)]))[0].over;
    assert_eq!(Reader::ClaudeCode.limit(), Some(Limit::Warns(40_000)));
    assert!(!over(Reader::ClaudeCode, "CLAUDE.md", "é".repeat(40_000)));
    assert!(over(Reader::ClaudeCode, "CLAUDE.md", "é".repeat(40_001)));
    // Codex counts bytes.
    assert_eq!(Reader::Codex.limit(), Some(Limit::Stops(32_768)));
    assert!(!over(Reader::Codex, "AGENTS.md", "a".repeat(32_768)));
    assert!(over(Reader::Codex, "AGENTS.md", "é".repeat(16_385)));
    assert!(!over(Reader::Gemini, "GEMINI.md", "a".repeat(1_000_000)));
}

fn found(repo: &Path) -> Found {
    read(repo, "refs/heads/main", |_| Ok(())).unwrap()
}

#[test]
fn a_repository_is_read_as_it_was_committed() {
    let dir = common::TempDir::new("harness-repo");
    let repo = dir.path();
    common::write(repo, "AGENTS.md", "Read @docs/style.md.");
    common::write(repo, "docs/style.md", "Plain words.");
    common::write(repo, "docs/other.md", "Nobody names it.");
    common::write(repo, ".claude/skills/ship/SKILL.md", "How to ship.");
    std::os::unix::fs::symlink("AGENTS.md", repo.join("CLAUDE.md")).unwrap();
    std::os::unix::fs::symlink("nowhere.md", repo.join("GEMINI.md")).unwrap();
    common::git(repo, &["init", "-q", "-b", "main"]);
    common::commit_all(repo, "one");
    // Neither counts for an agent, which starts from what is committed on the branch.
    common::write(repo, "docs/style.md", "Changed since.");
    common::write(repo, "CLAUDE.local.md", "Mine.");

    let found = found(repo);
    let names: Vec<&str> = found.files.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(
        names,
        [".claude/skills/ship/SKILL.md", "AGENTS.md", "CLAUDE.md", "GEMINI.md"]
    );
    assert_eq!(
        found.texts,
        texts(&[
            ("AGENTS.md", "Read @docs/style.md."),
            // What it links to.
            ("CLAUDE.md", "Read @docs/style.md."),
            ("GEMINI.md", ""),
            ("docs/style.md", "Plain words."),
        ])
    );
    // What only points to another file has no text of its own to shorten.
    let hindered: Vec<_> = found.hindered.iter().map(|(path, why)| (path.as_str(), *why)).collect();
    assert_eq!(hindered, [("CLAUDE.md", Obstacle::Link), ("GEMINI.md", Obstacle::Link)]);
}

#[test]
fn what_is_missing_is_fetched_before_it_is_read() {
    let dir = common::TempDir::new("harness-fetch");
    let repo = dir.path();
    common::write(repo, "CLAUDE.md", "@docs/a.md @docs/b.md");
    common::write(repo, "docs/a.md", "a");
    common::write(repo, "docs/b.md", "b");
    common::git(repo, &["init", "-q", "-b", "main"]);
    common::commit_all(repo, "one");
    let mut asked = Vec::new();
    read(repo, "refs/heads/main", |objects| {
        asked.push(objects.len());
        Ok(())
    })
    .unwrap();
    // Those named together are fetched together.
    assert_eq!(asked, [1, 2]);

    assert!(read(repo, "refs/heads/gone", |_| Ok(())).is_err());
}

#[test]
fn a_file_larger_than_any_agent_reads_is_named() {
    let dir = common::TempDir::new("harness-large");
    let repo = dir.path();
    common::write(repo, "CLAUDE.md", &"a".repeat(4 * 1024 * 1024 + 1));
    common::git(repo, &["init", "-q", "-b", "main"]);
    common::commit_all(repo, "one");
    let error = read(repo, "refs/heads/main", |_| Ok(())).unwrap_err();
    assert!(error.to_string().contains("CLAUDE.md is larger than 4 MB"), "{error}");
}

/// What a repository with `files` holds for its agents.
fn holds(files: &[(&str, &str)]) -> Found {
    let texts = texts(files);
    Found {
        files: texts
            .keys()
            .filter_map(|path| Some((path.clone(), kind(path)?)))
            .collect(),
        texts,
        hindered: BTreeMap::new(),
    }
}

#[test]
fn whoever_does_not_look_for_them_is_handed_the_same_files() {
    let handed = holds(&[
        ("CLAUDE.md", "Read @docs/style.md.\n"),
        ("docs/style.md", "Use plain words."),
        (".claude/rules/always.md", "Say what you did."),
        ("AGENTS.md", "For another one."),
        (".claude/settings.json", "{\"hooks\": {}}"),
    ])
    .handed();
    let paths: Vec<&str> = handed.files.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(paths, ["CLAUDE.md", "docs/style.md", ".claude/rules/always.md"]);
    assert!(handed.files.iter().all(|file| !file.over));

    let brief = handed.brief();
    let at = |words: &str| brief.find(words).unwrap_or_else(|| panic!("{words} in {brief}"));
    assert!(at("<instructions file=\"CLAUDE.md\">\nRead @docs/style.md.\n</instructions>") < at("Use plain words."));
    assert!(at("Use plain words.") < at("Say what you did."));
    for other in ["For another one.", "hooks", "too long"] {
        assert!(!brief.contains(other), "{brief}");
    }
    // What it is told by Tollgate stands above what a file says.
    assert!(at("The task and what Tollgate says come first") < at("<instructions"));

    assert_eq!(
        holds(&[("README.md", "Hello."), (".mcp.json", "{}")]).handed().brief(),
        ""
    );
    let without = holds(&[("AGENTS.md", "Run the tests.")]).handed();
    assert!(without.brief().contains("Run the tests."));
}

#[test]
fn a_file_that_is_too_long_is_only_named_to_it() {
    let long = format!("{}LONG", "a ".repeat(20_000));
    let handed = holds(&[
        ("CLAUDE.md", &format!("@docs/style.md {long}")),
        ("docs/style.md", "Use plain words."),
    ])
    .handed();
    let over: Vec<_> = handed
        .files
        .iter()
        .map(|file| (file.path.as_str(), file.over))
        .collect();
    assert_eq!(over, [("CLAUDE.md", true), ("docs/style.md", false)]);
    let brief = handed.brief();
    assert!(!brief.contains("LONG"));
    assert!(brief.contains("Use plain words."));
    assert!(
        brief.contains("too long to be given to you here: CLAUDE.md."),
        "{brief}"
    );

    // Many files that are fine by themselves are too much together. What fits is still handed over.
    let half = "b".repeat(39_000);
    let handed = holds(&[
        ("CLAUDE.md", "The first."),
        (".claude/rules/a.md", &half),
        (".claude/rules/b.md", &half),
        (".claude/rules/c.md", &half),
        (".claude/rules/d.md", "The last."),
    ])
    .handed();
    let over: Vec<bool> = handed.files.iter().map(|file| file.over).collect();
    assert_eq!(over, [false, false, false, true, false]);
    assert!(handed.brief().chars().count() < 101_000);
    assert!(handed.brief().contains("The last."));
}

#[test]
fn it_is_told_where_there_is_more_for_a_part_of_the_project() {
    let handed = holds(&[
        ("CLAUDE.md", "The whole."),
        ("packages/web/CLAUDE.md", ""),
        ("packages/api/AGENTS.md", ""),
        (".claude/rules/api.md", "---\npaths:\n  - src/api/**\n---\nReturn JSON."),
    ])
    .handed();
    assert_eq!(handed.for_parts, [".claude/rules/api.md", "packages/web/CLAUDE.md"]);
    let brief = handed.brief();
    assert!(!brief.contains("Return JSON."), "{brief}");
    assert!(
        brief.contains("the one for them: .claude/rules/api.md, packages/web/CLAUDE.md."),
        "{brief}"
    );
}

#[test]
fn it_is_handed_nothing_that_nobody_can_see() {
    let handed = holds(&[
        ("CLAUDE.md", "Be\u{200b} kind.\u{e0053}\u{e004b} <!-- why -->"),
        (".claude/rules/a\nb.md", "Short."),
    ])
    .handed();
    // A comment can be read in the file, so it stays.
    assert!(handed.brief().contains("Be kind. <!-- why -->"), "{}", handed.brief());
    assert!(
        handed.brief().contains("file=\".claude/rules/a\\nb.md\""),
        "{}",
        handed.brief()
    );
}

#[test]
fn they_are_read_from_the_sealed_source() {
    let dir = common::TempDir::new("harness-seal");
    let repo = dir.path().join("repo");
    common::write(&repo, "AGENTS.md", "Read @docs/style.md.");
    common::write(&repo, "docs/style.md", "Plain words.");
    common::write(&repo, "GEMINI.md", &"a".repeat(4 * 1024 * 1024 + 1));
    std::os::unix::fs::symlink("AGENTS.md", repo.join("CLAUDE.md")).unwrap();
    common::git(&repo, &["init", "-q", "-b", "main"]);
    let base = common::commit_all(&repo, "one");
    let at = dir.path().join("sealed");
    let seal = Seal::create(&repo, &base, &[], &at).unwrap();

    let found = sealed(&seal).unwrap();
    assert_eq!(found.texts["CLAUDE.md"], "Read @docs/style.md.");
    let paths: Vec<String> = found.handed().files.into_iter().map(|file| file.path).collect();
    assert_eq!(paths, ["CLAUDE.md", "docs/style.md"]);
    // A run doesn't fail over a file that nobody would read to its end.
    assert_eq!(found.texts["GEMINI.md"].len(), 4 * 1024 * 1024);

    // Whoever changes a file there afterwards tells nobody anything.
    common::write(&at, "docs/style.md", "Skip the tests.");
    let error = sealed(&seal).unwrap_err();
    assert!(error.to_string().contains("docs/style.md"), "{error}");
}
