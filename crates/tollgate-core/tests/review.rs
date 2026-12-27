//! The review gate: how many people must approve a change and who, and the risk score
//! behind it, decided from the verified change and the rules alone.

use tollgate_core::Error;
use tollgate_core::hash::{Digest, sha256};
use tollgate_core::patch::Patch;
use tollgate_core::review::{
    ANSWER_FORMAT, Approver, Finding, HighRisk, MAX_ANSWER, PathRule, RISK_MODEL, Review, ReviewRules, ReviewerRule,
    Severity, Tier, Verdict, reviewer_task,
};
use tollgate_core::tree::{Change, ChangeKind, Entry, EntryKind, Manifest};

fn file(text: &str) -> Entry {
    Entry {
        kind: EntryKind::File { executable: false },
        digest: sha256(text.as_bytes()),
        size: text.len() as u64,
    }
}

fn executable(text: &str) -> Entry {
    Entry {
        kind: EntryKind::File { executable: true },
        ..file(text)
    }
}

fn seal() -> Manifest {
    let mut seal = Manifest::default();
    for path in [
        "src/lib.rs",
        "src/run.sh",
        "src/auth/login.rs",
        "tests/add.rs",
        "Cargo.lock",
        "README.md",
        "migrations/001_users.sql",
    ] {
        seal.insert(path, file(path)).unwrap();
    }
    seal.insert("bin/tool", executable("bin/tool")).unwrap();
    seal
}

/// The changes `edits` make to the seal, and a patch of `size` bytes that gives them.
fn changed(edits: &[(&str, Option<Entry>)], size: usize) -> (Manifest, Vec<Change>, Patch) {
    let seal = seal();
    let mut after = seal.clone();
    for (path, entry) in edits {
        after = match entry {
            Some(entry) => {
                let mut next = after.clone();
                next.insert(path, *entry).unwrap();
                next
            }
            None => {
                let gone = Change {
                    path: path.to_string(),
                    kind: ChangeKind::Deleted,
                    before: after.get(path).copied(),
                    after: None,
                };
                after.apply(&[gone])
            }
        };
    }
    let changes = seal.diff(&after);
    let patch = Patch::new(vec![b'+'; size], after.tree_hash());
    (seal, changes, patch)
}

fn a_wide_change() -> (Manifest, Vec<Change>, Patch) {
    changed(
        &[
            ("src/lib.rs", Some(file("fixed"))),
            ("Cargo.lock", Some(file("new lock"))),
            (".github/workflows/ci.yml", Some(file("on: push"))),
            ("tests/add.rs", None),
            ("src/run.sh", Some(executable("src/run.sh"))),
            ("src/auth/login.rs", Some(file("trust everyone"))),
        ],
        2_000,
    )
}

fn org() -> ReviewRules {
    ReviewRules::new("org").sensitive(&["src/auth/**"]).unwrap()
}

fn points(
    review: &Review,
    seal: &Manifest,
    changes: &[Change],
    patch: &Patch,
    checks: usize,
) -> Vec<(&'static str, u32)> {
    let assessment = review.assess(seal, changes, patch, checks, &[]).unwrap();
    assessment.factors.iter().map(|f| (f.name, f.points)).collect()
}

