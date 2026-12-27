//! Acceptance (V41): the same steps run on the code before a change and with it, and what they
//! end with and print is read so that nothing but a bug that showed and is gone says "gone".
//!
//! Docker tests skip when Docker is missing, unless `TOLLGATE_REQUIRE_DOCKER=1` (as in CI).

mod common;

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use common::{TEST_IMAGE, TempDir, demo_repo, docker_ready, read};
use tollgate_core::hash::sha256;
use tollgate_core::patch::Patch;
use tollgate_core::proof::{self, Again, Answer, Came, Proof, Steps, Thing, Tried, Verdict, reads_like_a_bug};
use tollgate_core::rules::{EffectiveScope, Mode, ScopeRules};
use tollgate_core::sandbox::{Exit, Image, LocalSandbox, Sandbox, Service, ServiceUsed, Services, Stop};
use tollgate_core::scope;
use tollgate_core::seal::Seal;
use tollgate_core::verify::{Checks, RequiredCheck};

const FIXED: &str = "pub fn add(a: i32, b: i32) -> i32 { a + b }\n";
const STILL_WRONG: &str = "pub fn add(a: i32, b: i32) -> i32 { a * b - a }\n";

/// Steps for the demo repository, whose `add` takes away: they look at what it does and say so.
const SHOWS: &str = r#"
echo 'compiling' >&2
if grep -q 'a + b' src/lib.rs; then got=5 right=yes; else got=1 right=no; fi
[ -s src/lib.rs ] || exit 1
echo 'DID: added 3 and 2'
echo "GOT: $got"
echo 'SHOULD: 5'
echo "RIGHT: $right"
[ $right = yes ] || exit 20
"#;

fn steps(script: &str) -> Steps {
    Steps {
        script: script.into(),
        shows: "Adding takes away.".into(),
        not_checked: "Nothing.".into(),
    }
}

fn local() -> LocalSandbox {
    LocalSandbox::new(Some("local")).unwrap()
}

fn image() -> Image {
    Image::pinned(TEST_IMAGE).unwrap()
}

/// A sealed demo repository, and room for the tries.
struct Bench {
    _repo: TempDir,
    dirs: TempDir,
    seal: Seal,
}

impl Bench {
    fn new() -> Bench {
        let (repo, commit) = demo_repo();
        let dirs = TempDir::new("proof");
        let seal = Seal::create(repo.path(), &commit, &[], &dirs.path().join("sealed")).unwrap();
        Bench {
            _repo: repo,
            dirs,
            seal,
        }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dirs.path().join(name)
    }

    /// The change that puts `source` in place of the code.
    fn change(&self, source: Option<&str>) -> Patch {
        let work = self.at("work");
        self.seal.restore(&work).unwrap();
        match source {
            Some(source) => fs::write(work.join("src/lib.rs"), source).unwrap(),
            None => fs::remove_file(work.join("src/lib.rs")).unwrap(),
        }
        let rules = ScopeRules::new("org", Some(&["**"]), &[], None).unwrap();
        let scope = EffectiveScope::resolve(&[rules]).unwrap();
        let inspection = scope::inspect(Mode::Build, &scope, &self.seal, &work).unwrap();
        let patch = Patch::build(&self.seal, &work, &inspection, &self.at("scratch")).unwrap();
        fs::remove_dir_all(work).unwrap();
        patch
    }

    fn run(&self, sandbox: &dyn Sandbox, patch: Option<&Patch>, script: &str, services: &Services) -> Tried {
        let dest = self.at("try");
        let tried = proof::run(
            sandbox,
            &image(),
            &self.seal,
            patch,
            &steps(script),
            services,
            &dest,
            Duration::from_secs(20),
        )
        .unwrap();
        fs::remove_dir_all(dest).unwrap();
        tried
    }

    fn on_old(&self, script: &str) -> Tried {
        self.run(&local(), None, script, &Services::default())
    }

    /// What `script` says of the change to `source`.
    fn proof(&self, script: &str, source: Option<&str>) -> Proof {
        let patch = self.change(source);
        let before = self.on_old(script);
        let after = self.run(&local(), Some(&patch), script, &Services::default());
        Proof {
            seal: self.seal.tree_hash(),
            patch: patch.digest(),
            tree: patch.tree(),
            image: TEST_IMAGE.into(),
            sandbox: "local".into(),
            isolated: false,
            services: Vec::new(),
            steps: steps(script),
            before,
            after: Some(after),
        }
    }
}

fn thing(right: Option<bool>) -> Thing {
    Thing {
        did: "added 3 and 2".into(),
        got: "1".into(),
        should: "5".into(),
        right,
    }
}

