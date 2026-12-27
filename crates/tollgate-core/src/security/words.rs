//! Which topics a task or a change touches, told by its words.
//!
//! Words are a hint, not a proof: a task may say nothing of what it touches. That is why a
//! person can add topics, a change is looked at again once it is made, and nothing here ever
//! takes a topic away. English only, since that is what code is written in.

use std::collections::HashMap;
use std::sync::OnceLock;

use super::lists::LISTS;
use crate::review::{is_dependency, is_test};
use crate::tree::{Change, ChangeKind};

/// Where a phrase counts.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Where {
    /// What a person asked for.
    Task,
    /// The path of a changed file.
    Path,
    /// A line a change adds.
    Line,
}
use Where::{Line, Path, Task};

/// The phrases that tell a topic, in lower case with one space between words. The last word
/// also counts in the plural. Those that mean something else in code count only in a task.
const PHRASES: &[(&str, &[Where], &[&str])] = &[
    (
        "login",
        &[Task, Path, Line],
        &[
            "login",
            "log in",
            "logout",
            "sign in",
            "signin",
            "sign up",
            "signup",
            "sign out",
            "password",
            "passcode",
            "passkey",
            "two factor",
            "2fa",
            "mfa",
            "otp",
            "one time code",
            "magic link",
            "reset link",
            "oauth",
            "oauth2",
            "sso",
            "single sign on",
        ],
    ),
    (
        "login",
        &[Task, Path],
        &[
            "auth",
            "authentication",
            "authenticate",
            "registration",
            "register user",
            "second step",
        ],
    ),
    ("login", &[Task], &["session cookie", "forgot"]),
    (
        "admin",
        &[Task, Path, Line],
        &[
            "admin",
            "administrator",
            "superadmin",
            "superuser",
            "super user",
            "impersonate",
            "impersonation",
            "rbac",
            "user role",
            "assign role",
            "role id",
            "back office",
            "backoffice",
        ],
    ),
    ("admin", &[Task, Path], &["role", "permission"]),
    ("admin", &[Path], &["policies"]),
    ("admin", &[Task], &["access control", "who may", "who can see"]),
    (
        "customer_data",
        &[Task, Path, Line],
        &[
            "customer",
            "tenant",
            "multitenant",
            "patient",
            "personal data",
            "personal information",
            "customer data",
        ],
    ),
    (
        "customer_data",
        &[Task],
        &[
            "client",
            "user data",
            "user profile",
            "gdpr",
            "contact list",
            "address book",
            "invoice",
            "order history",
            "private file",
            "private document",
            "each company",
            "another company",
            "other user",
            "another user",
        ],
    ),
    (
        "marketing",
        &[Task, Path, Line],
        &[
            "marketing",
            "campaign",
            "newsletter",
            "mailing list",
            "bulk email",
            "bulk mail",
            "bulk sms",
            "bulk message",
            "mass email",
            "email blast",
            "landing page",
            "promotional",
        ],
    ),
    (
        "marketing",
        &[Task],
        &[
            "unsubscribe",
            "send email",
            "send emails to",
            "send messages to",
            "send sms",
            "broadcast message",
            "email template",
            "whatsapp message",
            "sms message",
        ],
    ),
    (
        "payments",
        &[Task, Path, Line],
        &[
            "payment",
            "credit card",
            "card number",
            "refund",
            "billing",
            "payout",
            "stripe",
            "paypal",
            "cvv",
            "cvc",
            "iban",
            "bank account",
        ],
    ),
    ("payments", &[Task, Path], &["checkout", "coupon", "pricing", "wallet"]),
    (
        "payments",
        &[Task],
        &[
            "pay",
            "price",
            "discount",
            "subscription",
            "purchase",
            "charge customer",
        ],
    ),
    (
        "uploads",
        &[Task, Path, Line],
        &["upload", "uploaded", "uploader", "attachment", "dropzone", "multipart"],
    ),
    ("uploads", &[Task, Path], &["avatar"]),
    (
        "uploads",
        &[Task],
        &[
            "import file",
            "import csv",
            "import excel",
            "profile picture",
            "add photo",
            "add file",
        ],
    ),
    (
        "api",
        &[Task, Path, Line],
        &[
            "webhook",
            "api key",
            "apikey",
            "api token",
            "access token",
            "client secret",
            "secret key",
            "private key",
            "jwt",
            "bearer",
        ],
    ),
    ("api", &[Task, Path], &["api"]),
    ("api", &[Task], &["third party", "integrate with", "integration with"]),
    (
        "forms",
        &[Task, Path],
        &["form", "contact form", "search box", "comment box", "survey"],
    ),
    (
        "forms",
        &[Task],
        &[
            "input field",
            "text field",
            "user input",
            "filter",
            "comments",
            "let people type",
        ],
    ),
    (
        "forms",
        &[Line],
        &[
            "form action",
            "form method",
            "use form",
            "textarea",
            "inner html",
            "dangerously set inner html",
            "raw sql",
            "db raw",
            "where raw",
            "select raw",
            "shell exec",
            "req body",
            "request body",
            "request input",
            "request all",
        ],
    ),
];

/// A topic something touches, and what says so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The topic's key.
    pub topic: String,
    /// The phrase that told it.
    pub word: String,
    /// The changed file it is in or that is named so, for a change.
    pub path: Option<String>,
}

/// The topics a task's words touch, each once, in the order of the lists.
pub fn found_in_task(task: &str) -> Vec<Found> {
    let mut found = Finds::default();
    found.search(task, Task, None);
    found.in_order()
}

