//! The review gate: how many people must approve a change and who, and the risk score
//! behind it, decided from the verified change and the rules alone.

use tollgate_core::Error;
use tollgate_core::hash::sha256;
use tollgate_core::patch::Patch;
use tollgate_core::review::{Approver, HighRisk, PathRule, RISK_MODEL, Review, ReviewRules, Tier};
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
    let assessment = review.assess(seal, changes, patch, checks).unwrap();
    assessment.factors.iter().map(|f| (f.name, f.points)).collect()
}

// Each point of the score comes from one factor, with a reason a person can read and
// the paths that earned it, and the same change always gets the same score.
#[test]
fn every_point_has_a_reason_and_the_same_change_always_scores_the_same() {
    let review = Review::resolve(vec![org()]);
    let (seal, changes, patch) = a_wide_change();
    let assessment = review.assess(&seal, &changes, &patch, 1).unwrap();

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
    assert_eq!(review.assess(&seal, &changes, &patch, 1).unwrap(), assessment);

    // Without required checks only people check the change, and a large patch is
    // harder to read.
    let (seal, changes, patch) = changed(&[("src/lib.rs", Some(file("fixed")))], 300 * 1024);
    assert_eq!(
        points(&review, &seal, &changes, &patch, 0),
        [("files", 2), ("size", 10), ("unchecked", 15)]
    );

    // A one-line fix with its checks is low risk, and tests changed count too.
    let (seal, changes, patch) = changed(&[("src/lib.rs", Some(file("fixed")))], 80);
    let small = review.assess(&seal, &changes, &patch, 1).unwrap();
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
    let review = Review::resolve(vec![org, repo]);

    let (seal, changes, patch) = changed(&[("src/lib.rs", Some(file("fixed")))], 80);
    let small = review.assess(&seal, &changes, &patch, 1).unwrap();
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
    let migration = review.assess(&seal, &changes, &patch, 1).unwrap();
    let needed: Vec<(&str, u32, Option<&str>)> = migration
        .requirements
        .iter()
        .map(|r| (r.level.as_str(), r.approvals, r.role.as_deref()))
        .collect();
    assert_eq!(needed, [("org", 2, None), ("repo:api", 1, Some("chief_engineer"))]);
    assert_eq!(migration.requirements[1].paths, ["migrations/002_orders.sql"]);

    let (seal, changes, patch) = a_wide_change();
    let wide = review.assess(&seal, &changes, &patch, 1).unwrap();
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
    ]);
    assert!(
        at.assess(&seal, &changes, &patch, 1)
            .unwrap()
            .requirements
            .iter()
            .any(|r| r.approvals == 2)
    );

    // With no review rules at all, every change needs one approval.
    let none = Review::default().assess(&seal, &changes, &patch, 1).unwrap();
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
    ]);
    let (seal, changes, patch) = changed(&[("migrations/002_orders.sql", Some(file("create table")))], 80);
    let assessment = review.assess(&seal, &changes, &patch, 1).unwrap();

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
    let review = Review::resolve(vec![org()]);
    let (seal, changes, patch) = a_wide_change();
    assert!(review.assess(&seal, &changes, &patch, 1).is_ok());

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
        let error = review.assess(&seal, &list, &patch, 1).expect_err(case);
        assert!(matches!(error, Error::TreeMismatch { .. }), "{case}: {error}");
    }
    let other = Patch::new(patch.bytes().to_vec(), sha256(b"another tree"));
    assert!(matches!(
        review.assess(&seal, &changes, &other, 1),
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