fn tried(exit: Exit, things: Vec<Thing>) -> Tried {
    Tried {
        exit,
        duration: Duration::from_secs(1),
        stdout: sha256(b""),
        stderr: sha256(b""),
        truncated: false,
        things,
        left_out: 0,
        printed: String::new(),
    }
}

#[test]
fn a_bug_that_showed_is_gone_or_still_there() {
    let bench = Bench::new();
    let gone = bench.proof(SHOWS, Some(FIXED));
    assert_eq!(gone.verdict(), Verdict::Gone);
    assert_eq!((gone.before.came(), gone.before.trouble()), (Came::Bug, None));
    assert_eq!(
        gone.before.things,
        [Thing {
            did: "added 3 and 2".into(),
            got: "1".into(),
            should: "5".into(),
            right: Some(false),
        }]
    );
    let after = gone.after.as_ref().unwrap();
    assert_eq!(after.came(), Came::Right);
    assert_eq!((after.things[0].got.as_str(), after.things[0].right), ("5", Some(true)));
    assert!(after.printed.contains("compiling"), "{}", after.printed);

    assert_eq!(bench.proof(SHOWS, Some(STILL_WRONG)).verdict(), Verdict::StillThere);
}

// THREAT-MODEL.md, T63.
#[test]
fn steps_that_break_never_say_that_a_bug_is_gone() {
    let bench = Bench::new();
    // The change took the file away that the steps look at.
    let broken = bench.proof(SHOWS, None);
    assert_eq!(broken.verdict(), Verdict::Unclear);
    assert_eq!(broken.after.unwrap().trouble().unwrap(), "They broke off with code 1.");

    let told = "echo 'DID: a'; echo 'GOT: b'; echo 'SHOULD: c'";
    for (script, came) in [
        (format!("{told}; echo 'RIGHT: yes'"), Came::Right),
        (format!("{told}; echo 'RIGHT: no'; exit 20"), Came::Bug),
        // One thing came out wrong, whatever they say of another.
        (format!("{told}; {told}; echo 'RIGHT: no'; exit 20"), Came::Bug),
        // An end that says more than what was printed.
        (told.to_string(), Came::CantTell),
        (format!("{told}; exit 20"), Came::CantTell),
        (format!("{told}; echo 'RIGHT: yes'; {told}"), Came::CantTell),
        // An end that says something else.
        (format!("{told}; echo 'RIGHT: no'"), Came::CantTell),
        (format!("{told}; echo 'RIGHT: yes'; exit 20"), Came::CantTell),
        // Nothing was tried, as far as anyone can see.
        ("true".to_string(), Came::CantTell),
        ("exit 20".to_string(), Came::CantTell),
        ("echo 'all is well'".to_string(), Came::CantTell),
        // The steps themselves went wrong.
        (format!("{told}; exit 1"), Came::CantTell),
        (format!("{told}; exit 19"), Came::CantTell),
        (format!("{told}; not-a-program-anyone-has"), Came::CantTell),
        (format!("{told}; kill -9 $$"), Came::CantTell),
    ] {
        let tried = bench.on_old(&script);
        assert_eq!(tried.came(), came, "{script}");
        assert_eq!(tried.trouble().is_some(), came == Came::CantTell, "{script}");
    }
}

#[test]
fn steps_that_take_too_long_are_ended_and_say_nothing() {
    let bench = Bench::new();
    let dest = bench.at("try");
    let run = |sandbox: &dyn Sandbox, timeout: Duration| {
        let script = "echo 'DID: a'; echo 'GOT: b'; echo 'SHOULD: c'; sleep 30";
        proof::run(
            sandbox,
            &image(),
            &bench.seal,
            None,
            &steps(script),
            &Services::default(),
            &dest,
            timeout,
        )
    };
    let late = run(&local(), Duration::from_secs(1)).unwrap();
    assert_eq!((late.exit, late.came()), (Exit::TimedOut, Came::CantTell));
    assert!(late.trouble().unwrap().contains("too long"), "{:?}", late.trouble());
    fs::remove_dir_all(&dest).unwrap();

    // And whoever stops them doesn't wait for them.
    let stop = Stop::new();
    stop.ask();
    let began = Instant::now();
    assert!(run(&local().with_stop(&stop), Duration::from_secs(20)).is_err());
    assert!(began.elapsed() < Duration::from_secs(10));
}

