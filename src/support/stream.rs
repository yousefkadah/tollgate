//! What Claude Code says while it works with nobody beside it: one JSON message in a line, as
//! `--output-format=stream-json` prints them. They name each file it reads or changes, say how
//! much of its person's plan is used, and at the end how it went.
//!
//! It is there to be watched, and to tell someone why it stopped. It is no evidence: what an
//! agent changed is read from its files.
//!
//! Checked December 2026 with Claude Code 2.1.358 and against
//! <https://code.claude.com/docs/en/agent-sdk/typescript>.

use std::collections::{BTreeSet, VecDeque};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tollgate_core::own_computer::{PlanUse, Window};

/// How many of the last steps are kept.
const STEPS: usize = 8;

/// The most kept of what it looks for, and of its words while it works, in characters.
const LONGEST_NAME: usize = 200;
const LONGEST_WORDS: usize = 600;

/// The longest line read. A tool's answer may hold a whole file.
const LONGEST_LINE: u64 = 32 * 1024 * 1024;

/// What Claude Code does with a file, or looks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Does {
    Reads,
    Searches,
    Changes,
    Writes,
}

/// One thing Claude Code did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub does: Does,
    /// The file, as a path in the folder it works in, or what it looks for.
    pub what: String,
}

/// What keeps Claude Code from working at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// Nobody is signed in to it.
    SignedOut,
    /// Its person's plan has nothing left for now.
    NothingLeft,
}

/// How it ended, as it says itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct End {
    /// Its last answer, or what went wrong.
    pub says: String,
    pub went_wrong: bool,
}

/// What was heard of one Claude Code so far.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Heard {
    /// The folder it works in, by each of its names.
    folder: Vec<PathBuf>,
    /// The last steps, the newest last.
    pub steps: VecDeque<Step>,
    pub read: BTreeSet<String>,
    pub changed: BTreeSet<String>,
    /// Its last words between two steps.
    pub says: Option<String>,
    /// Its person's plan, as it was last told.
    pub limits: Vec<PlanUse>,
    pub trouble: Option<Trouble>,
    pub end: Option<End>,
}

impl Heard {
    /// Nothing yet of a Claude Code that works in `folder`.
    pub fn nothing(folder: &Path) -> Heard {
        let mut names = vec![folder.to_path_buf()];
        names.extend(folder.canonicalize().ok().filter(|name| name != folder));
        Heard {
            folder: names,
            ..Heard::default()
        }
    }

    /// Takes one line in, at `now` in seconds since the epoch. What it can't read it leaves out.
    pub fn hear(&mut self, line: &[u8], now: u64) {
        let Ok(message) = serde_json::from_slice::<Value>(line) else {
            return;
        };
        match message["type"].as_str() {
            Some("assistant") => self.hear_claude(&message),
            Some("rate_limit_event") => self.hear_limits(&message["rate_limit_info"], now),
            Some("result") => {
                // Any other ending than `success` has no words, and is one that went wrong.
                let went_wrong = message["is_error"] == true || message["subtype"] != "success";
                let says = words(&message["result"]).unwrap_or_default();
                if went_wrong && self.trouble.is_none() {
                    self.trouble = trouble_in(&says);
                }
                self.end = Some(End { says, went_wrong });
            }
            _ => {}
        }
    }

    fn hear_claude(&mut self, message: &Value) {
        match message["error"].as_str() {
            Some("authentication_failed" | "oauth_org_not_allowed") => self.trouble = Some(Trouble::SignedOut),
            Some("rate_limit" | "billing_error") => self.trouble = Some(Trouble::NothingLeft),
            _ => {}
        }
        for part in message["message"]["content"].as_array().into_iter().flatten() {
            match part["type"].as_str() {
                Some("tool_use") => self.hear_step(part),
                Some("text") => {
                    if let Some(words) = words(&part["text"]) {
                        self.says = Some(words.chars().take(LONGEST_WORDS).collect());
                    }
                }
                _ => {}
            }
        }
    }