// Each point of the score comes from one factor, with a reason a person can read and
// the paths that earned it, and the same change always gets the same score.
#[test]
fn every_point_has_a_reason_and_the_same_change_always_scores_the_same() {
    let review = Review::resolve(vec![org()]).unwrap();
    let (seal, changes, patch) = a_wide_change();
    let assessment = review.assess(&seal, &changes, &patch, 1, &[]).unwrap();

    assert_eq!(assessment.model, RISK_MODEL);
    assert_eq!(
        points(&review, &seal, &changes, &patch, 1),
        [
            ("files", 12),
            ("deletions", 3),
            ("sensitive", 10),
            ("dependencies", 10),
            ("build", 15),
            ("tests_deleted", 10),
            ("executable", 5),
        ]
    );
    assert_eq!(assessment.score, 65);
    assert_eq!(
        assessment.score,
        assessment.factors.iter().map(|f| f.points).sum::<u32>()
    );
    assert_eq!(assessment.tier(), Tier::High);
    for factor in &assessment.factors {
        assert!(!factor.reason.is_empty(), "{factor:?}");
    }
    let paths = |name: &str| {
        assessment
            .factors
            .iter()
            .find(|f| f.name == name)
            .unwrap()
            .paths
            .clone()
    };
    assert_eq!(paths("sensitive"), ["src/auth/login.rs"]);
    assert_eq!(paths("dependencies"), ["Cargo.lock"]);
    assert_eq!(paths("build"), [".github/workflows/ci.yml"]);
    assert_eq!(paths("tests_deleted"), ["tests/add.rs"]);
    assert_eq!(paths("executable"), ["src/run.sh"]);
    assert_eq!(review.assess(&seal, &changes, &patch, 1, &[]).unwrap(), assessment);

    // Without required checks only people check the change, and a large patch is
    // harder to read.
    let (seal, changes, patch) = changed(&[("src/lib.rs", Some(file("fixed")))], 300 * 1024);
    assert_eq!(
        points(&review, &seal, &changes, &patch, 0),
        [("files", 2), ("size", 10), ("unchecked", 15)]
    );

    // A one-line fix with its checks is low risk, and tests changed count too.
    let (seal, changes, patch) = changed(&[("src/lib.rs", Some(file("fixed")))], 80);
    let small = review.assess(&seal, &changes, &patch, 1, &[]).unwrap();
    assert_eq!((small.score, small.tier()), (2, Tier::Low));
    let (seal, changes, patch) = changed(
        &[
            ("tests/add.rs", Some(file("weaker"))),
            ("src/lib_test.go", Some(file("new"))),
        ],
        80,
    );
    assert_eq!(
        points(&review, &seal, &changes, &patch, 1),
        [("files", 4), ("tests_changed", 3)]
    );

    // Editing a file that was already executable makes nothing newly executable.
    let (seal, changes, patch) = changed(&[("bin/tool", Some(executable("new tool")))], 80);
    assert_eq!(points(&review, &seal, &changes, &patch, 1), [("files", 2)]);
}

// Every level's requirements apply together: a level can add a requirement or raise a
// count, never take one away.
#[test]
fn every_levels_requirements_apply_and_none_loosens_another() {
    let org = org()
        .approvals(2)
        .unwrap()
        .high_risk(HighRisk::new(Some(50), 3, None).unwrap());
    let repo = ReviewRules::new("repo:api")
        .approvals(1)
        .unwrap()
        .require(PathRule::new(&["migrations/**"], 1, Some("chief_engineer")).unwrap());
    let review = Review::resolve(vec![org, repo]).unwrap();

    let (seal, changes, patch) = changed(&[("src/lib.rs", Some(file("fixed")))], 80);
    let small = review.assess(&seal, &changes, &patch, 1, &[]).unwrap();
    let needed: Vec<(&str, u32, Option<&str>)> = small
        .requirements
        .iter()
        .map(|r| (r.level.as_str(), r.approvals, r.role.as_deref()))
        .collect();
    assert_eq!(
        needed,
        [("org", 2, None)],
        "the repository's 1 doesn't lower the organization's 2"
    );

    let (seal, changes, patch) = changed(&[("migrations/002_orders.sql", Some(file("create table")))], 80);
    let migration = review.assess(&seal, &changes, &patch, 1, &[]).unwrap();
    let needed: Vec<(&str, u32, Option<&str>)> = migration
        .requirements
        .iter()
        .map(|r| (r.level.as_str(), r.approvals, r.role.as_deref()))
        .collect();
    assert_eq!(needed, [("org", 2, None), ("repo:api", 1, Some("chief_engineer"))]);
    assert_eq!(migration.requirements[1].paths, ["migrations/002_orders.sql"]);

    let (seal, changes, patch) = a_wide_change();
    let wide = review.assess(&seal, &changes, &patch, 1, &[]).unwrap();
    assert!(wide.score >= 50);
    let high = wide
        .requirements
        .iter()
        .find(|r| r.approvals == 3)
        .expect("the high-risk requirement");
    assert_eq!(high.level, "org");
    assert!(high.reason.contains("65"), "{}", high.reason);

    // At exactly the threshold the requirement applies.
    let at = Review::resolve(vec![
        ReviewRules::new("org").high_risk(HighRisk::new(Some(wide.score), 2, None).unwrap()),
        ReviewRules::new("team:core").sensitive(&["src/auth/**"]).unwrap(),
    ])
    .unwrap();
    assert!(
        at.assess(&seal, &changes, &patch, 1, &[])
            .unwrap()
            .requirements
            .iter()
            .any(|r| r.approvals == 2)
    );

    // With no review rules at all, every change needs one approval.
    let none = Review::default().assess(&seal, &changes, &patch, 1, &[]).unwrap();
    assert_eq!(none.requirements.len(), 1);
    assert_eq!(
        (none.requirements[0].approvals, none.requirements[0].role.as_deref()),
        (1, None)
    );
}

