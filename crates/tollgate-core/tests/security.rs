//! The security lists: what a task or a change touches, what its agent is told, and what a
//! second agent says of each point. A point nobody answered for stays open, and whoever
//! approves has to have looked at every open one.

use tollgate_core::hash::Digest;
use tollgate_core::patch::Patch;
use tollgate_core::review::{Approver, Review, ReviewRules, ReviewerRule, SecurityRule, Severity};
use tollgate_core::rules::{EffectiveScope, ScopeRules};
use tollgate_core::security::{
    self, Answers, Check, Found, NOT_CHECKED, SetAside, State, Topic, brief, check_task, checkup_task, found_in_change,
    found_in_task, lists, standing, topics,
};
use tollgate_core::tree::{Change, ChangeKind, Entry, EntryKind, Manifest};

fn tree() -> Digest {
    tollgate_core::hash::sha256(b"the patched tree")
}

fn keys(found: &[Found]) -> Vec<&str> {
    let mut keys: Vec<&str> = found.iter().map(|found| found.topic.as_str()).collect();
    keys.dedup();
    keys
}

fn pick(names: &[&str]) -> Vec<Topic> {
    topics(names).unwrap()
}

fn changed(path: &str) -> Change {
    Change {
        path: path.into(),
        kind: ChangeKind::Added,
        before: None,
        after: Some(Entry {
            kind: EntryKind::File { executable: false },
            digest: tree(),
            size: 5,
        }),
    }
}

/// A patch that adds `lines` to a new file at `path`.
fn adds(path: &str, lines: &[&str]) -> Patch {
    let body: String = lines.iter().map(|line| format!("+{line}\n")).collect();
    let text = format!(
        "diff --git a/{path} b/{path}\nnew file mode 100644\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1,{} @@\n{body}",
        lines.len()
    );
    Patch::new(text.into_bytes(), tree())
}

/// An answer that calls every point of `asked` met, but for what `others` says.
fn answer(asked: &[Topic], others: &[(&str, &str)]) -> String {
    let points: Vec<String> = asked
        .iter()
        .flat_map(|topic| &topic.points)
        .map(|point| {
            others.iter().find(|(key, _)| *key == point.key).map_or_else(
                || {
                    format!(
                        r#"{{"point": "{}", "state": "met", "why": "It is done.", "places": [{{"path": "src/login.rs", "line": 4}}]}}"#,
                        point.key
                    )
                },
                |(_, said)| said.to_string(),
            )
        })
        .filter(|said| !said.is_empty())
        .collect();
    format!(
        "I read the change.\n```json\n{{\"security\": {{\"summary\": \"One thing is open.\", \"points\": [{}]}}}}\n```",
        points.join(", ")
    )
}

const NO_LIMIT: &str = r#"{"point": "login.tries", "state": "open", "why": "Nothing counts wrong tries.", "places": [{"path": "src/login.rs", "line": 12}], "fix": "Count wrong tries per account and stop after five."}"#;

#[test]
fn every_point_has_a_key_of_its_own_under_its_topic() {
    let mut seen = std::collections::BTreeSet::new();
    let all = lists();
    assert_eq!(all.len(), 8);
    for topic in &all {
        assert!(!topic.points.is_empty() && !topic.name.is_empty() && !topic.about.is_empty());
        for point in &topic.points {
            assert!(point.key.starts_with(&format!("{}.", topic.key)), "{}", point.key);
            assert!(seen.insert(point.key.clone()), "{} twice", point.key);
            assert!(point.title.chars().count() <= 80, "{}", point.key);
            assert!(
                !point.title.ends_with('.') && point.detail.ends_with('.'),
                "{}",
                point.key
            );
        }
    }
}

#[test]
fn a_task_is_matched_by_its_words() {
    for (task, expected) in [
        ("Add a login page with a password reset", &["login"][..]),
        ("Let people sign in with Google", &["login"]),
        ("Give the super admin a page that lists all roles", &["admin"]),
        ("Send a newsletter to our customers", &["customer_data", "marketing"]),
        ("Let shops refund a payment", &["payments"]),
        ("Accept file uploads up to 5 MB", &["uploads"]),
        ("Verify the signature of incoming webhooks", &["api"]),
        ("Add a contact form", &["forms"]),
        ("Rename the login button and fix signUp()", &["login"]),
        ("Make the header blue", &[]),
        ("Speed up the author index", &[]),
        ("Transform the platform's logins table", &["login"]),
        ("", &[]),
    ] {
        assert_eq!(keys(&found_in_task(task)), expected, "{task}");
    }
}

