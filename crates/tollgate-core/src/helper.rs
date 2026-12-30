//! What the setup helper may be told, and what it may suggest.
//!
//! The helper is an AI model that answers someone setting Tollgate up and fills in forms
//! for them. It only ever suggests: the person reads a filled-in form and sends it
//! themselves, through the same checks as one they typed. What it reads can still mislead
//! it, such as a repository named to look like an instruction, and people press Save on a
//! form that looks right. So what it may put in one is decided here:
//!
//! - No secret reaches the model. What a person writes is refused if it holds one
//!   ([`secret_in`]), and anything else it is told has them taken out ([`without_secrets`]).
//! - It fills in only the fields [`Form::fields`] names, and never one for a secret.
//! - An address, a folder or an image comes from the person ([`check`]). A token is sent to
//!   the address beside it, so an address the model made up could collect it.
//! - It only makes rules stricter ([`tighten`]). Loosening one is done by hand.
//!
//! A person's own Claude Code can help the same way and through the same checks. It may also
//! read what a run changed, which a ticket or an agent wrote, so that stays apart from what
//! Tollgate says ([`quoted`]).

use std::fmt;
use std::ops::Range;

use crate::ticket::is_invisible;

/// The most tokens one conversation may use before the person starts a new one.
pub const TALK_TOKENS: u64 = 200_000;

/// The console's pages the helper may point someone to.
pub const PAGES: [&str; 15] = [
    "/accounts",
    "/activity",
    "/dashboard",
    "/exports",
    "/harness",
    "/improvements",
    "/integrations",
    "/lessons",
    "/metrics",
    "/notifications",
    "/people",
    "/routes",
    "/rule-sets",
    "/runs",
    "/you",
];

/// A form the helper may fill in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// Connects a code host, a tracker or a monitor.
    Integration,
    /// Adds a project.
    Project,
    /// Adds a model route paid with an API key.
    Route,
    /// Proposes a stricter version of a rule set.
    Rules,
    /// Adds a channel that gets notifications.
    Channel,
    /// Starts a run.
    Run,
    /// Sends a change that waits for approval back to its agent, with notes.
    SendBack,
    /// Writes a lesson every agent on a project is told.
    Lesson,
}

impl Form {
    /// Every form.
    pub const ALL: [Form; 8] = [
        Form::Integration,
        Form::Project,
        Form::Route,
        Form::Rules,
        Form::Channel,
        Form::Run,
        Form::SendBack,
        Form::Lesson,
    ];

    /// The form called `name`, as [`Form::as_str`] writes it.
    pub fn parse(name: &str) -> Option<Form> {
        Form::ALL.into_iter().find(|form| form.as_str() == name)
    }

    /// The form's name.
    pub fn as_str(self) -> &'static str {
        match self {
            Form::Integration => "integration",
            Form::Project => "project",
            Form::Route => "route",
            Form::Rules => "rules",
            Form::Channel => "channel",
            Form::Run => "run",
            Form::SendBack => "send_back",
            Form::Lesson => "lesson",
        }
    }

    /// The fields the helper may fill in. A field for a token, a key, a webhook or a price
    /// is never one of them.
    pub fn fields(self) -> &'static [&'static str] {
        match self {
            Form::Integration => &["provider", "url", "email", "organization"],
            Form::Project => &[
                "host",
                "account",
                "folder",
                "repo",
                "name",
                "branch",
                "check",
                "protected",
                "image",
            ],
            Form::Route => &["name", "provider", "model", "max_data_class"],
            Form::Rules => &[
                "rule_set",
                "protect",
                "checks",
                "max_changed_files",
                "budget_cents",
                "approvals",
            ],
            Form::Channel => &["kind", "name", "team", "events"],
            Form::Run => &["project", "task", "mode", "team", "tests_first"],
            Form::SendBack => &["run", "notes"],
            Form::Lesson => &["project", "text", "path"],
        }
    }
}

/// Why something the helper suggested isn't shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The form has no field by that name the helper may fill in.
    Field {
        /// The form.
        form: &'static str,
        /// The field it tried.
        field: String,
    },
    /// A value holds a secret.
    Secret {
        /// The field.
        field: String,
    },
    /// The value must come from the person, and they never wrote it.
    NotFromThePerson {
        /// The field.
        field: String,
    },
    /// It would loosen a rule.
    Loosens {
        /// The rule.
        rule: &'static str,
    },
    /// It asks for more approvals than there are people who can give one.
    NobodyToApprove {
        /// How many people can approve a change.
        approvers: u64,
    },
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::Field { form, field } => write!(
                f,
                "The helper can't fill in {field:?} on the {form} form. The person does that."
            ),
            Refusal::Secret { field } => write!(f, "{field} holds a secret. The person types those in the form."),
            Refusal::NotFromThePerson { field } => write!(
                f,
                "The person never wrote that {field} here. Leave it out for them to type, or ask for it and use it exactly as they write it."
            ),
            Refusal::Loosens { rule } => write!(
                f,
                "That would loosen {rule}. The helper only makes rules stricter; the person loosens them by hand on the Rules page."
            ),
            Refusal::NobodyToApprove { approvers } => write!(
                f,
                "Only {approvers} can approve changes here, so no change could get that many approvals."
            ),
        }
    }
}

