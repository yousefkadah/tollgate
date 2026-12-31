//! What a run that only analyzed found, point by point, so that a person can have another run
//! do something about some of it.
//!
//! A report is what an agent said about code that anyone may have written. It starts nothing
//! by itself: a person picks points, reads the task that comes of them and starts an ordinary
//! run, under the same rules, checks and approval as any other.

use laravel::db::{Builder, Json};
use laravel::model::update;
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Value, json};
use tollgate_core::ticket;

use crate::actions::{journal, own_computer, studies};
use crate::models::{AgentRun, AgentRunPolicy, Project, ProjectPolicy, RunMode, RunStatus, Study, User};

/// A point of a report. Its number is its place in the report, whatever the report calls it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Point {
    pub number: u32,
    pub title: String,
}

/// A stretch of a report: a point, or the words between points.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Passage {
    pub text: String,
    pub point: Option<Point>,
}

/// How a report sets its points apart: by numbered titles, by numbered lines in bold, or as a
/// numbered list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    Title(usize),
    Bold,
    List,
}

/// The most of a title that is shown and that names a run.
const LONGEST_TITLE: usize = 140;

/// The mark, number and title of a line that may begin a point.
fn marked(line: &str) -> Option<(Mark, u32, String)> {
    let (level, rest) = title_level(line).unwrap_or((0, line));
    let (bold, rest) = match rest.strip_prefix("**") {
        Some(rest) => (true, rest),
        None => (false, rest),
    };
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if !(1..=3).contains(&digits) {
        return None;
    }
    let number = rest[..digits].parse().ok()?;
    let rest = rest[digits..].strip_prefix(['.', ')', ':'])?;
    // The bold may end with the number, or go on over the title.
    let (bold_title, rest) = match rest.strip_prefix("**") {
        Some(rest) if bold => (false, rest),
        _ => (bold, rest),
    };
    let rest = rest.strip_prefix(char::is_whitespace)?.trim();
    let title = match rest.strip_prefix("**").or(bold_title.then_some(rest)) {
        Some(strong) => strong.split("**").next().unwrap_or(strong),
        None => rest,
    };
    let title = plain(title);
    if title.is_empty() {
        return None;
    }
    let mark = match (level, bold) {
        (1.., _) => Mark::Title(level),
        (0, true) => Mark::Bold,
        (0, false) => Mark::List,
    };
    Some((mark, number, title))
}

/// How deep a title is, and its words.
fn title_level(line: &str) -> Option<(usize, &str)> {
    let level = line.bytes().take_while(|byte| *byte == b'#').count();
    let words = line[level..].strip_prefix(' ')?;
    (1..=6).contains(&level).then_some((level, words.trim_start()))
}

/// A title without its signs and without what a reader wouldn't see.
fn plain(title: &str) -> String {
    let title = ticket::inspect(&title.replace("**", "").replace('`', "")).visible;
    let title = title.trim().trim_end_matches([':', '.']);
    match title.char_indices().nth(LONGEST_TITLE) {
        Some((end, _)) => format!("{}…", title[..end].trim_end()),
        None => title.to_string(),
    }
}

fn is_line(line: &str) -> bool {
    let line = line.trim();
    line.len() >= 3 && ["-", "*", "_"].iter().any(|sign| line.replace(sign, "").is_empty())
}

/// Whether each line stands outside longer code.
fn outside_code(lines: &[&str]) -> Vec<bool> {
    let mut code = false;
    lines
        .iter()
        .map(|line| {
            let fence = line.trim_start().starts_with("```");
            code ^= fence;
            !code && !fence
        })
        .collect()
}

/// The mark this report uses for its points: the one it uses most, and the finer one of two.
/// A numbered list may be steps inside a point, so it counts only where there is nothing else.
fn mark_of(lines: &[&str], read: &[bool]) -> Option<Mark> {
    let marks: Vec<Mark> = lines
        .iter()
        .zip(read)
        .filter(|(_, read)| **read)
        .filter_map(|(line, _)| marked(line))
        .map(|(mark, ..)| mark)
        .collect();
    let count = |mark: Mark| marks.iter().filter(|other| **other == mark).count();
    (1..=6)
        .map(Mark::Title)
        .chain([Mark::Bold])
        .filter(|mark| count(*mark) > 0)
        .max_by_key(|mark| count(*mark))
        .or((count(Mark::List) > 0).then_some(Mark::List))
}