#[test]
fn what_was_found_says_which_word_did_it() {
    let found = found_in_task("Limit the Sign-In page to five tries");
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].word.as_str(), found[0].path.as_deref()), ("sign in", None));
}

#[test]
fn a_change_is_matched_by_its_paths_and_by_the_lines_it_adds() {
    let quiet = adds("src/session.rs", &["let total = 1;"]);
    let found = found_in_change(&[changed("app/Http/Controllers/Auth/LoginController.php")], &quiet);
    assert_eq!(keys(&found), ["login"]);
    assert_eq!(
        found[0].path.as_deref(),
        Some("app/Http/Controllers/Auth/LoginController.php")
    );

    let patch = adds("src/people.rs", &["let hash = hash_password(&typed);"]);
    let found = found_in_change(&[changed("src/people.rs")], &patch);
    assert_eq!(keys(&found), ["login"]);
    assert_eq!(
        (found[0].word.as_str(), found[0].path.as_deref()),
        ("password", Some("src/people.rs"))
    );
}

#[test]
fn what_a_change_takes_out_or_only_says_in_tests_and_words_does_not_count() {
    let removed = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,2 +1 @@\n-let password = 1;\n let one = 1;\n";
    let patch = Patch::new(removed.as_bytes().to_vec(), tree());
    assert!(found_in_change(&[changed("src/a.rs")], &patch).is_empty());

    for path in ["tests/login.rs", "docs/login.md", "package-lock.json"] {
        let patch = adds(path, &["the password and the webhook"]);
        assert!(found_in_change(&[changed(path)], &patch).is_empty(), "{path}");
    }

    let spoken = adds(
        "src/a.rs",
        &[
            "// The password is checked elsewhere.",
            "use crate::webhooks::Webhook;",
            " * a refund",
        ],
    );
    assert!(found_in_change(&[changed("src/a.rs")], &spoken).is_empty());
}

#[test]
fn an_added_line_that_looks_like_a_header_does_not_hide_the_rest() {
    let patch = adds(
        "src/people.rs",
        &[
            "++ b/tests/login.rs",
            "diff --git a/tests/x b/tests/x",
            "check(password)",
        ],
    );
    assert_eq!(keys(&found_in_change(&[changed("src/people.rs")], &patch)), ["login"]);
}