/// Whether the helper may show `form` filled in with `fields`, given what the person
/// wrote in this conversation. A field with several values is given once for each.
pub fn check(form: Form, fields: &[(&str, &str)], written: &[&str]) -> Result<(), Refusal> {
    for (field, value) in fields {
        if !form.fields().contains(field) {
            return Err(Refusal::Field {
                form: form.as_str(),
                field: field.chars().take(40).collect(),
            });
        }
        if secret_in(value).is_some() {
            return Err(Refusal::Secret {
                field: field.to_string(),
            });
        }
        let wrote = |text: &str| written.iter().any(|message| names(message, text));
        let theirs = match (form, *field) {
            (Form::Integration, "url") => host_of(value).is_some_and(wrote),
            (Form::Project, "folder") => wrote(value),
            (Form::Project, "image") => is_official(value) || wrote(value),
            _ => true,
        };
        if !theirs {
            return Err(Refusal::NotFromThePerson {
                field: field.to_string(),
            });
        }
    }
    Ok(())
}

/// Whether `message` holds `text` as a word of its own, not inside a longer one.
fn names(message: &str, text: &str) -> bool {
    let part = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_');
    !text.is_empty()
        && message.match_indices(text).any(|(at, _)| {
            let before = message[..at].chars().next_back();
            let mut after = message[at + text.len()..].chars();
            let (next, then) = (after.next(), after.next());
            // A dot or a slash ends a word only where nothing of the word follows it.
            let goes_on =
                next.is_some_and(part) || (matches!(next, Some('.' | '/' | ':' | '@')) && then.is_some_and(part));
            !before.is_some_and(|c| part(c) || matches!(c, '.' | '/' | '~') && !message[..at].ends_with("//"))
                && !goes_on
        })
}

/// The host of an `https://` address, with its port if it has one. `None` if anything else
/// stands there, such as a user name.
fn host_of(address: &str) -> Option<&str> {
    let rest = address.trim().strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let (host, port) = authority.split_once(':').unwrap_or((authority, "443"));
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.');
    (!host.is_empty() && host.chars().all(plain) && port.parse::<u16>().is_ok()).then_some(authority)
}

/// Whether `image` is one of Docker's official images, which have no owner in their name.
fn is_official(image: &str) -> bool {
    image.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && image
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '@'))
}

/// The limits a rule set has, or is asked to have. `None` where it sets none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    /// The most files a change may touch.
    pub max_changed_files: Option<u64>,
    /// The most a run may spend, in cents.
    pub budget_cents: Option<u64>,
    /// How many people must approve every change.
    pub approvals: Option<u64>,
}

/// The limits of a rule set that has `now` once `asked` is added, if no limit gets looser.
/// `approvers` is how many people can approve a change.
pub fn tighten(now: &Limits, asked: &Limits, approvers: u64) -> Result<Limits, Refusal> {
    let lower = |now: Option<u64>, asked: Option<u64>, rule| match (now, asked) {
        (Some(now), Some(asked)) if asked > now => Err(Refusal::Loosens { rule }),
        (now, asked) => Ok(asked.or(now)),
    };
    let approvals = match (now.approvals, asked.approvals) {
        // A change needs one approval when no rule says.
        (now, Some(asked)) if asked < now.unwrap_or(1) => {
            return Err(Refusal::Loosens {
                rule: "how many approvals a change needs",
            });
        }
        (now, Some(asked)) if asked > approvers && Some(asked) != now => {
            return Err(Refusal::NobodyToApprove { approvers });
        }
        (now, asked) => asked.or(now),
    };
    Ok(Limits {
        max_changed_files: lower(
            now.max_changed_files,
            asked.max_changed_files,
            "how many files a change may touch",
        )?,
        budget_cents: lower(now.budget_cents, asked.budget_cents, "what a run may spend")?,
        approvals,
    })
}

/// How a kind of secret starts, the fewest characters that follow, and what it is.
const MARKS: [(&str, usize, &str); 31] = [
    ("github_pat_", 16, "a GitHub token"),
    ("ghp_", 16, "a GitHub token"),
    ("gho_", 16, "a GitHub token"),
    ("ghu_", 16, "a GitHub token"),
    ("ghs_", 16, "a GitHub token"),
    ("ghr_", 16, "a GitHub token"),
    ("glpat-", 12, "a GitLab token"),
    ("ATATT", 16, "an Atlassian token"),
    ("ATCTT", 16, "a Bitbucket token"),
    ("ATBB", 16, "a Bitbucket token"),
    ("lin_api_", 16, "a Linear key"),
    ("sntrys_", 16, "a Sentry token"),
    ("sntryu_", 16, "a Sentry token"),
    ("sk-", 16, "an API key"),
    ("sk_live_", 12, "an API key"),
    ("AIza", 24, "a Google API key"),
    ("AKIA", 12, "an AWS key"),
    ("ASIA", 12, "an AWS key"),
    ("xoxb-", 10, "a Slack token"),
    ("xoxa-", 10, "a Slack token"),
    ("xoxp-", 10, "a Slack token"),
    ("xapp-", 10, "a Slack token"),
    ("npm_", 24, "an npm token"),
    ("dckr_pat_", 12, "a Docker token"),
    ("hf_", 20, "a Hugging Face token"),
    ("e2b_", 16, "an E2B key"),
    ("tgw_", 16, "a Tollgate token"),
    ("tgk_", 16, "a Tollgate token"),
    ("eyJ", 40, "a sign-in token"),
    ("hooks.slack.com/services/", 8, "a Slack webhook"),
    ("webhook.office.com/", 16, "a Teams webhook"),
];

