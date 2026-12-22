//! What a delivered pull or merge request was answered with: the checks that failed on its
//! commit, and what people wrote about its code. Who wrote it is kept beside the text, and
//! the trust core decides what an agent may be told.
//!
//! Only comments on lines of code and the words of a review count. The conversation below a
//! request is people talking to each other.

use laravel::time::Timestamp;
use serde_json::Value;
use tollgate_core::automatic::Author;
use tollgate_core::request::{OWN, State};
use tollgate_core::verify::printed;

use super::super::marked::{gitlab_member, is_gitlab_bot};
use super::owner_and_name;
use crate::integrations::{Connection, DeliveryRecord, expect_success};
use crate::models::{Project, Provider};

const PAGE: &str = "100";
/// The most pages of reviews read, oldest first, which is the only order GitHub has.
const REVIEW_PAGES: usize = 10;
/// The most pages of checks read.
const CHECK_PAGES: usize = 5;
/// The most failed checks whose log is read.
const LOGS: usize = 5;
/// Azure DevOps's fixed ID for the policy that a build passes.
const BUILD_POLICY: &str = "0609b952-1397-4640-95ec-e00a01b2c241";

/// What a request was answered with.
#[derive(Clone, Debug, Default)]
pub struct Answers {
    /// Whether some checks haven't ended.
    pub running: bool,
    /// Every check reported on the commit, but Tollgate's own.
    pub checks: Vec<HostCheck>,
    /// Whether the host has more checks than were read.
    pub cut_short: bool,
    pub failed: Vec<FailedCheck>,
    pub comments: Vec<Comment>,
    /// Why the checks couldn't be read, if they couldn't.
    pub unread: Option<String>,
}