/// Takes a report apart into its points and the words between them.
pub fn passages(report: &str) -> Vec<Passage> {
    let lines: Vec<&str> = report.lines().collect();
    let read = outside_code(&lines);
    let points = mark_of(&lines, &read);

    let mut passages: Vec<Passage> = Vec::new();
    let mut open = Passage {
        text: String::new(),
        point: None,
    };
    let (mut number, mut last, mut new_section) = (0, 0, true);
    for (index, line) in lines.iter().enumerate() {
        let title = title_level(line).filter(|_| read[index]).map(|(level, _)| level);
        let begins = marked(line).filter(|(mark, listed, _)| {
            // Steps in a point start at 1 again, without a title above them.
            let follows = *listed == last + 1 || (*listed == 1 && new_section);
            read[index] && Some(*mark) == points && (*mark != Mark::List || follows)
        });
        let ends = read[index]
            && open.point.is_some()
            && match points {
                Some(Mark::Title(level)) => title.is_some_and(|other| other <= level),
                Some(Mark::List) => {
                    let apart = index > 0 && lines[index - 1].trim().is_empty();
                    title.is_some() || (apart && line.starts_with(|sign: char| !sign.is_whitespace()))
                }
                _ => title.is_some(),
            };
        let apart = read[index] && is_line(line);
        if begins.is_some() || ends || apart {
            let closed = Passage {
                text: String::new(),
                point: None,
            };
            passages.push(std::mem::replace(&mut open, closed));
        }
        if let Some((_, listed, title)) = begins {
            number += 1;
            (last, new_section) = (listed, false);
            open.point = Some(Point { number, title });
        } else if title.is_some() {
            new_section = true;
        }
        if !apart {
            open.text.push_str(line);
            open.text.push('\n');
        }
    }
    passages.push(open);
    for passage in &mut passages {
        passage.text = passage.text.trim_matches('\n').trim_end().to_string();
    }
    passages.retain(|passage| !passage.text.is_empty());
    passages
}

/// What `run` found, if it is a finished report. A study has a page of its own for what it
/// found.
async fn found_by(run: &AgentRun) -> laravel::Result<Option<&str>> {
    let ready = run.mode == RunMode::Analyze && run.status == RunStatus::Completed && !run.is_part();
    match run
        .findings
        .as_deref()
        .filter(|found| ready && !found.trim().is_empty())
    {
        Some(found) if studies::done_by(run).await?.is_none() => Ok(Some(found)),
        _ => Ok(None),
    }
}

/// The latest of `runs` that ended in such a report.
pub async fn latest(runs: Builder<AgentRun>) -> laravel::Result<Option<AgentRun>> {
    let studied = Study::query()
        .filter(Study::agent_run_id.is_not_null())
        .select_column(Study::agent_run_id);
    let reported = AgentRun::mode.eq(RunMode::Analyze)
        & AgentRun::status.eq(RunStatus::Completed)
        & AgentRun::team_run_id.is_null()
        & AgentRun::findings.is_not_null()
        & AgentRun::id.is_not_in(studied);
    runs.filter(reported).latest(AgentRun::id).first().await
}

/// The report on its run's page: its points, which of them have a run, and whether `user` may
/// start one.
pub async fn shown(run: &AgentRun, user: &User) -> laravel::Result<Option<Value>> {
    let Some(found) = found_by(run).await? else {
        return Ok(None);
    };
    let project = Project::find_or_fail(run.project_id).await?;
    let runs = fixes(run).await?;
    let left_alone = own_computer::left_alone_among(&runs).await?;
    let fixes: Vec<Value> = runs
        .iter()
        .map(|run| json!({ "id": run.id, "status": run.status, "points": run.report_points }))
        .collect();
    Ok(Some(json!({
        "passages": passages(found),
        "fixes": fixes,
        "left_alone": left_alone,
        "may_start": user.can(ProjectPolicy::start_run, &project).await?,
    })))
}