#[test]
fn ordinary_code_is_not_called_a_risk() {
    let patch = adds(
        "resources/js/Menu.tsx",
        &[
            "<nav role=\"navigation\">",
            "const stop = events.subscribe(update);",
            "return () => stop.unsubscribe();",
            "- uses: actions/checkout@v4",
            "const client = new HttpClient();",
        ],
    );
    let found = found_in_change(&[changed("resources/js/Menu.tsx")], &patch);
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn picked_topics_come_in_the_order_of_the_lists_and_unknown_ones_are_refused() {
    let picked = pick(&["marketing", "login", "marketing"]);
    let names: Vec<&str> = picked.iter().map(|topic| topic.key.as_str()).collect();
    assert_eq!(names, ["login", "marketing"]);
    assert!(topics(&["login", "passports"]).is_err());
    assert!(pick(&[]).is_empty());
}

#[test]
fn the_agent_is_told_each_point_of_its_topics_and_nothing_without_one() {
    assert_eq!(brief(&[]), "");
    let told = brief(&pick(&["login"]));
    for point in &pick(&["login"])[0].points {
        assert!(
            told.contains(&point.title) && told.contains(&point.detail),
            "{}",
            point.key
        );
    }
    assert!(!told.contains("campaign"));
}

#[test]
fn the_checker_is_given_the_change_and_every_key_it_must_answer_for() {
    let asked = pick(&["login", "forms"]);
    let patch = adds("src/login.rs", &["fn login() {}"]);
    let task = check_task(&asked, "Add a login page", &patch, &[changed("src/login.rs")]);
    for point in asked.iter().flat_map(|topic| &topic.points) {
        assert!(task.contains(&point.key), "{}", point.key);
    }
    assert!(task.contains("+fn login() {}") && task.contains("Add a login page"));
    assert!(!task.contains("payments."));
}

#[test]
fn reads_what_was_said_of_each_point() {
    let asked = pick(&["login"]);
    let check = Check::read(
        &asked,
        tree(),
        Some(&answer(&asked, &[("login.tries", NO_LIMIT)])),
        None,
    );
    assert_eq!((check.failure(), check.summary()), (None, Some("One thing is open.")));
    assert_eq!(check.points().len(), asked[0].points.len());
    let open: Vec<_> = check.open().collect();
    assert_eq!(open.len(), 1);
    assert_eq!(
        (open[0].point.key.as_str(), open[0].state),
        ("login.tries", State::Open)
    );
    assert_eq!(open[0].places[0].path, "src/login.rs");
    assert_eq!(open[0].places[0].line, Some(12));
    assert_eq!(
        open[0].fix.as_deref(),
        Some("Count wrong tries per account and stop after five.")
    );
    assert_eq!(check.to_look_at(), ["login.tries"]);
}

#[test]
fn a_point_nobody_answered_for_stays_open() {
    let asked = pick(&["login"]);
    let check = Check::read(&asked, tree(), Some(&answer(&asked, &[("login.hash", "")])), None);
    assert_eq!(check.failure(), None);
    assert_eq!(check.to_look_at(), ["login.hash"]);
    assert!(check.open().next().unwrap().why.contains("said nothing"));
}

#[test]
fn a_topic_that_is_not_there_needs_no_word_on_each_point() {
    let asked = pick(&["login", "payments"]);
    let said = answer(&pick(&["login"]), &[]).replace("\"points\"", "\"absent\": [\"payments\"], \"points\"");
    let check = Check::read(&asked, tree(), Some(&said), None);
    assert_eq!(check.failure(), None);
    assert!(check.to_look_at().is_empty());
    let payments = check
        .points()
        .iter()
        .filter(|said| said.point.key.starts_with("payments."));
    assert!(payments.clone().count() > 0 && payments.clone().all(|said| said.state == State::NotRelevant));
}

#[test]
fn anything_out_of_format_is_no_check_and_has_to_be_looked_at() {
    let asked = pick(&["login"]);
    let good = answer(&asked, &[("login.tries", NO_LIMIT)]);
    for (from, to) in [
        ("\"state\": \"open\"", "\"state\": \"fine\""),
        ("\"point\": \"login.tries\"", "\"point\": \"login.passports\""),
        ("\"point\": \"login.tries\"", "\"point\": \"login.hash\""),
        ("\"point\": \"login.tries\"", "\"point\": \"payments.cards\""),
        ("Nothing counts wrong tries.", ""),
        ("Nothing counts wrong tries.", "a\\u0007b"),
        ("\"src/login.rs\", \"line\": 12", "\"../../etc/passwd\", \"line\": 12"),
        ("\"line\": 12", "\"line\": 0"),
        ("\"fix\":", "\"approve\":"),
        ("\"summary\": \"One thing is open.\", ", ""),
        ("\"points\"", "\"absent\": [\"payments\"], \"points\""),
        ("\"points\"", "\"absent\": [\"login\"], \"points\""),
    ] {
        let bad = good.replacen(from, to, 1);
        assert_ne!(bad, good, "{from}");
        let check = Check::read(&asked, tree(), Some(&bad), None);
        assert!(check.failure().is_some(), "{from} -> {to}");
        assert!(check.points().is_empty() && check.summary().is_none());
        assert_eq!(check.to_look_at(), [NOT_CHECKED]);
    }
    let stopped = Check::read(&asked, tree(), Some(&good), Some("it was stopped."));
    assert_eq!(stopped.failure(), Some("it was stopped"));
    assert!(Check::read(&asked, tree(), None, None).failure().is_some());
}

#[test]
fn whoever_approves_has_to_have_looked_at_every_open_point() {
    let asked = pick(&["login"]);
    let check = Check::read(
        &asked,
        tree(),
        Some(&answer(&asked, &[("login.tries", NO_LIMIT), ("login.hash", "")])),
        None,
    );
    let said = |keys: &[&str]| -> Vec<String> { keys.iter().map(|key| key.to_string()).collect() };
    assert_eq!(check.not_looked_at(&said(&[])), ["login.hash", "login.tries"]);
    assert_eq!(check.not_looked_at(&said(&["login.tries"])), ["login.hash"]);
    // One that isn't open counts for nothing.
    assert_eq!(
        check.not_looked_at(&said(&["login.tries", "login.reset"])),
        ["login.hash"]
    );
    assert!(check.not_looked_at(&said(&["login.tries", "login.hash"])).is_empty());

    let failed = Check::read(&asked, tree(), None, Some("it was stopped"));
    assert_eq!(failed.not_looked_at(&said(&["login.tries"])), [NOT_CHECKED]);
    assert!(failed.not_looked_at(&said(&[NOT_CHECKED])).is_empty());
}

#[test]
fn a_checks_hash_binds_the_list_the_tree_and_what_was_said() {
    let asked = pick(&["login"]);
    let good = answer(&asked, &[]);
    let hash = |asked: &[Topic], tree: Digest, answer: &str| Check::read(asked, tree, Some(answer), None).hash();
    let first = hash(&asked, tree(), &good);
    assert_eq!(first, hash(&asked, tree(), &good));
    assert_ne!(first, hash(&asked, tollgate_core::hash::sha256(b"other"), &good));
    assert_ne!(
        first,
        hash(&asked, tree(), &answer(&asked, &[("login.tries", NO_LIMIT)]))
    );
    let mut reworded = asked.clone();
    reworded[0].points[0].title.push('!');
    assert_ne!(first, hash(&reworded, tree(), &good));
    assert_ne!(first, Check::read(&asked, tree(), None, Some("it was stopped")).hash());
    assert_ne!(security::hash(&asked), security::hash(&reworded));
}

/// A seal, the change to it, and its patch.
fn change() -> (Manifest, Vec<Change>, Patch) {
    let seal = Manifest::default();
    let changes = vec![changed("src/login.rs")];
    let patched = seal.apply(&changes).tree_hash();
    (seal, changes, Patch::new(b"patch".to_vec(), patched))
}

fn asks(approvals: u32, role: Option<&str>) -> Review {
    let level = ReviewRules::new("org").security(SecurityRule::new(approvals, role).unwrap());
    Review::resolve(vec![level]).unwrap()
}

fn person(id: &str, role: &str) -> Approver {
    Approver {
        id: id.into(),
        roles: vec![role.into()],
    }
}

#[test]
fn an_open_point_adds_its_weight_and_the_approvals_its_rule_asks_for() {
    let (seal, changes, patch) = change();
    let asked = pick(&["login"]);
    let review = asks(2, None);
    let assess = |check: Option<&Check>| review.assess_checked(&seal, &changes, &patch, 1, &[], check).unwrap();

    let clean = Check::read(&asked, patch.tree(), Some(&answer(&asked, &[])), None);
    let nothing = assess(None);
    let met = assess(Some(&clean));
    assert_eq!((met.score, met.requirements.len()), (nothing.score, 1));
    assert_eq!(met.security.as_ref(), Some(&clean));

    let open = Check::read(
        &asked,
        patch.tree(),
        Some(&answer(&asked, &[("login.tries", NO_LIMIT)])),
        None,
    );
    let short = assess(Some(&open));
    assert_eq!(short.score, nothing.score + Severity::High.points());
    let factor = short.factors.last().unwrap();
    assert_eq!(
        (factor.name, factor.paths.as_slice()),
        ("security", &["src/login.rs".to_string()][..])
    );
    assert_eq!(short.requirements[1].approvals, 2);
    assert!(!short.met(&[person("user:1", "developer")]));
    assert!(short.met(&[person("user:1", "developer"), person("user:2", "developer")]));

    // No answer counts against the change, not for it.
    let failed = Check::read(&asked, patch.tree(), None, Some("it was stopped"));
    let unknown = assess(Some(&failed));
    assert!(unknown.score > nothing.score);
    assert_eq!(unknown.requirements[1].approvals, 2);
}

#[test]
fn every_levels_requirement_applies() {
    let (seal, changes, patch) = change();
    let asked = pick(&["login"]);
    let levels = vec![
        ReviewRules::new("org").security(SecurityRule::new(1, Some("chief_engineer")).unwrap()),
        ReviewRules::new("repo:shop").security(SecurityRule::new(2, None).unwrap()),
    ];
    let failed = Check::read(&asked, patch.tree(), None, None);
    let found = Review::resolve(levels)
        .unwrap()
        .assess_checked(&seal, &changes, &patch, 1, &[], Some(&failed))
        .unwrap();
    let asked: Vec<_> = found.requirements[1..]
        .iter()
        .map(|one| (one.level.as_str(), one.approvals, one.role.as_deref()))
        .collect();
    assert_eq!(asked, [("org", 1, Some("chief_engineer")), ("repo:shop", 2, None)]);
}

#[test]
fn a_check_for_another_change_or_that_no_rule_asks_for_is_refused() {
    let (seal, changes, patch) = change();
    let asked = pick(&["login"]);
    let other = Check::read(&asked, tree(), Some(&answer(&asked, &[])), None);
    assert!(
        asks(1, None)
            .assess_checked(&seal, &changes, &patch, 1, &[], Some(&other))
            .is_err()
    );
    let good = Check::read(&asked, patch.tree(), Some(&answer(&asked, &[])), None);
    let silent = Review::resolve(vec![ReviewRules::new("org")]).unwrap();
    assert!(
        silent
            .assess_checked(&seal, &changes, &patch, 1, &[], Some(&good))
            .is_err()
    );
}

#[test]
fn a_check_that_never_came_counts_only_where_one_was_wanted() {
    let asked = pick(&["login"]);
    let good = Check::read(&asked, tree(), Some(&answer(&asked, &[])), None);
    assert_eq!(standing(true, &asked, tree(), Some(good.clone())), Some(good.clone()));
    assert_eq!(standing(false, &asked, tree(), Some(good)), None);
    assert_eq!(standing(false, &asked, tree(), None), None);
    assert_eq!(standing(true, &[], tree(), None), None);
    let missing = standing(true, &asked, tree(), None).unwrap();
    assert_eq!(
        (missing.failure(), missing.to_look_at()),
        (Some("it did not run"), vec![NOT_CHECKED])
    );
}

#[test]
fn a_whole_project_is_asked_the_same_and_told_what_people_set_aside() {
    let asked = pick(&["login"]);
    let scope = ScopeRules::new("org", None, &["migrations/**"], None).unwrap();
    let project = security::Project {
        name: "shop-api".into(),
        uses: vec![("shop-ui".into(), Some("its buttons".into()))],
        scope: EffectiveScope::resolve(&[scope]).unwrap(),
    };
    let aside = SetAside {
        title: "Offer a second step".into(),
        outcome: "turned down: our customers sign in through their company".into(),
    };
    let task = checkup_task(&project, &asked, &[aside]);
    for part in [
        "shop-api",
        "shop-ui",
        "login.tries",
        "migrations/**",
        "through their company",
    ] {
        assert!(task.contains(part), "{part}");
    }
    let said = Answers::read(&answer(&asked, &[("login.hash", "")]), &asked).unwrap();
    assert_eq!(said.points[0].state, State::Unanswered);
    assert_eq!(said.points.len(), asked[0].points.len());
}

#[test]
fn an_approval_is_bound_to_the_check_and_older_changes_hash_as_before() {
    let (seal, changes, patch) = change();
    let asked = pick(&["login"]);
    let level = || {
        ReviewRules::new("org")
            .reviewer(ReviewerRule::new("tests", None, 1, None).unwrap())
            .security(SecurityRule::new(1, None).unwrap())
    };
    let review = Review::resolve(vec![level()]).unwrap();
    let bare = review.assess(&seal, &changes, &patch, 1, &[]).unwrap().verdicts();
    let bound = |answer: &str| {
        let check = Check::read(&asked, patch.tree(), Some(answer), None);
        review
            .assess_checked(&seal, &changes, &patch, 1, &[], Some(&check))
            .unwrap()
            .verdicts()
    };
    let met = bound(&answer(&asked, &[]));
    assert!(bare.is_some() && met.is_some() && bare != met);
    assert_ne!(met, bound(&answer(&asked, &[("login.tries", NO_LIMIT)])));

    // Without a check it is the hash of the verdicts alone, as it always was.
    let old = Review::resolve(vec![
        ReviewRules::new("org").reviewer(ReviewerRule::new("tests", None, 1, None).unwrap()),
    ])
    .unwrap();
    assert_eq!(bare, old.assess(&seal, &changes, &patch, 1, &[]).unwrap().verdicts());

    // With only a check there is still something to bind.
    let alone = asks(1, None);
    let check = Check::read(&asked, patch.tree(), None, None);
    let found = alone
        .assess_checked(&seal, &changes, &patch, 1, &[], Some(&check))
        .unwrap();
    assert!(found.verdicts().is_some());
}