/// The topics a change touches, by the paths it changes and the lines it adds, each once and
/// in the order of the lists. Tests, documentation, comments and lock files don't count: they
/// speak of features more than they make them.
pub fn found_in_change(changes: &[Change], patch: &crate::patch::Patch) -> Vec<Found> {
    let mut found = Finds::default();
    for change in changes {
        if change.kind != ChangeKind::Deleted && counts(&change.path) {
            found.search(&change.path, Path, Some(&change.path));
        }
    }
    // Lines that aren't text can't be read by a person either.
    let text = String::from_utf8_lossy(patch.bytes());
    added(&text, |path, line| {
        if counts(path) && !only_speaks(line) {
            found.search(line, Line, Some(path));
        }
        !found.all()
    });
    found.in_order()
}

fn counts(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let words = [".md", ".mdx", ".rst", ".txt", ".adoc", ".lock", ".svg", ".snap"];
    !is_test(path) && !is_dependency(path) && !words.iter().any(|end| lower.ends_with(end))
}

/// Whether a line is a comment or only names what a file uses. A line of code taken for one
/// costs little: a change that makes a feature has many lines about it.
fn only_speaks(line: &str) -> bool {
    let line = line.trim_start();
    [
        "//", "#", "*", "/*", "<!--", "--", "use ", "import ", "pub mod ", "mod ",
    ]
    .iter()
    .any(|start| line.starts_with(start))
}

#[derive(Default)]
struct Finds(HashMap<&'static str, Found>);

impl Finds {
    fn search(&mut self, text: &str, place: Where, path: Option<&str>) {
        let said = words(text);
        for start in 0..said.len() {
            let Some(phrases) = index().get(singular_or_same(&said[start])) else {
                continue;
            };
            for &(topic, places, phrase) in phrases {
                if places.contains(&place) && !self.0.contains_key(topic) && begins_with(&said[start..], phrase) {
                    self.0.insert(
                        topic,
                        Found {
                            topic: topic.to_string(),
                            word: phrase.to_string(),
                            path: path.map(str::to_string),
                        },
                    );
                }
            }
        }
    }

    fn all(&self) -> bool {
        self.0.len() == LISTS.len()
    }

    fn in_order(mut self) -> Vec<Found> {
        LISTS.iter().filter_map(|(key, ..)| self.0.remove(key)).collect()
    }
}

type Phrase = (&'static str, &'static [Where], &'static str);

/// The phrases by their first word, as a plural stripped of its ending.
fn index() -> &'static HashMap<&'static str, Vec<Phrase>> {
    static INDEX: OnceLock<HashMap<&'static str, Vec<Phrase>>> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut index: HashMap<&'static str, Vec<Phrase>> = HashMap::new();
        for &(topic, places, phrases) in PHRASES {
            for &phrase in phrases {
                let first = phrase.split(' ').next().unwrap_or(phrase);
                index
                    .entry(singular_or_same(first))
                    .or_default()
                    .push((topic, places, phrase));
            }
        }
        index
    })
}

/// `word` without a final s, so a word and its plural are found in one place.
fn singular_or_same(word: &str) -> &str {
    word.strip_suffix('s').unwrap_or(word)
}

/// Whether `said` starts with `phrase`, whose last word may be said in the plural.
fn begins_with(said: &[String], phrase: &str) -> bool {
    let mut said = said.iter();
    let mut wanted = phrase.split(' ').peekable();
    while let Some(word) = wanted.next() {
        let Some(heard) = said.next() else { return false };
        let plural = wanted.peek().is_none() && heard.strip_suffix('s') == Some(word);
        if heard != word && !plural {
            return false;
        }
    }
    true
}

/// The words of `text` in lower case. `signUp`, `sign_up` and `sign-up` are two words each.
pub(crate) fn words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut before: Option<char> = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if !c.is_alphanumeric() {
            words.extend((!word.is_empty()).then(|| std::mem::take(&mut word)));
            before = None;
            continue;
        }
        // A capital starts a word after a small letter, or before one: `HTMLForm`.
        let starts = c.is_uppercase()
            && before
                .is_some_and(|before| !before.is_uppercase() || chars.peek().is_some_and(|next| next.is_lowercase()));
        if starts {
            words.extend((!word.is_empty()).then(|| std::mem::take(&mut word)));
        }
        word.extend(c.to_lowercase());
        before = Some(c);
    }
    words.extend((!word.is_empty()).then_some(word));
    words
}

/// Gives `see` each line a patch adds, with the file it is added to, until it says to stop.
/// What a hunk holds is told by the lines its header counts, so no line of a file can pass
/// for a header.
fn added(patch: &str, mut see: impl FnMut(&str, &str) -> bool) {
    let (mut old, mut new) = (0usize, 0usize);
    let mut path = "";
    for line in patch.lines() {
        if old + new > 0 {
            match line.as_bytes().first() {
                Some(b'+') => {
                    new = new.saturating_sub(1);
                    if !see(path, &line[1..]) {
                        return;
                    }
                }
                Some(b'-') => old = old.saturating_sub(1),
                Some(b'\\') => {}
                _ => (old, new) = (old.saturating_sub(1), new.saturating_sub(1)),
            }
        } else if let Some(named) = line.strip_prefix("+++ ") {
            let named = named.trim_matches('"');
            path = named.strip_prefix("b/").unwrap_or(named);
        } else if let Some(counts) = line.strip_prefix("@@ ") {
            (old, new) = hunk(counts).unwrap_or_default();
        }
    }
}

/// How many old and new lines a hunk holds, from what follows its first `@@`.
fn hunk(header: &str) -> Option<(usize, usize)> {
    let mut ranges = header.split(' ');
    let mut count = |sign: char| -> Option<usize> {
        let range = ranges.next()?.strip_prefix(sign)?;
        match range.split_once(',') {
            Some((_, count)) => count.parse().ok(),
            None => Some(1),
        }
    };
    Some((count('-')?, count('+')?))
}