#[test]
fn nothing_is_said_of_a_change_unless_the_bug_showed_first() {
    let bench = Bench::new();
    let whole = bench.proof(SHOWS, Some(FIXED));
    let with = |before: Tried, after: Option<Tried>| {
        Proof {
            before,
            after,
            ..whole.clone()
        }
        .verdict()
    };
    let (yes, no) = (vec![thing(Some(true))], vec![thing(Some(false))]);
    let bug = tried(Exit::Code(20), no.clone());
    let right = tried(Exit::Code(0), yes.clone());
    let crash = tried(Exit::Code(1), no.clone());

    assert_eq!(with(bug.clone(), Some(right.clone())), Verdict::Gone);
    assert_eq!(with(bug.clone(), Some(bug.clone())), Verdict::StillThere);
    assert_eq!(with(bug.clone(), Some(crash.clone())), Verdict::Unclear);
    assert_eq!(with(bug.clone(), None), Verdict::Unclear);
    for before in [right.clone(), crash] {
        assert_eq!(with(before.clone(), None), Verdict::NotShown);
        assert_eq!(with(before, Some(right.clone())), Verdict::NotShown);
    }

    // Steps that stop halfway and end well tried less than before.
    let two = tried(Exit::Code(20), vec![thing(Some(true)), thing(Some(false))]);
    let both = tried(Exit::Code(0), vec![thing(Some(true)), thing(Some(true))]);
    assert_eq!(with(two.clone(), Some(right.clone())), Verdict::Unclear);
    assert_eq!(with(two, Some(both)), Verdict::Gone);

    // Whatever was cut off may be what came out wrong.
    let cut = Tried {
        truncated: true,
        ..right.clone()
    };
    let more = Tried { left_out: 1, ..right };
    for after in [cut, more] {
        assert_eq!(with(bug.clone(), Some(after)), Verdict::Unclear);
    }
}

#[test]
fn each_try_gets_a_fresh_copy_and_the_seal_stays_as_it_was() {
    let bench = Bench::new();
    let script = "[ ! -e left-behind ] || exit 1; touch left-behind; echo gone > src/lib.rs; \
                  echo \"DID: read $(cat README.md)\"; echo 'GOT: it'; echo 'SHOULD: it'; echo 'RIGHT: yes'";
    for _ in 0..2 {
        let tried = bench.on_old(script);
        assert_eq!(tried.came(), Came::Right, "{}", tried.printed);
        assert_eq!(tried.things[0].did, "read # demo");
    }
    assert!(read(&bench.at("sealed"), "src/lib.rs").contains("a - b"));

    // A source that changed since it was sealed gets no steps.
    fs::write(bench.at("sealed").join("src/lib.rs"), FIXED).unwrap();
    let on_another = proof::run(
        &local(),
        &image(),
        &bench.seal,
        None,
        &steps(SHOWS),
        &Services::default(),
        &bench.at("try"),
        Duration::from_secs(20),
    );
    assert!(on_another.is_err());
}

#[test]
fn what_the_steps_print_is_cleaned_and_cut() {
    let bench = Bench::new();
    let tried = bench.on_old(
        r#"
printf 'DID: \033[31mlooked\033[0m at\342\200\256 it\r\n'
printf '   GOT:   %s\n' "$(head -c 3000 /dev/zero | tr '\0' x)"
echo 'SHOULD:'
echo 'RIGHT: Yes.'
echo 'GOT: a second answer to the same thing'
echo 'DID: another'
echo 'RIGHT: maybe'
n=0
while [ $((n += 1)) -le 110 ]; do echo "DID: thing $n"; echo 'RIGHT: yes'; done
"#,
    );
    let first = &tried.things[0];
    assert_eq!((first.did.as_str(), first.should.as_str()), ("looked at it", ""));
    assert_eq!(first.right, Some(true));
    assert!(
        first.got.starts_with("xxx") && first.got.ends_with('…'),
        "{}",
        first.got
    );
    assert!(first.got.chars().count() <= 500);
    assert_eq!(tried.things[1].right, None);
    assert_eq!((tried.things.len(), tried.left_out), (100, 12));
    assert_eq!(tried.came(), Came::CantTell);
}