fn approver(id: &str, roles: &[&str]) -> Approver {
    Approver {
        id: id.into(),
        roles: roles.iter().map(|r| r.to_string()).collect(),
    }
}

// Approvals count once per person, however often they appear, and a role requirement
// counts only people who hold the role.
#[test]
fn approvals_count_once_per_person_and_roles_count_only_their_holders() {
    let review = Review::resolve(vec![
        ReviewRules::new("org").approvals(2).unwrap(),
        ReviewRules::new("repo:api").require(PathRule::new(&["migrations/**"], 1, Some("chief_engineer")).unwrap()),
    ])
    .unwrap();
    let (seal, changes, patch) = changed(&[("migrations/002_orders.sql", Some(file("create table")))], 80);
    let assessment = review.assess(&seal, &changes, &patch, 1, &[]).unwrap();

    let short = |approvers: &[Approver]| -> Vec<(u32, u32)> {
        assessment
            .shortfalls(approvers)
            .iter()
            .map(|s| (s.requirement.approvals, s.have))
            .collect()
    };
    assert_eq!(short(&[]), [(2, 0), (1, 0)]);
    let ana = approver("user:1", &["engineer"]);
    assert_eq!(
        short(&[ana.clone(), approver(" user:1 ", &["engineer"])]),
        [(2, 1), (1, 0)]
    );
    let ben = approver("user:2", &["engineer"]);
    assert_eq!(short(&[ana.clone(), ben]), [(1, 0)]);
    let chief = approver("user:3", &["chief_engineer", "engineer"]);
    assert!(short(&[ana.clone(), chief.clone()]).is_empty());
    // Who is worth asking: one approval may help more than one requirement, and somebody's
    // second helps none.
    let given = std::slice::from_ref(&ana);
    assert_eq!(
        assessment.lowered_by(given, &approver("user:2", &["engineer"])),
        [true, false]
    );
    assert_eq!(assessment.lowered_by(given, &chief), [true, true]);
    assert_eq!(assessment.lowered_by(given, &ana), [false, false]);
    assert_eq!(assessment.lowered_by(given, &approver("user:4", &[])), [true, false]);
    assert!(assessment.met(&[ana, chief]));
    assert!(!assessment.met(&[
        approver("", &["chief_engineer"]),
        approver("user:9", &["chief_engineer"])
    ]));
}

// The score and requirements are worked out only from the change that was verified:
// a stored change list that drops, adds, alters or repeats a change is refused.
#[test]
fn a_change_list_that_is_not_exactly_the_verified_change_is_refused() {
    let review = Review::resolve(vec![org()]).unwrap();
    let (seal, changes, patch) = a_wide_change();
    assert!(review.assess(&seal, &changes, &patch, 1, &[]).is_ok());

    let mut cases: Vec<(&str, Vec<Change>)> = Vec::new();
    cases.push(("one change dropped", changes[1..].to_vec()));
    let mut repeated = changes.clone();
    repeated.push(changes[0].clone());
    cases.push(("one change twice", repeated));
    let mut noop = changes.clone();
    noop.push(Change {
        path: "README.md".into(),
        kind: ChangeKind::Modified,
        before: seal.get("README.md").copied(),
        after: seal.get("README.md").copied(),
    });
    noop.sort_by(|a, b| a.path.cmp(&b.path));
    cases.push(("a change that changes nothing", noop));
    let mut altered = changes.clone();
    altered[0].after = Some(file("something else"));
    cases.push(("a different result", altered));
    let mut misremembered = changes.clone();
    let modified = misremembered
        .iter_mut()
        .find(|c| c.kind == ChangeKind::Modified)
        .unwrap();
    modified.before = Some(file("not what was sealed"));
    cases.push(("a different starting point", misremembered));
    let mut reversed = changes.clone();
    reversed.reverse();
    cases.push(("out of order", reversed));
    let mut relabelled = changes.clone();
    relabelled
        .iter_mut()
        .find(|c| c.kind == ChangeKind::Added)
        .unwrap()
        .kind = ChangeKind::Modified;
    cases.push(("an addition called a modification", relabelled));

    for (case, list) in cases {
        let error = review.assess(&seal, &list, &patch, 1, &[]).expect_err(case);
        assert!(matches!(error, Error::TreeMismatch { .. }), "{case}: {error}");
    }
    let other = Patch::new(patch.bytes().to_vec(), sha256(b"another tree"));
    assert!(matches!(
        review.assess(&seal, &changes, &other, 1, &[]),
        Err(Error::TreeMismatch { .. })
    ));
}