    fn hear_step(&mut self, tool: &Value) {
        let (does, what) = match tool["name"].as_str() {
            Some("Read") => (Does::Reads, &tool["input"]["file_path"]),
            Some("Edit") => (Does::Changes, &tool["input"]["file_path"]),
            Some("Write") => (Does::Writes, &tool["input"]["file_path"]),
            Some("Glob" | "Grep") => (Does::Searches, &tool["input"]["pattern"]),
            _ => return,
        };
        let Some(what) = words(what) else { return };
        let what = match does {
            Does::Searches => what,
            _ => self.inside(&what),
        };
        let what: String = what.chars().take(LONGEST_NAME).collect();
        match does {
            Does::Reads => drop(self.read.insert(what.clone())),
            Does::Changes | Does::Writes => drop(self.changed.insert(what.clone())),
            Does::Searches => {}
        }
        if self.steps.len() == STEPS {
            self.steps.pop_front();
        }
        self.steps.push_back(Step { does, what });
    }

    /// `path` as it is named in the folder. One outside it, which Claude Code is refused, stays
    /// as it is.
    fn inside(&self, path: &str) -> String {
        let inside = self
            .folder
            .iter()
            .find_map(|folder| Path::new(path).strip_prefix(folder).ok());
        inside.map_or_else(|| path.to_string(), |inside| inside.display().to_string())
    }

    fn hear_limits(&mut self, told: &Value, now: u64) {
        if told["status"] == "rejected" {
            self.trouble = Some(Trouble::NothingLeft);
        }
        for window in Window::ALL {
            let limit = &told["unifiedWindows"][window.field()];
            // An older one tells only of the limit that is nearest.
            let limit = match limit.is_null() && told["rateLimitType"] == window.field() {
                true => told,
                false => limit,
            };
            let (Some(used), Some(resets_at)) = (limit["utilization"].as_f64(), limit["resetsAt"].as_u64()) else {
                continue;
            };
            // A share of 1. As a percentage it is a hair more or less than it should be.
            let percent = (used * 10_000.0).round() / 100.0;
            if let Some(used) = PlanUse::reported(window, percent, resets_at, now) {
                self.limits.retain(|one| one.window() != window);
                self.limits.push(used);
            }
        }
    }

    /// The last thing it said, at its end or before.
    pub fn last_words(&self) -> Option<String> {
        let end = self.end.as_ref().map(|end| end.says.clone());
        end.filter(|says| !says.is_empty()).or_else(|| self.says.clone())
    }
}

/// The words in `value`, if there are any. Postgres keeps no text with a zero character in it.
fn words(value: &Value) -> Option<String> {
    let words = value.as_str()?.replace('\0', "");
    let words = words.trim();
    (!words.is_empty()).then(|| words.to_string())
}

/// What keeps it from working, in its own words for people.
fn trouble_in(says: &str) -> Option<Trouble> {
    if says.contains("/login") {
        return Some(Trouble::SignedOut);
    }
    let limit = says.starts_with("You've hit your") || says.contains("limit reached");
    limit.then_some(Trouble::NothingLeft)
}

/// Listens to a Claude Code while it works, on a thread of its own.
pub struct Listener {
    heard: Arc<Mutex<Heard>>,
    listens: JoinHandle<()>,
}

impl Listener {
    /// Listens to what `says` prints about its work in `folder`, where the files `changed` are
    /// changed already.
    pub fn to(says: impl Read + Send + 'static, folder: &Path, changed: BTreeSet<String>) -> Listener {
        let heard = Arc::new(Mutex::new(Heard {
            changed,
            ..Heard::nothing(folder)
        }));
        let told = Arc::clone(&heard);
        let listens = thread::spawn(move || {
            let mut says = BufReader::new(says);
            let mut line = Vec::new();
            loop {
                line.clear();
                match says.by_ref().take(LONGEST_LINE).read_until(b'\n', &mut line) {
                    Ok(0) | Err(_) => return,
                    Ok(_) => lock(&told).hear(&line, now()),
                }
            }
        });
        Listener { heard, listens }
    }

    /// What was heard so far.
    pub fn so_far(&self) -> Heard {
        lock(&self.heard).clone()
    }