#[test]
fn an_answer_is_read_or_refused_with_the_reason() {
    let good = "Here they are.\n<steps>\n```sh\necho 'DID: a'\nexit 20\n```\n</steps>\n<shows>\nAdding  takes\naway.\n</shows>\n<not-checked>Nothing.</not-checked>\n";
    let Ok(Answer::Steps(read)) = Answer::read(good) else {
        panic!("{:?}", Answer::read(good));
    };
    assert_eq!(read.script, "echo 'DID: a'\nexit 20");
    assert_eq!(read.shows, "Adding takes away.");
    assert_eq!(read.not_checked, "Nothing.");

    // A script may speak of its own marks.
    let about = "<steps>\necho '</steps>'\nexit 20\n</steps>\n<shows>It.</shows>\n<not-checked>Nothing.</not-checked>";
    let Ok(Answer::Steps(read)) = Answer::read(about) else {
        panic!("{:?}", Answer::read(about));
    };
    assert_eq!(read.script, "echo '</steps>'\nexit 20");

    let cannot = Answer::read("<cannot>\nIt needs a real phone.\n</cannot>");
    assert_eq!(cannot, Ok(Answer::Cannot("It needs a real phone.".into())));

    let long = format!(
        "<steps>{}</steps><shows>It.</shows><not-checked>Nothing.</not-checked>",
        "echo a\n".repeat(20_000)
    );
    for (answer, why) in [
        ("I could not find it.", "no steps"),
        (
            "<steps> </steps><shows>It.</shows><not-checked>Nothing.</not-checked>",
            "no steps",
        ),
        (
            "<steps>true</steps><not-checked>Nothing.</not-checked>",
            "what its steps show",
        ),
        ("<steps>true</steps><shows>It.</shows>", "what its steps don't check"),
        (
            "<steps>a\0b</steps><shows>It.</shows><not-checked>Nothing.</not-checked>",
            "NUL",
        ),
        (long.as_str(), "KiB"),
    ] {
        let refused = Answer::read(answer).unwrap_err();
        assert!(refused.contains(why), "{refused}");
    }
}

fn checks() -> Checks {
    let check = RequiredCheck::new("tests", &["sh", "-c", "make ready && make test"]).unwrap();
    Checks::resolve(&[("org", vec![check])]).unwrap()
}

fn database() -> Service {
    Service {
        name: "postgres".into(),
        image: Image::pinned(&format!("postgres@sha256:{}", "b".repeat(64))).unwrap(),
        port: 5432,
        command: Vec::new(),
        env: [("POSTGRES_PASSWORD".to_string(), "{password}".to_string())].into(),
        connect: [(
            "DATABASE_URL".to_string(),
            "postgres://app:{password}@postgres:5432/app".to_string(),
        )]
        .into(),
    }
}

#[test]
fn the_writer_is_told_the_task_and_where_its_steps_run() {
    let services = Services::resolve(&[("org", vec![database()])]).unwrap();
    let limit = Duration::from_secs(600);
    let task = proof::writer_task("Adding takes away", &image(), &checks(), &services, limit, None);
    for part in [
        "Adding takes away",
        TEST_IMAGE,
        "sh -c 'make ready && make test'",
        "postgres",
        "DATABASE_URL",
        "10 minutes",
        "<steps>",
        "<cannot>",
        "20",
    ] {
        assert!(task.contains(part), "{part}: {task}");
    }
    assert!(!task.contains("{password}") && !task.contains("postgres://"), "{task}");
    let alone = proof::writer_task(
        "Adding takes away",
        &image(),
        &checks(),
        &Services::default(),
        limit,
        None,
    );
    assert!(!alone.contains("DATABASE_URL"));

    // A second try is told what came out on the old code, or why its answer was no use.
    let mut before = tried(Exit::Code(0), vec![thing(Some(true))]);
    before.printed = "DID: added 3 and 2\nGOT: 5".into();
    let missed = steps("echo the-first-script");
    let again = proof::writer_task(
        "Adding takes away",
        &image(),
        &checks(),
        &services,
        limit,
        Some(Again::NotShown(&missed, &before)),
    );
    for part in ["echo the-first-script", "GOT: 5", "Adding takes away"] {
        assert!(again.contains(part), "{part}: {again}");
    }
    let again = proof::writer_task(
        "Adding takes away",
        &image(),
        &checks(),
        &services,
        limit,
        Some(Again::Unread("it holds no steps")),
    );
    assert!(again.contains("it holds no steps"));
}