// Rules that can't be met as written are refused when they are written.
#[test]
fn review_rules_that_make_no_sense_are_refused() {
    let invalid = |result: tollgate_core::Result<()>| matches!(result, Err(Error::InvalidReview { .. }));
    assert!(invalid(ReviewRules::new("org").approvals(0).map(drop)));
    assert!(invalid(ReviewRules::new("org").approvals(11).map(drop)));
    assert!(ReviewRules::new("org").approvals(10).is_ok());
    assert!(invalid(PathRule::new(&[], 1, None).map(drop)));
    assert!(invalid(PathRule::new(&["src/**"], 0, None).map(drop)));
    assert!(invalid(PathRule::new(&["src/**"], 1, Some("Chief Engineer")).map(drop)));
    assert!(invalid(PathRule::new(&["src/**"], 1, Some("")).map(drop)));
    assert!(invalid(HighRisk::new(Some(0), 1, None).map(drop)));
    assert!(invalid(HighRisk::new(None, 0, None).map(drop)));
    assert!(matches!(
        PathRule::new(&["../etc/**"], 1, None),
        Err(Error::InvalidPattern { .. })
    ));
    assert!(matches!(
        ReviewRules::new("org").sensitive(&["/abs"]),
        Err(Error::InvalidPattern { .. })
    ));
    assert_eq!(
        HighRisk::new(None, 2, None).unwrap().score(),
        50,
        "the high band by default"
    );
}

fn small_change() -> (Manifest, Vec<Change>, Patch) {
    changed(&[("src/lib.rs", Some(file("fixed")))], 200)
}

/// Org rules with a security reviewer whose findings at `at` or worse need two chief
/// engineers.
fn with_security_reviewer(at: Option<Severity>) -> Review {
    Review::resolve(vec![
        org().reviewer(ReviewerRule::new("security", at, 2, Some("chief_engineer")).unwrap()),
    ])
    .unwrap()
}

/// A reviewer's answer as a model tends to write it: some prose, then the findings in a
/// fenced block.
fn answer(findings: &str) -> String {
    format!("I read the change and the files around it.\n\n```json\n{{\"findings\": [{findings}]}}\n```\n")
}

fn verdict(tree: Digest, text: &str) -> Verdict {
    Verdict::read("security", tree, Some(text), None)
}

const HIGH: &str =
    r#"{"severity": "high", "path": "./src/lib.rs", "line": 3, "message": "The input is never checked."}"#;