/// The runs that were started from `run`'s report, each change at its latest attempt.
pub async fn fixes(run: &AgentRun) -> laravel::Result<Vec<AgentRun>> {
    let next = AgentRun::query()
        .filter(AgentRun::previous_run_id.is_not_null())
        .select_column(AgentRun::previous_run_id);
    let anew = AgentRun::query()
        .filter(AgentRun::tries_again_run_id.is_not_null())
        .select_column(AgentRun::tries_again_run_id);
    AgentRun::whole()
        .filter(AgentRun::report_run_id.eq(run.id) & AgentRun::id.is_not_in(next) & AgentRun::id.is_not_in(anew))
        .order_by(AgentRun::id.asc())
        .get()
        .await
}

/// The points of a report another run is asked to do something about.
pub struct Picked {
    pub run: AgentRun,
    /// By number. Empty for the report as a whole.
    pub points: Vec<u32>,
    found: Vec<Passage>,
}

/// What `user` picked from the report of run `id` for a run on `project_id`. `points` are the
/// numbers with commas between them, and none are the whole report.
pub async fn picked(id: u64, points: Option<&str>, project_id: u64, user: &User) -> laravel::Result<Option<Picked>> {
    let Some(run) = AgentRun::find(id).await? else {
        return Ok(None);
    };
    if run.project_id != project_id || !user.can(AgentRunPolicy::view, &run).await? {
        return Ok(None);
    }
    let Some(text) = found_by(&run).await? else {
        return Ok(None);
    };
    let asked = points.map(str::trim).filter(|points| !points.is_empty());
    let (points, found) = match asked {
        None => {
            let whole = Passage {
                text: text.trim().to_string(),
                point: None,
            };
            (Vec::new(), vec![whole])
        }
        Some(points) => {
            let asked: Vec<u32> = points
                .split(',')
                .filter_map(|number| number.trim().parse().ok())
                .collect();
            let is_asked = |passage: &Passage| passage.point.as_ref().is_some_and(|p| asked.contains(&p.number));
            let found: Vec<Passage> = passages(text).into_iter().filter(is_asked).collect();
            let numbers = found.iter().filter_map(|passage| passage.point.as_ref());
            (numbers.map(|point| point.number).collect(), found)
        }
    };
    if found.is_empty() {
        return Ok(None);
    }
    Ok(Some(Picked { run, points, found }))
}

impl Picked {
    /// What the task is written from, without anything a reader wouldn't see. That is shown
    /// beside it.
    pub fn told(&self) -> Value {
        let mut hidden = Vec::new();
        let mut read = |text: &str| {
            let inspected = ticket::inspect(text);
            hidden.extend(inspected.hidden.iter().map(|hidden| hidden.describe()));
            inspected.visible.trim().to_string()
        };
        let mut points = Vec::new();
        let mut whole = None;
        for passage in &self.found {
            let text = read(&passage.text);
            match &passage.point {
                Some(point) => points.push(json!({ "number": point.number, "title": point.title, "text": text })),
                None => whole = Some(text),
            }
        }
        json!({
            "run": self.run.id,
            "commit": self.run.base_commit,
            "points": points,
            "text": whole,
            "hidden": hidden,
        })
    }

    /// Notes that `run` was started for these points.
    pub async fn started(self, run: &mut AgentRun) -> laravel::Result<()> {
        link(run, self.run.id, self.points).await
    }
}

/// Notes that `run`, which tries the task of `earlier` again, is about the same points.
pub async fn carried_over(earlier: &AgentRun, run: &mut AgentRun) -> laravel::Result<()> {
    let points = earlier.report_points.as_ref().map(|points| points.0.clone());
    match (earlier.report_run_id, points) {
        (Some(report), Some(points)) => link(run, report, points).await,
        _ => Ok(()),
    }
}

async fn link(run: &mut AgentRun, report: u64, points: Vec<u32>) -> laravel::Result<()> {
    let said = json!({ "report_of_run": report, "points": points });
    update!(run {
        report_run_id: Some(report),
        report_points: Some(Json(points)),
    })
    .await?;
    journal::record(run, "run.from_report", said).await.map(drop)
}