#[test]
fn the_hash_covers_the_steps_and_everything_that_came_out() {
    let bench = Bench::new();
    let base = bench.proof(SHOWS, Some(FIXED));
    assert_eq!(base.hash(), base.clone().hash());
    type Change = Box<dyn Fn(&mut Proof)>;
    let after = |proof: &mut Proof, change: fn(&mut Tried)| change(proof.after.as_mut().unwrap());
    let variants: Vec<Change> = vec![
        Box::new(|p| p.seal = sha256(b"other")),
        Box::new(|p| p.patch = sha256(b"other")),
        Box::new(|p| p.tree = sha256(b"other")),
        Box::new(|p| p.image.push('0')),
        Box::new(|p| p.sandbox = "docker".into()),
        Box::new(|p| p.isolated = true),
        Box::new(|p| {
            p.services.push(ServiceUsed {
                name: "postgres".into(),
                image: "postgres@sha256:00".into(),
            })
        }),
        Box::new(|p| p.steps.script.push(' ')),
        Box::new(|p| p.steps.shows.push(' ')),
        Box::new(|p| p.steps.not_checked.push(' ')),
        Box::new(|p| p.before.exit = Exit::Code(0)),
        Box::new(|p| p.before.things[0].got = "5".into()),
        Box::new(|p| p.before.things.clear()),
        Box::new(|p| p.after = None),
        Box::new(move |p| after(p, |tried| tried.exit = Exit::TimedOut)),
        Box::new(move |p| after(p, |tried| tried.stdout = sha256(b"other"))),
        Box::new(move |p| after(p, |tried| tried.stderr = sha256(b"other"))),
        Box::new(move |p| after(p, |tried| tried.duration = Duration::from_secs(9))),
        Box::new(move |p| after(p, |tried| tried.truncated = true)),
        Box::new(move |p| after(p, |tried| tried.left_out = 3)),
        Box::new(move |p| after(p, |tried| tried.things[0].right = None)),
        Box::new(move |p| after(p, |tried| tried.things[0].should = "1".into())),
    ];
    for change in variants {
        let mut other = base.clone();
        change(&mut other);
        assert_ne!(other.hash(), base.hash(), "{other:?}");
    }
}

#[test]
fn a_task_that_reads_like_a_bug_is_told_from_a_wish() {
    for bug in [
        "Fix add",
        "BUG: the total is wrong",
        "The export doesn't work any more",
        "Saving a contact does not work on Mondays",
        "App crashes when the list is empty",
        "GET /orders returns error 500",
        "The page shows the incorrect name",
        // Quieter words, where a report begins.
        "The month report misses orders from the last day of the month. It should count them.",
        "Users can't log in after they changed their password",
        "The total isn't updated when an item is removed",
        "Every mail goes out twice",
        "The page shows 1 instead of 5\n\nSeen on Monday.",
        // Nobody can tell by English words, so the person is asked.
        "הכפתור לא שומר את הטופס",
    ] {
        assert!(reads_like_a_bug(bug), "{bug}");
    }
    for wish in [
        "Add a button that exports the list",
        "Let people sign in with GitHub",
        "Rename the prefix of every table",
        "Use a fixed width font in the editor",
        // The same words tell how something new should be.
        "Add a page that doesn't need a login",
        "Export of all orders. Nobody who isn't an admin can open it.",
        "Show the author instead of the date",
        "",
    ] {
        assert!(!reads_like_a_bug(wish), "{wish}");
    }
}

// The steps run code that an agent wrote, so they get what the checks get: no network, and a
// service that is there for one try alone. Its password is in nothing that is kept.
#[test]
fn in_docker_the_steps_are_offline_beside_a_service_of_their_own() {
    if !docker_ready() {
        return;
    }
    let bench = Bench::new();
    let store = Service {
        name: "store".into(),
        image: image(),
        port: 7000,
        // Answers how often it was asked, so a second try would see the first one's visit.
        command: [
            "sh",
            "-c",
            "touch /tmp/asked; exec nc -lk -p 7000 -e sh -c 'echo x >> /tmp/asked; wc -l < /tmp/asked'",
        ]
        .map(String::from)
        .to_vec(),
        env: [("STORE_PASSWORD".to_string(), "{password}".to_string())].into(),
        connect: [("STORE".to_string(), "store:{password}@store:7000".to_string())].into(),
    };
    let services = Services::resolve(&[("org", vec![store])]).unwrap();
    let sandbox = common::docker().with_helper(image());
    let script = r#"
[ -z "$(awk '$2 == "00000000"' /proc/net/route)" ] || exit 1
echo 'DID: asked the store'
echo "GOT: visit $(nc -w 5 store 7000 </dev/null | tr -d ' ') of $STORE"
echo 'SHOULD: an answer'
echo 'RIGHT: yes'
echo "password $STORE" >&2
"#;
    let patch = bench.change(Some(FIXED));
    let mut said = Vec::new();
    for patch in [None, Some(&patch)] {
        let tried = bench.run(&sandbox, patch, script, &services);
        assert_eq!(tried.came(), Came::Right, "{}", tried.printed);
        assert!(!tried.printed.is_empty() && tried.printed.contains("password store:"));
        said.push(tried.things[0].got.clone());
        said.push(tried.printed);
    }
    assert!(said[0].starts_with("visit ") && said[0] == said[2], "{said:?}");
    for text in &said {
        assert!(text.contains("store:[password]@store:7000"), "{text}");
    }
}