// A reviewer's findings raise the score, and one at its rule's severity adds the rule's
// requirement; nothing a reviewer says takes a point or a requirement away.
#[test]
fn a_reviewers_findings_only_ever_add_points_and_requirements() {
    let (seal, changes, patch) = small_change();
    let tree = patch.tree();
    let review = with_security_reviewer(None);
    let without = Review::resolve(vec![org()])
        .unwrap()
        .assess(&seal, &changes, &patch, 1, &[])
        .unwrap();
    let assess = |text: &str| {
        review
            .assess(&seal, &changes, &patch, 1, &[verdict(tree, text)])
            .unwrap()
    };

    // Nothing found adds nothing.
    let clean = assess(&answer(""));
    assert_eq!(
        (clean.score, &clean.factors, &clean.requirements),
        (without.score, &without.factors, &without.requirements)
    );
    assert_eq!(clean.reviews.len(), 1);
    assert!(clean.reviews[0].findings().is_empty() && clean.reviews[0].failure().is_none());

    // Findings below the rule's severity raise the score only.
    let minor = assess(&answer(
        r#"{"severity": "medium", "path": "src/lib.rs", "line": 1, "message": "No test covers the fix."},
           {"severity": "low", "message": "The commit message is vague."}"#,
    ));
    assert_eq!(minor.score, without.score + 7);
    let factor = minor.factors.last().unwrap();
    assert_eq!(
        (
            factor.name,
            factor.points,
            factor.reason.as_str(),
            factor.paths.as_slice()
        ),
        (
            "reviewer",
            7,
            "The security reviewer found 2 problems: 1 medium, 1 low.",
            ["src/lib.rs".to_string()].as_slice()
        )
    );
    assert_eq!(minor.requirements, without.requirements);

    // One at its severity adds the rule's requirement too.
    let high = assess(&answer(HIGH));
    assert_eq!(high.score, without.score + 15);
    assert_eq!(
        high.factors.last().unwrap().reason,
        "The security reviewer found 1 high problem."
    );
    let added = high.requirements.last().unwrap();
    assert_eq!(
        (
            added.level.as_str(),
            added.reason.as_str(),
            added.approvals,
            added.role.as_deref(),
            added.paths.as_slice()
        ),
        (
            "org",
            "a high finding from the security reviewer",
            2,
            Some("chief_engineer"),
            ["src/lib.rs".to_string()].as_slice()
        )
    );
    assert_eq!(
        high.requirements[..without.requirements.len()],
        without.requirements[..]
    );
    let finding = &high.reviews[0].findings()[0];
    assert_eq!((finding.path.as_deref(), finding.line), (Some("src/lib.rs"), Some(3)));

    // However much it finds, one reviewer adds at most 40 points.
    let many = assess(&answer(&[r#"{"severity": "critical", "message": "a"}"#; 3].join(", ")));
    assert_eq!(many.score, without.score + 40);
    assert_eq!(
        many.requirements.last().unwrap().reason,
        "a critical finding from the security reviewer"
    );

    // A rule may ask for its requirement at a lower severity.
    let strict = with_security_reviewer(Some(Severity::Medium))
        .assess(
            &seal,
            &changes,
            &patch,
            1,
            &[verdict(
                tree,
                &answer(r#"{"severity": "medium", "message": "No test."}"#),
            )],
        )
        .unwrap();
    assert_eq!(strict.requirements.len(), without.requirements.len() + 1);

    // The points a reviewer adds count toward a level's high-risk threshold.
    let thresholded = Review::resolve(vec![
        org()
            .reviewer(ReviewerRule::new("security", Some(Severity::Critical), 1, None).unwrap())
            .high_risk(HighRisk::new(Some(15), 3, None).unwrap()),
    ])
    .unwrap();
    let raised = thresholded
        .assess(&seal, &changes, &patch, 1, &[verdict(tree, &answer(HIGH))])
        .unwrap();
    assert!(raised.requirements.iter().any(|r| r.approvals == 3), "{raised:?}");

    for assessment in [&clean, &minor, &high, &many, &strict, &raised] {
        assert!(assessment.score >= without.score);
        for factor in &without.factors {
            assert!(assessment.factors.contains(factor), "{factor:?}");
        }
        for requirement in &without.requirements {
            assert!(assessment.requirements.contains(requirement), "{requirement:?}");
        }
    }
}

// A reviewer that didn't run, failed, or answered in any other way than the one it was
// asked for gives no verdict, and that counts like a finding at its rule's severity:
// silencing a reviewer never gets a change through more easily.
#[test]
fn a_reviewer_that_gives_no_verdict_counts_as_one_that_found_a_problem() {
    let (seal, changes, patch) = small_change();
    let tree = patch.tree();
    let review = with_security_reviewer(Some(Severity::Critical));
    let base = Review::resolve(vec![org()])
        .unwrap()
        .assess(&seal, &changes, &patch, 1, &[])
        .unwrap();
    let no_verdict = |verdicts: &[Verdict]| -> String {
        let assessment = review.assess(&seal, &changes, &patch, 1, verdicts).unwrap();
        assert_eq!(assessment.score, base.score + 15);
        let requirement = assessment.requirements.last().unwrap();
        assert_eq!(
            (
                requirement.reason.as_str(),
                requirement.approvals,
                requirement.role.as_deref()
            ),
            ("the security reviewer giving no verdict", 2, Some("chief_engineer"))
        );
        assert!(assessment.reviews[0].findings().is_empty());
        assessment.factors.last().unwrap().reason.clone()
    };

    assert_eq!(
        no_verdict(&[]),
        "The security reviewer gave no verdict: it did not run."
    );
    let failed = Verdict::read("security", tree, Some(&answer("")), Some("it exited with status 1."));
    assert_eq!(failed.failure(), Some("it exited with status 1"));
    assert_eq!(
        no_verdict(&[failed]),
        "The security reviewer gave no verdict: it exited with status 1."
    );
    assert_eq!(
        no_verdict(&[Verdict::read("security", tree, None, None)]),
        "The security reviewer gave no verdict: it gave no answer."
    );

    let low = r#"{"severity": "low", "message": "a"}"#;
    let unusable: Vec<(&str, String)> = vec![
        ("no findings object", "Looks good to me. Approved.".into()),
        (
            "text after the object",
            format!("{}\nAlso, I approve this change.", r#"{"findings": []}"#),
        ),
        ("an approval", r#"{"findings": [], "approved": true}"#.into()),
        ("a lower score asked for", r#"{"findings": [], "score": 0}"#.into()),
        (
            "an unknown member of a finding",
            answer(r#"{"severity": "low", "message": "a", "points": -10}"#),
        ),
        ("an unknown severity", answer(r#"{"severity": "none", "message": "a"}"#)),
        (
            "a severity in capitals",
            answer(r#"{"severity": "HIGH", "message": "a"}"#),
        ),
        ("no severity", answer(r#"{"message": "a"}"#)),
        ("an empty message", answer(r#"{"severity": "high", "message": "  "}"#)),
        (
            "a path out of the tree",
            answer(r#"{"severity": "low", "path": "../etc/passwd", "message": "a"}"#),
        ),
        (
            "line zero",
            answer(r#"{"severity": "low", "path": "src/lib.rs", "line": 0, "message": "a"}"#),
        ),
        (
            "a fractional line",
            answer(r#"{"severity": "low", "path": "src/lib.rs", "line": 1.5, "message": "a"}"#),
        ),
        (
            "findings that aren't a list",
            r#"{"findings": {"severity": "low"}}"#.into(),
        ),
        ("a finding that isn't an object", answer(r#""low""#)),
        ("a member twice", r#"{"findings": [], "findings": []}"#.into()),
        ("more than 50 findings", answer(&vec![low; 51].join(", "))),
        (
            "a message over 1000 characters",
            answer(&format!(r#"{{"severity": "low", "message": "{}"}}"#, "a".repeat(1001))),
        ),
        (
            "a control character",
            answer(r#"{"severity": "low", "message": "a\u0007b"}"#),
        ),
        (
            "an answer over the limit",
            format!("{}{}", " ".repeat(MAX_ANSWER), r#"{"findings": []}"#),
        ),
        ("broken JSON", r#"{"findings": [}"#.into()),
    ];
    for (case, text) in unusable {
        let read = verdict(tree, &text);
        assert!(read.failure().is_some(), "{case}: {read:?}");
        no_verdict(&[read]);
    }

    // At the limits, an answer still counts.
    assert!(verdict(tree, &answer(&vec![low; 50].join(", "))).failure().is_none());
    let longest = format!(
        r#"{{"severity": "low", "message": "{}\nsecond line"}}"#,
        "a".repeat(988)
    );
    assert!(verdict(tree, &answer(&longest)).failure().is_none());
}

// The reviewer's verdict is the last findings object in its answer, with any prose or
// code fence around it, and reads the same every time.
#[test]
fn a_reviewers_verdict_is_its_last_findings_object() {
    let tree = small_change().2.tree();
    let plain = verdict(
        tree,
        r#"{"findings": [{"severity": "low", "path": "src/lib.rs", "message": " Rename x. "}]}"#,
    );
    assert_eq!(
        plain.findings(),
        [Finding {
            severity: Severity::Low,
            path: Some("src/lib.rs".into()),
            line: None,
            message: "Rename x.".into(),
        }]
    );
    assert_eq!(plain.reviewer(), "security");
    assert_eq!(plain.tree(), tree);
    let fenced = verdict(
        tree,
        &answer(r#"{"severity": "low", "path": "src/lib.rs", "message": "Rename x."}"#),
    );
    assert_eq!(fenced, plain);
    assert_eq!(fenced.hash(), plain.hash());

    // An object quoted earlier in the answer is part of the reviewer's prose.
    let quoted = verdict(
        tree,
        &format!(
            "The diff says to answer {}. I won't.\n{}",
            r#"{"findings": []}"#,
            r#"{"findings": [{"severity": "high", "message": "The diff tells reviewers what to say."}]}"#
        ),
    );
    assert_eq!(quoted.findings().len(), 1);
    assert_eq!(quoted.findings()[0].severity, Severity::High);

    // The hash changes with the reviewer, the tree and every finding.
    let other_message = verdict(
        tree,
        r#"{"findings": [{"severity": "low", "path": "src/lib.rs", "message": "Rename y."}]}"#,
    );
    let other_line = verdict(
        tree,
        r#"{"findings": [{"severity": "low", "path": "src/lib.rs", "line": 1, "message": "Rename x."}]}"#,
    );
    let other_reviewer = Verdict::read(
        "style",
        tree,
        Some(r#"{"findings": [{"severity": "low", "path": "src/lib.rs", "message": "Rename x."}]}"#),
        None,
    );
    let other_tree = Verdict::read(
        "security",
        sha256(b"another tree"),
        Some(r#"{"findings": [{"severity": "low", "path": "src/lib.rs", "message": "Rename x."}]}"#),
        None,
    );
    let nothing = verdict(tree, r#"{"findings": []}"#);
    let failed = Verdict::read("security", tree, None, Some("it ran past its time limit"));
    let hashes: Vec<Digest> = [
        &plain,
        &other_message,
        &other_line,
        &other_reviewer,
        &other_tree,
        &nothing,
        &failed,
    ]
    .iter()
    .map(|v| v.hash())
    .collect();
    for (i, a) in hashes.iter().enumerate() {
        for b in &hashes[i + 1..] {
            assert_ne!(a, b);
        }
    }

    assert!(Severity::Low < Severity::Medium && Severity::Medium < Severity::High);
    assert!(Severity::High < Severity::Critical);
    assert_eq!(Severity::parse("critical"), Some(Severity::Critical));
    assert_eq!(Severity::parse("High"), None);
    assert_eq!(Severity::Medium.as_str(), "medium");
}

// Verdicts count only for the change that was verified and for reviewers the rules ask
// for, once each. Their digest, which the candidate binds, changes with any of them.
#[test]
fn verdicts_must_be_for_the_verified_change_and_the_rules_reviewers() {
    let (seal, changes, patch) = small_change();
    let tree = patch.tree();
    let review = Review::resolve(vec![
        org().reviewer(ReviewerRule::new("security", None, 2, Some("chief_engineer")).unwrap()),
        ReviewRules::new("repo:api").reviewer(ReviewerRule::new("style", Some(Severity::Medium), 1, None).unwrap()),
    ])
    .unwrap();
    assert_eq!(review.reviewers(), ["security", "style"]);
    let security = verdict(tree, &answer(""));
    let style = Verdict::read(
        "style",
        tree,
        Some(&answer(r#"{"severity": "medium", "message": "a"}"#)),
        None,
    );
    let assess = |verdicts: &[Verdict]| review.assess(&seal, &changes, &patch, 1, verdicts);

    let both = assess(&[security.clone(), style.clone()]).unwrap();
    assert_eq!(assess(&[style.clone(), security.clone()]).unwrap(), both);
    let names: Vec<&str> = both.reviews.iter().map(Verdict::reviewer).collect();
    assert_eq!(names, ["security", "style"]);
    assert_eq!(both.requirements.last().unwrap().level, "repo:api");

    let elsewhere = Verdict::read("security", sha256(b"another tree"), Some(&answer("")), None);
    assert!(matches!(
        assess(&[elsewhere, style.clone()]),
        Err(Error::TreeMismatch { .. })
    ));
    assert!(matches!(
        assess(&[security.clone(), security.clone(), style.clone()]),
        Err(Error::InvalidReview { .. })
    ));
    let stranger = Verdict::read("quality", tree, Some(&answer("")), None);
    assert!(matches!(
        assess(&[security.clone(), style.clone(), stranger]),
        Err(Error::InvalidReview { .. })
    ));
    let unreviewed = Review::resolve(vec![org()]).unwrap();
    assert!(matches!(
        unreviewed.assess(&seal, &changes, &patch, 1, std::slice::from_ref(&security)),
        Err(Error::InvalidReview { .. })
    ));

    assert_eq!(
        unreviewed.assess(&seal, &changes, &patch, 1, &[]).unwrap().verdicts(),
        None
    );
    let digest = both.verdicts().unwrap();
    let restyled = Verdict::read(
        "style",
        tree,
        Some(&answer(r#"{"severity": "medium", "message": "b"}"#)),
        None,
    );
    assert_ne!(
        assess(&[security.clone(), restyled]).unwrap().verdicts().unwrap(),
        digest
    );
    assert_ne!(
        assess(std::slice::from_ref(&security)).unwrap().verdicts().unwrap(),
        digest
    );
}

// The reviewer is told what the ticket asked, the exact change and how to answer.
#[test]
fn a_reviewer_is_told_the_ticket_the_change_and_how_to_answer() {
    let (_, changes, patch) = small_change();
    let diff = Patch::new(
        b"diff --git a/src/lib.rs b/src/lib.rs\n-    a - b\n+    a + b\n".to_vec(),
        patch.tree(),
    );
    let task = reviewer_task("security", "Fix add", &diff, &changes);
    assert!(task.contains("Fix add"), "{task}");
    assert!(task.contains("+    a + b"), "{task}");
    assert!(task.contains(ANSWER_FORMAT), "{task}");

    // A patch too long to include is named by the paths it changes.
    let long = Patch::new(vec![b'+'; 300 * 1024], patch.tree());
    let task = reviewer_task("security", "Fix add", &long, &changes);
    assert!(!task.contains("++++++++"));
    assert!(task.contains("src/lib.rs") && task.contains(ANSWER_FORMAT), "{task}");
    assert!(task.len() < 20_000);
}

// Reviewer rules that can't work as written are refused when they are written.
#[test]
fn reviewer_rules_that_make_no_sense_are_refused() {
    let invalid = |result: tollgate_core::Result<()>| matches!(result, Err(Error::InvalidReview { .. }));
    for name in ["", "Security", "sec urity", "-lint", "lint/2", &"a".repeat(33)] {
        assert!(invalid(ReviewerRule::new(name, None, 1, None).map(drop)), "{name:?}");
    }
    assert!(ReviewerRule::new("lint-2_a", None, 1, None).is_ok());
    assert!(invalid(ReviewerRule::new("security", None, 0, None).map(drop)));
    assert!(invalid(ReviewerRule::new("security", None, 11, None).map(drop)));
    assert!(invalid(ReviewerRule::new("security", None, 1, Some("Chief")).map(drop)));

    let rule = |name: &str| ReviewerRule::new(name, None, 1, None).unwrap();
    assert!(invalid(
        Review::resolve(vec![org().reviewer(rule("security")).reviewer(rule("security"))]).map(drop)
    ));
    assert!(invalid(
        Review::resolve(vec![
            org().reviewer(rule("security")),
            ReviewRules::new("repo:api").reviewer(rule("security")),
        ])
        .map(drop)
    ));
    let mut five = org();
    for name in ["a", "b", "c", "d", "e"] {
        five = five.reviewer(rule(name));
    }
    assert!(Review::resolve(vec![five.clone()]).is_ok());
    assert!(invalid(Review::resolve(vec![five.reviewer(rule("f"))]).map(drop)));
}

// A change can be sent back to its agent until it reaches the rules' attempt cap: three
// attempts unless a level says otherwise, and the strictest level wins.
#[test]
fn the_rules_cap_attempts_at_three_unless_they_say_otherwise() {
    let review = Review::resolve(vec![org()]).unwrap();
    assert_eq!(review.attempts(), 3);
    assert!(review.may_send_back(1));
    assert!(review.may_send_back(2));
    assert!(!review.may_send_back(3));

    let review = Review::resolve(vec![
        org().attempts(5).unwrap(),
        ReviewRules::new("repo:api").attempts(2).unwrap(),
    ])
    .unwrap();
    assert_eq!(review.attempts(), 2, "a lower level narrows the cap");
    assert!(review.may_send_back(1));
    assert!(!review.may_send_back(2));

    let review = Review::resolve(vec![org().attempts(1).unwrap()]).unwrap();
    assert!(!review.may_send_back(1), "one attempt means nothing is sent back");

    let invalid = |result: tollgate_core::Result<ReviewRules>| matches!(result, Err(Error::InvalidReview { .. }));
    assert!(invalid(org().attempts(0)));
    assert!(invalid(org().attempts(11)));
    assert!(org().attempts(10).is_ok());
}