    /// Everything there was to hear, once whoever it listens to has ended. A program it started
    /// may still hold its output, and nobody waits for that.
    pub fn everything(self) -> Heard {
        let began = Instant::now();
        while !self.listens.is_finished() && began.elapsed() < Duration::from_secs(2) {
            thread::sleep(Duration::from_millis(10));
        }
        self.so_far()
    }
}

fn lock(heard: &Mutex<Heard>) -> MutexGuard<'_, Heard> {
    heard.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The thread that listens is outside the application, whose clock it can't ask.
fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_798_400_000;

    fn heard(lines: &[&str]) -> Heard {
        let mut heard = Heard::nothing(Path::new("/work/shop"));
        for line in lines {
            heard.hear(line.as_bytes(), NOW);
        }
        heard
    }

    /// Lines of a real Claude Code 2.1.358, shortened.
    const WORK: [&str; 9] = [
        r#"{"type":"system","subtype":"init","cwd":"/work/shop","tools":["Edit","Glob","Grep","Read","Write"],"model":"claude-opus-5-6","apiKeySource":"none"}"#,
        r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"toolu_1","name":"Glob","input":{"pattern":"**/*"}}]},"parent_tool_use_id":null}"#,
        r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"src/total.sh","tool_use_id":"toolu_1"}]}}"#,
        r#"{"type":"assistant","message":{"content":[{"type":"text","text":"I'll read the script."},{"type":"tool_use","name":"Read","input":{"file_path":"/work/shop/src/total.sh"}}]}}"#,
        r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","resetsAt":1798578000,"rateLimitType":"seven_day","unifiedWindows":{"seven_day":{"utilization":0.55,"resetsAt":1798578000,"status":"allowed"}}}}"#,
        r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Edit","input":{"replace_all":false,"file_path":"/work/shop/src/total.sh","old_string":"a","new_string":"b"}}]}}"#,
        r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","input":{"file_path":"/work/outside.txt"}}]}}"#,
        r#"{"type":"system","subtype":"permission_denied","tool_name":"Read","decision_reason":"--restricted: path outside the working directory"}"#,
        r#"{"type":"result","subtype":"success","is_error":false,"result":"`src/total.sh` now prints the sum."}"#,
    ];

    #[test]
    fn it_tells_what_claude_code_does() {
        let working = heard(&WORK[..4]);
        assert_eq!(working.says.as_deref(), Some("I'll read the script."));
        assert_eq!(working.end, None);

        let done = heard(&WORK);
        let step = |does, what: &str| Step {
            does,
            what: what.into(),
        };
        assert_eq!(
            Vec::from(done.steps.clone()),
            [
                step(Does::Searches, "**/*"),
                step(Does::Reads, "src/total.sh"),
                step(Does::Changes, "src/total.sh"),
                step(Does::Reads, "/work/outside.txt"),
            ]
        );
        assert_eq!(Vec::from_iter(&done.changed), ["src/total.sh"]);
        assert_eq!(done.read.len(), 2);
        assert_eq!(done.last_words().as_deref(), Some("`src/total.sh` now prints the sum."));
        assert!(!done.end.unwrap().went_wrong);
        assert_eq!(done.trouble, None);
    }

    #[test]
    fn it_tells_how_much_of_the_plan_is_used() {
        let used = |heard: &Heard| -> Vec<(Window, u8)> {
            heard
                .limits
                .iter()
                .map(|used| (used.window(), used.percent()))
                .collect()
        };
        // 0.55 * 100 is a hair more than 55, and a limit is rounded up.
        assert_eq!(used(&heard(&WORK)), [(Window::Week, 55)]);

        let both = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","unifiedWindows":{"five_hour":{"utilization":0.071,"resetsAt":1798410000},"seven_day":{"utilization":0.58,"resetsAt":1798578000}}}}"#;
        let after = heard(&[WORK[4], both]);
        assert_eq!(used(&after), [(Window::FiveHours, 8), (Window::Week, 58)]);
        assert_eq!(after.trouble, None);

        let old = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","rateLimitType":"five_hour","utilization":0.9,"resetsAt":1798410000}}"#;
        assert_eq!(used(&heard(&[old])), [(Window::FiveHours, 90)]);
    }

    #[test]
    fn it_tells_what_keeps_claude_code_from_working() {
        let ended =
            |says: &str| format!(r#"{{"type":"result","subtype":"success","is_error":true,"result":"{says}"}}"#);
        for (says, trouble) in [
            ("Not logged in · Please run /login", Some(Trouble::SignedOut)),
            ("Login expired · Please run /login", Some(Trouble::SignedOut)),
            (
                "You've hit your session limit · resets 3:45pm",
                Some(Trouble::NothingLeft),
            ),
            (
                "You've hit your weekly limit · resets Mon 12:00am",
                Some(Trouble::NothingLeft),
            ),
            ("API Error: 500 Internal server error", None),
        ] {
            let heard = heard(&[&ended(says)]);
            assert_eq!(heard.trouble, trouble, "{says}");
            assert_eq!(heard.last_words().as_deref(), Some(says));
            assert!(heard.end.unwrap().went_wrong);
        }
        // It also says so where a program reads it.
        for (error, trouble) in [
            ("authentication_failed", Trouble::SignedOut),
            ("rate_limit", Trouble::NothingLeft),
        ] {
            let line = format!(r#"{{"type":"assistant","error":"{error}","message":{{"content":[]}}}}"#);
            assert_eq!(heard(&[&line]).trouble, Some(trouble));
        }
        let rejected = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1798410000}}"#;
        assert_eq!(heard(&[rejected]).trouble, Some(Trouble::NothingLeft));
        // What it was asked to do may speak of a limit or of signing in.
        let done = ended("The page says /login and limit reached now.").replace("true", "false");
        assert_eq!(heard(&[&done]).trouble, None);
        // An error in the middle of its work has no words.
        let broken = heard(&[r#"{"type":"result","subtype":"error_during_execution","is_error":true}"#]);
        assert!(broken.end.as_ref().unwrap().went_wrong);
        assert_eq!(broken.last_words(), None);
    }

    #[test]
    fn what_nobody_can_read_is_left_out() {
        let heard = heard(&[
            "",
            "Warning: something",
            "{",
            "null",
            "[1,2]",
            r#"{"type":"assistant"}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read"},{"type":"tool_use","name":"Read","input":{"file_path":7}},{"type":"tool_use","name":"Bash","input":{"command":"ls"}}]}}"#,
            r#"{"type":"rate_limit_event","rate_limit_info":{"unifiedWindows":{"seven_day":{"utilization":"0.5","resetsAt":1}}}}"#,
        ]);
        assert_eq!(heard, Heard::nothing(Path::new("/work/shop")));
    }

    // Postgres refuses it in a text, and with it everything that is kept beside it.
    #[test]
    fn no_zero_character_gets_through() {
        let heard = heard(&[
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Half\u0000 way."},{"type":"tool_use","name":"Read","input":{"file_path":"/work/shop/a\u0000b"}}]}}"#,
            r#"{"type":"result","subtype":"success","is_error":false,"result":"\u0000Done."}"#,
        ]);
        assert_eq!(heard.says.as_deref(), Some("Half way."));
        assert_eq!(heard.steps[0].what, "ab");
        assert_eq!(heard.last_words().as_deref(), Some("Done."));
    }

    #[test]
    fn only_the_last_steps_are_kept() {
        let mut heard = Heard::nothing(Path::new("/work/shop"));
        for file in 0..20 {
            let line = format!(
                r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","name":"Read","input":{{"file_path":"/work/shop/{file}"}}}}]}}}}"#
            );
            heard.hear(line.as_bytes(), NOW);
        }
        assert_eq!(heard.steps.len(), STEPS);
        assert_eq!(heard.steps.back().unwrap().what, "19");
        assert_eq!(heard.read.len(), 20);
    }

    #[test]
    fn it_listens_until_the_end() {
        let before = BTreeSet::from(["README.md".to_string()]);
        let listener = Listener::to(std::io::Cursor::new(WORK.join("\n")), Path::new("/work/shop"), before);
        let everything = listener.everything();
        assert_eq!(everything.steps.len(), 4);
        assert!(everything.end.is_some());
    }
}