/// What kind of secret `text` holds, if it seems to hold one. It can only know a secret
/// by its shape, so a password that looks like a word passes.
pub fn secret_in(text: &str) -> Option<&'static str> {
    secrets(text).first().map(|(_, kind)| *kind)
}

/// `text` with everything that looks like a secret replaced by `[hidden]`.
pub fn without_secrets(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (range, _) in secrets(text) {
        if range.start < at {
            at = at.max(range.end);
            continue;
        }
        out.push_str(&text[at..range.start]);
        out.push_str("[hidden]");
        at = range.end;
    }
    out.push_str(&text[at..]);
    out
}

/// `text`, which someone else wrote, to stand beside what Tollgate says: each line behind a
/// bar, so none can pass for the end of it, what it hides shown by its code point, and
/// anything like a secret taken out. At most `most` characters of it, with a last line that
/// says how many are left out.
pub fn quoted(text: &str, most: usize) -> String {
    let text = without_secrets(text);
    let mut out = String::from("| ");
    let mut chars = text.trim_end_matches('\n').chars().peekable();
    let mut left = most;
    while left > 0
        && let Some(c) = chars.next()
    {
        left -= 1;
        match c {
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' => out.push_str("\n| "),
            '\t' => out.push(c),
            _ if c.is_control() || is_invisible(c) || matches!(c as u32, 0x2028 | 0x2029 | 0xE0000..=0xE007F) => {
                out.push_str(&format!("<U+{:04X}>", c as u32));
            }
            _ => out.push(c),
        }
    }
    let more = chars.count();
    if more > 0 {
        out.push_str(&format!("\n({more} more characters aren't shown)"));
    }
    out
}

/// Where `text` seems to hold a secret, in order.
fn secrets(text: &str) -> Vec<(Range<usize>, &'static str)> {
    let mut found = Vec::new();
    for (mark, least, kind) in MARKS {
        for (at, _) in text.match_indices(mark) {
            let inside_a_word = text[..at]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric());
            let length = text[at + mark.len()..]
                .find(|c| !of_a_token(c))
                .unwrap_or(text.len() - at - mark.len());
            if !inside_a_word && length >= least {
                found.push((at..at + mark.len() + length, kind));
            }
        }
    }
    for (at, _) in text.match_indices("-----BEGIN ") {
        if text[at..]
            .lines()
            .next()
            .is_some_and(|line| line.contains("PRIVATE KEY"))
        {
            let end = text[at..]
                .find("-----END ")
                .and_then(|end| text[at + end + 9..].find("-----").map(|more| at + end + 9 + more + 5));
            found.push((at..end.unwrap_or(text.len()), "a private key"));
        }
    }
    let mut start = 0;
    for word in text.split_inclusive(|c: char| !c.is_ascii_alphanumeric()) {
        let end = start + word.len();
        let word = word.trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
        if looks_random(word) {
            found.push((start..start + word.len(), "a key or token"));
        }
        start = end;
    }
    for (at, _) in text.match_indices("://") {
        let rest = &text[at + 3..];
        let authority = &rest[..rest.find(|c: char| c.is_whitespace() || c == '/').unwrap_or(rest.len())];
        if let Some((user, _)) = authority.rsplit_once('@')
            && user.split_once(':').is_some_and(|(_, password)| !password.is_empty())
        {
            found.push((at + 3..at + 3 + user.len(), "a password in an address"));
        }
    }
    found.sort_by_key(|(range, _)| (range.start, std::cmp::Reverse(range.end)));
    found
}

fn of_a_token(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | '+' | '=')
}

/// Whether an unbroken word looks drawn at random: long, with letters and digits mixed. A
/// commit or a digest is long too, but written in lowercase hex at a length of its own.
fn looks_random(word: &str) -> bool {
    let count = |kind: fn(&char) -> bool| word.chars().filter(kind).count();
    let (lower, upper) = (count(char::is_ascii_lowercase), count(char::is_ascii_uppercase));
    let digits = count(char::is_ascii_digit);
    let hex = word.chars().all(|c| c.is_ascii_digit() || matches!(c, 'a'..='f'));
    match word.len() {
        // The length of an API key at several services, Datadog's among them.
        32 if hex => digits > 0 && lower > 0,
        24.. if lower > 0 && upper > 0 => digits >= 3,
        36.. if !hex => digits >= 5,
        _ => false,
    }
}