/// The report `run` was started from, and the titles of its points.
pub async fn source_of(run: &AgentRun) -> laravel::Result<Option<Value>> {
    let (Some(id), Some(points)) = (run.report_run_id, &run.report_points) else {
        return Ok(None);
    };
    let found = AgentRun::find(id).await?.and_then(|report| report.findings);
    let titles: Vec<String> = passages(found.as_deref().unwrap_or_default())
        .into_iter()
        .filter_map(|passage| passage.point)
        .filter(|point| points.contains(&point.number))
        .map(|point| point.title)
        .collect();
    Ok(Some(json!({ "run": id, "titles": titles })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(report: &str) -> Vec<String> {
        let points = passages(report).into_iter().filter_map(|passage| passage.point);
        points.map(|point| point.title).collect()
    }

    fn text_of(report: &str, number: u32) -> String {
        let mut found = passages(report).into_iter();
        found
            .find(|passage| passage.point.as_ref().is_some_and(|point| point.number == number))
            .expect("the point")
            .text
    }

    #[test]
    fn numbered_lines_in_bold_are_points_and_titles_are_not() {
        let report = "# Page\n\nIntro.\n\n## Most serious\n\n**1. The form**\n\n- Fix it\n\n**2. The `menu`.** It is long.\n\n## Small\n\n**3. A word**\n\n## Checked\n\n1. The menu\n2. The footer";
        assert_eq!(titles(report), ["The form", "The menu", "A word"]);
        assert_eq!(text_of(report, 1), "**1. The form**\n\n- Fix it");
        assert_eq!(text_of(report, 3), "**3. A word**");
        let between: Vec<String> = passages(report)
            .into_iter()
            .filter(|passage| passage.point.is_none())
            .map(|passage| passage.text)
            .collect();
        assert_eq!(
            between,
            [
                "# Page\n\nIntro.\n\n## Most serious",
                "## Small",
                "## Checked\n\n1. The menu\n2. The footer"
            ]
        );
    }

    #[test]
    fn numbered_titles_hold_the_titles_below_them() {
        let report = "## Findings\n\n### 1. The form\n\n#### Fix\n\nSend it.\n\n### 2) **The menu**\n\nMove it.\n\n## Rest\n\nFine.";
        assert_eq!(titles(report), ["The form", "The menu"]);
        assert!(text_of(report, 1).ends_with("Send it."));
        assert!(text_of(report, 2).ends_with("Move it."));
    }

    #[test]
    fn a_numbered_list_counts_where_there_is_nothing_else() {
        let report = "Found:\n\n1. **The form** forgets.\n   1. Open it\n   2. Send it\n2. The menu\n\n   It is long.\n\nThe rest is fine.\n\n## Small\n\n1. A word";
        assert_eq!(titles(report), ["The form", "The menu", "A word"]);
        assert!(text_of(report, 1).contains("2. Send it"));
        assert!(text_of(report, 2).ends_with("It is long."), "{}", text_of(report, 2));
    }

    #[test]
    fn numbers_start_again_in_the_next_section() {
        let report = "## Links\n\n**1. One**\n\n**2. Two**\n\n## Texts\n\n**1. Three**";
        assert_eq!(titles(report), ["One", "Two", "Three"]);
        assert_eq!(text_of(report, 3), "**1. Three**");
    }

    #[test]
    fn code_and_plain_words_hold_no_points() {
        assert!(titles("It took 1.5 seconds.\n\n2024 was the year.").is_empty());
        assert!(titles("```\n1. not a point\n# 2. nor this\n```").is_empty());
        assert!(passages("").is_empty());
        let all = "**1. A**\n\n```\n**2. B**\n```\n\n---\n\nGoodbye.";
        assert_eq!(titles(all), ["A"]);
        assert!(!text_of(all, 1).contains("Goodbye"));
    }

    /// Nothing of a report may get lost on its page.
    #[test]
    fn every_line_is_still_there() {
        let report = "a\n\n**1. b**\nc\n```\n# d\n```\n## e\nf\n**2. g**\n   h";
        let shown: Vec<String> = passages(report).into_iter().map(|passage| passage.text).collect();
        let lines = |text: &str| -> Vec<String> {
            text.lines()
                .filter(|line| !line.trim().is_empty())
                .map(String::from)
                .collect()
        };
        assert_eq!(lines(&shown.join("\n")), lines(report));
    }
}