/// A check as the code host shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostCheck {
    pub name: String,
    pub state: State,
    pub url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailedCheck {
    pub name: String,
    pub url: Option<String>,
    /// Its summary or the end of its log, as plain text.
    pub said: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comment {
    /// Which comment it is on its host.
    pub id: String,
    pub by: String,
    pub author: Author,
    /// The file and line it is about.
    pub place: Option<String>,
    pub text: String,
    pub url: Option<String>,
    pub at: Option<Timestamp>,
}

/// Reads what `delivery` was answered with so far.
pub async fn read(connection: &Connection, project: &Project, delivery: &DeliveryRecord) -> laravel::Result<Answers> {
    let Some(number) = delivery.number.map(|number| number.to_string()) else {
        return Ok(Answers::default());
    };
    let mut answers = Box::pin(checks_of(connection, project, delivery, true)).await?;
    answers.comments = match connection.provider {
        Provider::Github => Box::pin(github_comments(connection, project, &number)).await,
        Provider::Gitlab => Box::pin(gitlab_comments(connection, project, delivery, &number)).await,
        Provider::AzureDevops => Box::pin(azure_comments(connection, project, delivery, &number)).await,
        Provider::Bitbucket => Box::pin(bitbucket_comments(connection, project, &number)).await,
        _ => Err(laravel::Error::msg("not a code host")),
    }?;
    Ok(answers)
}

/// Reads only the checks on `delivery`'s commit, without what the failed ones printed.
pub async fn checks(connection: &Connection, project: &Project, delivery: &DeliveryRecord) -> laravel::Result<Answers> {
    checks_of(connection, project, delivery, false).await
}

async fn checks_of(
    connection: &Connection,
    project: &Project,
    delivery: &DeliveryRecord,
    logs: bool,
) -> laravel::Result<Answers> {
    let mut answers = match connection.provider {
        Provider::Github => Box::pin(github_checks(connection, project, delivery, logs)).await,
        Provider::Gitlab => Box::pin(gitlab_checks(connection, project, delivery, logs)).await,
        Provider::AzureDevops => Box::pin(azure_checks(connection, project, delivery)).await,
        Provider::Bitbucket => Box::pin(bitbucket_checks(connection, project, delivery)).await,
        _ => Err(laravel::Error::msg("not a code host")),
    }?;
    // Tollgate's own status says what it approved, not what a check found.
    answers.failed.retain(|check| !check.name.eq_ignore_ascii_case(OWN));
    answers.checks.retain(|check| !check.name.eq_ignore_ascii_case(OWN));
    Ok(answers)
}

/// Whether `listed` fills a page, so there may be more.
fn full(listed: &Value) -> bool {
    items(listed).count() >= 100
}

fn items(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

fn link(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|url| url.starts_with("https://"))
        .map(String::from)
}

fn time(value: &Value) -> Option<Timestamp> {
    value.as_str().and_then(|at| at.parse().ok())
}

fn place(path: &Value, line: &Value) -> Option<String> {
    let path = path.as_str()?.trim_start_matches('/');
    Some(match line.as_u64() {
        Some(line) => format!("{path}:{line}"),
        None => path.to_string(),
    })
}

fn plain(said: &str) -> String {
    printed(said.as_bytes(), b"")
}

fn not_allowed(provider: Provider, status: u16, allow: &str) -> String {
    match status {
        401 | 403 | 404 => format!(
            "{} doesn't let Tollgate read this change's checks. {allow}",
            provider.label()
        ),
        status => format!(
            "{} didn't show this change's checks (HTTP {status}). Tollgate asks again.",
            provider.label()
        ),
    }
}

async fn github_checks(
    connection: &Connection,
    project: &Project,
    delivery: &DeliveryRecord,
    logs: bool,
) -> laravel::Result<Answers> {
    let (owner, repo) = owner_and_name(project)?;
    let provider = connection.provider;
    let names = [("owner", owner), ("repo", repo)];
    let at_commit = [names[0], names[1], ("sha", delivery.commit.as_str())];
    let mut answers = Answers::default();

    let mut checks: Vec<Value> = Vec::new();
    for page in 1..=CHECK_PAGES {
        let response = connection
            .api()
            .get("/repos/{owner}/{repo}/commits/{sha}/check-runs")
            .url_parameters(at_commit)
            .query([("per_page", PAGE), ("page", page.to_string().as_str())])
            .await?;
        if response.successful() {
            let listed: Value = response.json()?;
            checks.extend(items(&listed["check_runs"]).cloned());
            if !full(&listed["check_runs"]) {
                break;
            }
            answers.cut_short = page == CHECK_PAGES;
            continue;
        }
        // A fine-grained token can't be allowed to read checks, but it can read Actions.
        match actions_jobs(connection, names, &delivery.commit).await? {
            Some(jobs) => checks = jobs,
            None => {
                answers.unread = Some(not_allowed(
                    provider,
                    response.status().as_u16(),
                    "Allow its app to read Checks and Actions, or its token to read Actions, in GitHub's settings.",
                ));
            }
        }
        break;
    }
    for check in &checks {
        answers.checks.push(HostCheck {
            name: text(&check["name"]),
            state: match (check["status"].as_str(), check["conclusion"].as_str()) {
                (Some("completed"), Some("success")) => State::Passed,
                (Some("completed"), Some("failure" | "timed_out" | "startup_failure")) => State::Failed,
                (Some("completed"), _) => State::NoResult,
                _ => State::Running,
            },
            url: link(&check["html_url"]),
        });
        if check["status"] != "completed" {
            answers.running = true;
            continue;
        }
        if !matches!(check["conclusion"].as_str(), Some("failure" | "timed_out")) {
            continue;
        }
        let output = &check["output"];
        let mut said = [&output["title"], &output["summary"], &output["text"]]
            .into_iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("\n");
        // A job of GitHub Actions has the check's ID, and its log says what failed.
        let is_job = check["run_id"].is_u64() || check["app"]["slug"] == "github-actions";
        if logs
            && is_job
            && answers.failed.len() < LOGS
            && let Some(job) = check["id"].as_u64()
        {
            let log = connection
                .api()
                .get("/repos/{owner}/{repo}/actions/jobs/{job}/logs")
                .url_parameters([names[0], names[1], ("job", &job.to_string())])
                .await;
            if let Ok(log) = log
                && log.successful()
            {
                said = github_log(&String::from_utf8_lossy(log.bytes()));
            }
        }
        answers.failed.push(FailedCheck {
            name: text(&check["name"]),
            url: link(&check["html_url"]),
            said: plain(&said),
        });
    }

    // Services without checks of their own set statuses. One may stay pending for good, so
    // those are not waited for.
    let response = connection
        .api()
        .get("/repos/{owner}/{repo}/commits/{sha}/status")
        .url_parameters(at_commit)
        .query([("per_page", PAGE)])
        .await?;
    if response.successful() {
        let combined: Value = response.json()?;
        answers.cut_short |= full(&combined["statuses"]);
        for status in items(&combined["statuses"]) {
            answers.checks.push(HostCheck {
                name: text(&status["context"]),
                state: match status["state"].as_str() {
                    Some("success") => State::Passed,
                    Some("failure" | "error") => State::Failed,
                    _ => State::Running,
                },
                url: link(&status["target_url"]),
            });
            if matches!(status["state"].as_str(), Some("failure" | "error")) {
                answers.failed.push(FailedCheck {
                    name: text(&status["context"]),
                    url: link(&status["target_url"]),
                    said: plain(status["description"].as_str().unwrap_or_default()),
                });
            }
        }
    }

    Ok(answers)
}

async fn github_comments(connection: &Connection, project: &Project, number: &str) -> laravel::Result<Vec<Comment>> {
    let (owner, repo) = owner_and_name(project)?;
    let provider = connection.provider;
    let mut comments = Vec::new();
    let at_request = [("owner", owner), ("repo", repo), ("number", number)];
    let author = |written: &Value| {
        // A bot can copy anyone's text into a comment, so what it writes is from outside.
        match (written["user"]["type"].as_str(), written["author_association"].as_str()) {
            (Some("User"), Some("OWNER" | "MEMBER" | "COLLABORATOR")) => Author::Member,
            (Some(_), Some(_)) => Author::Outsider,
            _ => Author::Unknown,
        }
    };
    let response = connection
        .api()
        .get("/repos/{owner}/{repo}/pulls/{number}/comments")
        .url_parameters(at_request)
        .query([("per_page", PAGE), ("sort", "created"), ("direction", "desc")])
        .await?;
    let written: Value = expect_success(response, provider, "list the comments")?.json()?;
    for comment in items(&written) {
        let line = if comment["line"].is_u64() {
            &comment["line"]
        } else {
            &comment["original_line"]
        };
        comments.push(Comment {
            id: format!("comment-{}", comment["id"]),
            by: text(&comment["user"]["login"]),
            author: author(comment),
            place: place(&comment["path"], line),
            text: text(&comment["body"]),
            url: link(&comment["html_url"]),
            at: time(&comment["created_at"]),
        });
    }
    for page in 1..=REVIEW_PAGES {
        let response = connection
            .api()
            .get("/repos/{owner}/{repo}/pulls/{number}/reviews")
            .url_parameters(at_request)
            .query([("per_page", PAGE), ("page", page.to_string().as_str())])
            .await?;
        let reviews: Value = expect_success(response, provider, "list the reviews")?.json()?;
        for review in items(&reviews) {
            let asks = matches!(review["state"].as_str(), Some("CHANGES_REQUESTED" | "COMMENTED"));
            if asks && review["body"].as_str().is_some_and(|body| !body.trim().is_empty()) {
                comments.push(Comment {
                    id: format!("review-{}", review["id"]),
                    by: text(&review["user"]["login"]),
                    author: author(review),
                    place: None,
                    text: text(&review["body"]),
                    url: link(&review["html_url"]),
                    at: time(&review["submitted_at"]),
                });
            }
        }
        if items(&reviews).count() < 100 {
            break;
        }
    }
    Ok(comments)
}

/// The jobs GitHub Actions ran for `commit`, which have the shape of checks. `None` when they
/// can't be read either.
async fn actions_jobs(
    connection: &Connection,
    names: [(&str, &str); 2],
    commit: &str,
) -> laravel::Result<Option<Vec<Value>>> {
    let response = connection
        .api()
        .get("/repos/{owner}/{repo}/actions/runs")
        .url_parameters(names)
        .query([("head_sha", commit), ("per_page", PAGE)])
        .await?;
    if !response.successful() {
        return Ok(None);
    }
    let runs: Value = response.json()?;
    let mut jobs = Vec::new();
    for run in items(&runs["workflow_runs"]) {
        let response = connection
            .api()
            .get("/repos/{owner}/{repo}/actions/runs/{run}/jobs")
            .url_parameters([names[0], names[1], ("run", &run["id"].to_string())])
            .query([("per_page", PAGE)])
            .await?;
        if !response.successful() {
            return Ok(None);
        }
        let listed: Value = response.json()?;
        jobs.extend(items(&listed["jobs"]).cloned());
    }
    Ok(Some(jobs))
}

/// A job's log up to its last error, since cleaning up comes after, without the time each
/// line starts with.
fn github_log(log: &str) -> String {
    let lines: Vec<&str> = log
        .lines()
        .map(|line| match line.split_once("Z ") {
            Some((time, rest)) if time.len() < 32 && time.starts_with(|c: char| c.is_ascii_digit()) => rest,
            _ => line,
        })
        .collect();
    let end = lines
        .iter()
        .rposition(|line| line.starts_with("##[error]"))
        .map_or(lines.len(), |last| last + 1);
    lines[..end].join("\n")
}

async fn gitlab_checks(
    connection: &Connection,
    project: &Project,
    delivery: &DeliveryRecord,
    logs: bool,
) -> laravel::Result<Answers> {
    let provider = connection.provider;
    let id = ("project", project.repo.as_str());
    let mut answers = Answers::default();

    let response = connection
        .api()
        .get("/projects/{project}/repository/commits/{sha}/statuses")
        .url_parameters([id, ("sha", delivery.commit.as_str())])
        .query([("per_page", PAGE)])
        .await?;
    if response.successful() {
        let statuses: Value = response.json()?;
        answers.cut_short = full(&statuses);
        for status in items(&statuses) {
            answers.checks.push(HostCheck {
                name: text(&status["name"]),
                state: match status["status"].as_str() {
                    Some("success") => State::Passed,
                    Some("failed") if status["allow_failure"] != true => State::Failed,
                    Some("failed" | "canceled" | "skipped" | "manual") => State::NoResult,
                    _ => State::Running,
                },
                url: link(&status["target_url"]),
            });
            match status["status"].as_str() {
                Some("pending" | "running" | "preparing" | "waiting_for_resource") => answers.running = true,
                Some("failed") if status["allow_failure"] != true => {
                    let mut said = text(&status["description"]);
                    // A job has a log; a status another service set has none.
                    if logs
                        && answers.failed.len() < LOGS
                        && let Some(job) = status["id"].as_u64()
                    {
                        let log = connection
                            .api()
                            .get("/projects/{project}/jobs/{job}/trace")
                            .url_parameters([id, ("job", &job.to_string())])
                            .await;
                        if let Ok(log) = log
                            && log.successful()
                        {
                            said = String::from_utf8_lossy(log.bytes()).into_owned();
                        }
                    }
                    answers.failed.push(FailedCheck {
                        name: text(&status["name"]),
                        url: link(&status["target_url"]),
                        said: plain(&said),
                    });
                }
                _ => {}
            }
        }
    } else {
        answers.unread = Some(not_allowed(
            provider,
            response.status().as_u16(),
            "Connect GitLab again with the api permission.",
        ));
    }

    Ok(answers)
}

async fn gitlab_comments(
    connection: &Connection,
    project: &Project,
    delivery: &DeliveryRecord,
    number: &str,
) -> laravel::Result<Vec<Comment>> {
    let provider = connection.provider;
    let id = ("project", project.repo.as_str());
    let mut comments = Vec::new();
    let response = connection
        .api()
        .get("/projects/{project}/merge_requests/{number}/notes")
        .url_parameters([id, ("number", number)])
        .query([("per_page", PAGE), ("sort", "desc"), ("order_by", "created_at")])
        .await?;
    let notes: Value = expect_success(response, provider, "list the comments")?.json()?;
    let mut known = std::collections::BTreeMap::new();
    for note in items(&notes) {
        if note["type"] != "DiffNote" || note["system"] == true || note["resolved"] == true {
            continue;
        }
        let username = note["author"]["username"].as_str().unwrap_or_default();
        let author = match note["author"]["id"].as_u64() {
            None => Author::Unknown,
            Some(_) if is_gitlab_bot(username) => Author::Outsider,
            Some(user) => match known.get(&user) {
                Some(author) => *author,
                None => {
                    let author = gitlab_member(connection, &project.repo, user).await?;
                    known.insert(user, author);
                    author
                }
            },
        };
        let position = &note["position"];
        comments.push(Comment {
            id: note["id"].to_string(),
            by: username.to_string(),
            author,
            place: place(&position["new_path"], &position["new_line"]),
            text: text(&note["body"]),
            url: Some(format!("{}#note_{}", delivery.url, note["id"])),
            at: time(&note["created_at"]),
        });
    }
    Ok(comments)
}

/// The project of `number`'s repository, as Azure DevOps describes it.
async fn azure_project(connection: &Connection, project: &Project, number: &str) -> laravel::Result<Value> {
    let names = super::azure_devops::names(project)?;
    let response = connection
        .api()
        .get(super::azure_devops::path("/pullrequests/{number}"))
        .url_parameters([names[0], names[1], ("number", number)])
        .await?;
    let request: Value = expect_success(response, connection.provider, "show the delivered request")?.json()?;
    Ok(request["repository"]["project"].clone())
}

async fn azure_checks(
    connection: &Connection,
    project: &Project,
    delivery: &DeliveryRecord,
) -> laravel::Result<Answers> {
    let provider = connection.provider;
    let names = super::azure_devops::names(project)?;
    let number = delivery.number.unwrap_or_default().to_string();
    let at_request = [names[0], names[1], ("number", number.as_str())];
    let path = super::azure_devops::path;
    let mut answers = Answers::default();
    let within = azure_project(connection, project, &number).await?;

    let commit = [names[0], names[1], ("commit", delivery.commit.as_str())];
    for (at, parameters) in [
        ("/pullrequests/{number}/statuses", at_request),
        ("/commits/{commit}/statuses", commit),
    ] {
        let response = connection.api().get(path(at)).url_parameters(parameters).await?;
        if !response.successful() {
            answers.unread = Some(not_allowed(
                provider,
                response.status().as_u16(),
                "Connect Azure DevOps again, allowing it to read code and its status.",
            ));
            continue;
        }
        let statuses: Value = response.json()?;
        answers.cut_short |= full(&statuses["value"]);
        // It keeps every status a service ever set. The last one of each is how it stands.
        let mut last = std::collections::BTreeMap::new();
        for status in items(&statuses["value"]) {
            let context = (text(&status["context"]["genre"]), text(&status["context"]["name"]));
            let id = status["id"].as_u64().unwrap_or_default();
            if last.get(&context).is_none_or(|(before, _)| *before <= id) {
                last.insert(context, (id, status));
            }
        }
        for (_, status) in last.into_values() {
            let state = match status["state"].as_str() {
                Some("succeeded") => State::Passed,
                Some("failed" | "error") => State::Failed,
                Some("notApplicable") => State::NoResult,
                _ => State::Running,
            };
            answers.checks.push(HostCheck {
                name: text(&status["context"]["name"]),
                state,
                url: link(&status["targetUrl"]),
            });
            if matches!(status["state"].as_str(), Some("failed" | "error")) {
                answers.failed.push(FailedCheck {
                    name: text(&status["context"]["name"]),
                    url: link(&status["targetUrl"]),
                    said: plain(status["description"].as_str().unwrap_or_default()),
                });
            }
        }
    }
    // A build the branch's policies ask for shows only as a policy.
    if let Some(id) = within["id"].as_str() {
        let artifact = format!("vstfs:///CodeReview/CodeReviewId/{id}/{number}");
        let response = connection
            .api_in("7.1-preview.1")
            .get("/{project}/_apis/policy/evaluations")
            .url_parameters([names[0]])
            .query([("artifactId", artifact.as_str())])
            .await?;
        if response.successful() {
            let evaluations: Value = response.json()?;
            for evaluation in items(&evaluations["value"]) {
                let configuration = &evaluation["configuration"];
                if configuration["type"]["id"] != BUILD_POLICY {
                    continue;
                }
                let state = match evaluation["status"].as_str() {
                    Some("approved") => State::Passed,
                    Some("rejected" | "broken") => State::Failed,
                    Some("notApplicable") => continue,
                    _ => State::Running,
                };
                answers.checks.push(HostCheck {
                    name: configuration["settings"]["displayName"]
                        .as_str()
                        .unwrap_or("Build")
                        .to_string(),
                    state,
                    url: Some(delivery.url.clone()),
                });
                match evaluation["status"].as_str() {
                    // A queued one may wait until the draft is published.
                    Some("running") => answers.running = true,
                    Some("rejected") => answers.failed.push(FailedCheck {
                        name: configuration["settings"]["displayName"]
                            .as_str()
                            .unwrap_or("Build")
                            .to_string(),
                        url: Some(delivery.url.clone()),
                        said: String::new(),
                    }),
                    _ => {}
                }
            }
        }
    }

    Ok(answers)
}

async fn azure_comments(
    connection: &Connection,
    project: &Project,
    delivery: &DeliveryRecord,
    number: &str,
) -> laravel::Result<Vec<Comment>> {
    let provider = connection.provider;
    let names = super::azure_devops::names(project)?;
    let at_request = [names[0], names[1], ("number", number)];
    let within = azure_project(connection, project, number).await?;
    let mut comments = Vec::new();
    let response = connection
        .api()
        .get(super::azure_devops::path("/pullrequests/{number}/threads"))
        .url_parameters(at_request)
        .await?;
    let threads: Value = expect_success(response, provider, "list the comments")?.json()?;
    for thread in items(&threads["value"]) {
        let about = &thread["threadContext"];
        let open = matches!(thread["status"].as_str(), None | Some("active" | "pending" | "unknown"));
        if thread["isDeleted"] == true || !open || !about["filePath"].is_string() {
            continue;
        }
        for comment in items(&thread["comments"]) {
            if comment["commentType"] != "text" || comment["isDeleted"] == true {
                continue;
            }
            let person = comment["author"]["descriptor"]
                .as_str()
                .is_some_and(|who| who.starts_with("aad.") || who.starts_with("msa."));
            comments.push(Comment {
                id: format!("{}-{}", thread["id"], comment["id"]),
                by: text(&comment["author"]["displayName"]),
                author: on_private(within["visibility"] == "private", person),
                place: place(&about["filePath"], &about["rightFileStart"]["line"]),
                text: text(&comment["content"]),
                url: Some(format!("{}?discussionId={}", delivery.url, thread["id"])),
                at: time(&comment["publishedDate"]),
            });
        }
    }
    Ok(comments)
}

/// Who wrote a comment where the host doesn't say who is a member. In a private repository
/// only people let in can comment; in a public one it might be anyone.
fn on_private(private: bool, person: bool) -> Author {
    match (person, private) {
        (false, _) => Author::Outsider,
        (true, true) => Author::Member,
        (true, false) => Author::Unknown,
    }
}

async fn bitbucket_checks(
    connection: &Connection,
    project: &Project,
    delivery: &DeliveryRecord,
) -> laravel::Result<Answers> {
    let provider = connection.provider;
    let names = super::bitbucket::names(project)?;
    let path = super::bitbucket::path;
    let mut answers = Answers::default();

    let response = connection
        .api()
        .get(path("/commit/{commit}/statuses"))
        .url_parameters([names[0], names[1], ("commit", delivery.commit.as_str())])
        .query([("pagelen", PAGE)])
        .await?;
    if response.successful() {
        let statuses: Value = response.json()?;
        answers.cut_short = statuses["next"].is_string();
        for status in items(&statuses["values"]) {
            answers.checks.push(HostCheck {
                name: text(if status["name"].is_string() {
                    &status["name"]
                } else {
                    &status["key"]
                }),
                state: match status["state"].as_str() {
                    Some("SUCCESSFUL") => State::Passed,
                    Some("FAILED") => State::Failed,
                    Some("INPROGRESS") => State::Running,
                    _ => State::NoResult,
                },
                url: link(&status["url"]),
            });
            match status["state"].as_str() {
                Some("INPROGRESS") => answers.running = true,
                Some("FAILED") => answers.failed.push(FailedCheck {
                    name: text(if status["name"].is_string() {
                        &status["name"]
                    } else {
                        &status["key"]
                    }),
                    url: link(&status["url"]),
                    said: plain(status["description"].as_str().unwrap_or_default()),
                }),
                _ => {}
            }
        }
    } else {
        answers.unread = Some(not_allowed(
            provider,
            response.status().as_u16(),
            "Connect Bitbucket again with a token that may read repositories.",
        ));
    }

    Ok(answers)
}

async fn bitbucket_comments(connection: &Connection, project: &Project, number: &str) -> laravel::Result<Vec<Comment>> {
    let provider = connection.provider;
    let names = super::bitbucket::names(project)?;
    let path = super::bitbucket::path;
    let mut comments = Vec::new();
    let response = connection.api().get(path("")).url_parameters(names).await?;
    let repository: Value = expect_success(response, provider, "show the repository")?.json()?;
    let private = repository["is_private"] == true;
    let response = connection
        .api()
        .get(path("/pullrequests/{number}/comments"))
        .url_parameters([names[0], names[1], ("number", number)])
        .query([("pagelen", PAGE), ("sort", "-created_on")])
        .await?;
    let written: Value = expect_success(response, provider, "list the comments")?.json()?;
    for comment in items(&written["values"]) {
        let about = &comment["inline"];
        let done = comment["deleted"] == true || comment["pending"] == true || comment["resolution"].is_object();
        if done || !about["path"].is_string() {
            continue;
        }
        comments.push(Comment {
            id: comment["id"].to_string(),
            by: text(&comment["user"]["display_name"]),
            author: on_private(private, comment["user"]["type"] == "user"),
            place: place(&about["path"], &about["to"]),
            text: text(&comment["content"]["raw"]),
            url: link(&comment["links"]["html"]["href"]),
            at: time(&comment["created_on"]),
        });
    }
    Ok(comments)
}

#[cfg(test)]
mod tests {
    use super::github_log;

    #[test]
    fn a_job_log_ends_at_its_last_error() {
        let log = "2026-12-22T09:00:00.0000000Z running tests\n2026-12-22T09:00:01.0000000Z left: 0\n\
                   2026-12-22T09:00:01.0000000Z ##[error]Process completed with exit code 1.\n\
                   2026-12-22T09:00:02.0000000Z Post job cleanup.\n";
        assert_eq!(
            github_log(log),
            "running tests\nleft: 0\n##[error]Process completed with exit code 1."
        );
        assert_eq!(github_log("no times\nZ is a letter"), "no times\nZ is a letter");
    }
}
