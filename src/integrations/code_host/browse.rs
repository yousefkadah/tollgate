//! What a connection reaches on its code host: the repositories to pick a project from,
//! and what one of them holds. Only names are read, never what is in a file.

use std::collections::BTreeSet;

use laravel::http::client::Response;
use serde::Serialize;
use serde_json::Value;

use crate::integrations::mcp::Refusal;
use crate::integrations::{Connection, expect_success, sentry};
use crate::models::Provider;

/// The most a page of any of them lists.
const PAGE: &str = "100";
/// Pages of file names read at most, where a host lists them a page at a time.
const FILE_PAGES: usize = 10;
/// How deep Bitbucket is asked to look, which refuses a listing that takes it too long.
const DEPTH: usize = 6;

/// A repository Tollgate may use.
#[derive(Clone, Debug, Serialize)]
pub struct Repository {
    /// Its path, such as `owner/name`.
    pub name: String,
    pub branch: String,
}

/// What a repository holds, for whoever adds it as a project.
pub struct Contents {
    /// Its path as the host spells it.
    pub repo: String,
    pub branch: String,
    /// The files on that branch.
    pub files: Vec<String>,
    /// Whether that is all of them. What is at the top is always there.
    pub complete: bool,
}

/// The short name of each workspace at Bitbucket that the person who signed in is in: up to a
/// hundred. Its page doesn't ask them for which one it is.
pub async fn workspaces(connection: &Connection) -> Result<Vec<String>, Refusal> {
    let listed = connection.listed("/user/workspaces?pagelen=100").await?;
    let workspaces = listed["values"].as_array().ok_or(Refusal::Unanswered)?.iter();
    Ok(workspaces
        .filter_map(|one| one["workspace"]["slug"].as_str())
        .filter(|slug| sentry::is_slug(slug))
        .map(String::from)
        .collect())
}

/// The repositories the connection reaches that have commits, by name: up to a hundred,
/// or everything Azure DevOps lists.
pub async fn repositories(connection: &Connection) -> laravel::Result<Vec<Repository>> {
    let response = list(connection).await?;
    let body: Value = expect_success(response, connection.provider, "list the repositories")?.json()?;
    Ok(usable(connection, &body))
}

/// Asks for the repositories the connection reaches, the latest used first where the host
/// can sort them.
pub async fn list(connection: &Connection) -> laravel::Result<Response> {
    let api = connection.api();
    Ok(match connection.provider {
        Provider::Github if connection.as_app => {
            api.get("/installation/repositories")
                .query([("per_page", PAGE)])
                .await?
        }
        Provider::Github => {
            api.get("/user/repos")
                .query([("sort", "pushed"), ("per_page", PAGE)])
                .await?
        }
        Provider::Gitlab => {
            api.get("/projects")
                .query([
                    ("membership", "true"),
                    ("archived", "false"),
                    // Developer, who may push a branch.
                    ("min_access_level", "30"),
                    ("order_by", "last_activity_at"),
                    ("per_page", PAGE),
                ])
                .await?
        }
        Provider::AzureDevops => api.get("/_apis/git/repositories").await?,
        Provider::Bitbucket => {
            // Bitbucket lists repositories a workspace at a time.
            let workspace = connection.organization.as_deref().ok_or_else(|| {
                laravel::Error::msg("the Bitbucket connection was saved before Tollgate asked for its workspace")
            })?;
            api.get("/repositories/{workspace}")
                .url_parameters([("workspace", workspace)])
                .query([("sort", "-updated_on"), ("pagelen", PAGE)])
                .await?
        }
        _ => return Err(laravel::Error::msg("not a code host")),
    })
}

/// The repositories in the host's answer that may be worked on, by name.
pub fn usable(connection: &Connection, body: &Value) -> Vec<Repository> {
    let provider = connection.provider;
    let mut found: Vec<Repository> = listed(connection, body)
        .iter()
        .filter(|repository| repository["archived"] != true && repository["isDisabled"] != true)
        .filter_map(|repository| {
            Some(Repository {
                name: path_of(provider, repository)?,
                branch: branch_of(provider, repository)?,
            })
        })
        .collect();
    found.sort_by_key(|repository| repository.name.to_lowercase());
    found
}

/// Whether there are more than the answer lists.
pub fn more(connection: &Connection, body: &Value) -> bool {
    connection.provider != Provider::AzureDevops && listed(connection, body).len() >= 100
}

fn listed<'a>(connection: &Connection, body: &'a Value) -> &'a [Value] {
    let listed = match connection.provider {
        Provider::Github if connection.as_app => &body["repositories"],
        Provider::AzureDevops => &body["value"],
        Provider::Bitbucket => &body["values"],
        _ => body,
    };
    listed.as_array().map_or(&[], Vec::as_slice)
}

fn path_of(provider: Provider, repository: &Value) -> Option<String> {
    Some(match provider {
        Provider::Gitlab => repository["path_with_namespace"].as_str()?.to_string(),
        Provider::AzureDevops => format!(
            "{}/{}",
            repository["project"]["name"].as_str()?,
            repository["name"].as_str()?
        ),
        _ => repository["full_name"].as_str()?.to_string(),
    })
}

/// Its default branch. One without commits has none, except on GitHub.
fn branch_of(provider: Provider, repository: &Value) -> Option<String> {
    let branch = match provider {
        Provider::AzureDevops => {
            let named = repository["defaultBranch"].as_str()?;
            named.strip_prefix("refs/heads/").unwrap_or(named)
        }
        Provider::Bitbucket => repository["mainbranch"]["name"].as_str()?,
        _ => repository["default_branch"].as_str()?,
    };
    Some(branch.to_string())
}

/// Reads what the default branch of `repo` holds, a path written as its host writes them.
/// `Err` says why it can't be read, for whoever named it.
pub async fn contents(connection: &Connection, repo: &str) -> laravel::Result<Result<Contents, String>> {
    let provider = connection.provider;
    let (owner, name) = repo.split_once('/').unwrap_or((repo, ""));
    let at = match provider {
        Provider::Github => "/repos/{owner}/{name}",
        Provider::Gitlab => "/projects/{repo}",
        Provider::AzureDevops => "/{owner}/_apis/git/repositories/{name}",
        Provider::Bitbucket => "/repositories/{owner}/{name}",
        _ => return Err(laravel::Error::msg("not a code host")),
    };
    let get = async |path: &str, more: &[(&'static str, &str)], query: &[(&str, &str)]| {
        let mut named = match provider {
            Provider::Gitlab => vec![("repo", repo)],
            _ => vec![("owner", owner), ("name", name)],
        };
        named.extend_from_slice(more);
        let request = connection.api().get(format!("{at}{path}")).url_parameters(named);
        laravel::Result::<Response>::Ok(if query.is_empty() {
            request.await?
        } else {
            request.query(query).await?
        })
    };

    let response = get("", &[], &[]).await?;
    if matches!(response.status().as_u16(), 403 | 404) {
        let allow = match provider {
            Provider::Github => "allow Tollgate to use it on GitHub".to_string(),
            _ => format!("let the token's owner use it on {}", provider.label()),
        };
        return Ok(Err(format!(
            "{} shows Tollgate no repository named {repo}. Check its name, or {allow}.",
            provider.label()
        )));
    }
    let about: Value = expect_success(response, provider, "show the repository")?.json()?;
    let empty = || {
        Ok(Err(
            "The repository has no commits yet. Tollgate works from what is committed.".to_string(),
        ))
    };
    let Some(branch) = branch_of(provider, &about) else {
        return empty();
    };
    let what = "list the repository's files";

    let mut files = BTreeSet::new();
    let mut complete = true;
    match provider {
        Provider::Github => {
            let response = get("/git/trees/HEAD", &[], &[("recursive", "1")]).await?;
            if response.status().as_u16() == 409 {
                return empty();
            }
            let tree: Value = expect_success(response, provider, what)?.json()?;
            files.extend(named(&tree["tree"], "type", "blob"));
            complete = tree["truncated"] == false;
        }
        Provider::AzureDevops => {
            let query = [
                ("recursionLevel", "Full"),
                ("versionDescriptor.version", branch.as_str()),
                ("versionDescriptor.versionType", "branch"),
            ];
            let listed: Value = expect_success(get("/items", &[], &query).await?, provider, what)?.json()?;
            files.extend(named(&listed["value"], "gitObjectType", "blob").map(|path| {
                // Azure DevOps starts every path with a slash.
                path.trim_start_matches('/').to_string()
            }));
        }
        Provider::Gitlab => {
            // What is at the top comes first, since it says what the repository is.
            let top = [("ref", branch.as_str()), ("per_page", PAGE)];
            let response = get("/repository/tree", &[], &top).await?;
            if response.status().as_u16() == 404 {
                return empty();
            }
            let listed: Value = expect_success(response, provider, what)?.json()?;
            files.extend(named(&listed, "type", "blob"));
            complete = false;
            for page in 1..=FILE_PAGES {
                let page = page.to_string();
                let query = [
                    ("ref", branch.as_str()),
                    ("recursive", "true"),
                    ("per_page", PAGE),
                    ("page", page.as_str()),
                ];
                let response = get("/repository/tree", &[], &query).await?;
                let listed: Value = expect_success(response, provider, what)?.json()?;
                files.extend(named(&listed, "type", "blob"));
                if listed.as_array().map_or(0, Vec::len) < 100 {
                    complete = true;
                    break;
                }
            }
        }
        _ => {
            let response = get("/refs/branches/{branch}", &[("branch", branch.as_str())], &[]).await?;
            let found: Value = expect_success(response, provider, "show the default branch")?.json()?;
            let commit = found["target"]["hash"].as_str().unwrap_or_default().to_string();
            let source = async |depth: &str, page: Option<&str>| {
                let mut query = vec![("max_depth", depth), ("pagelen", PAGE)];
                query.extend(page.map(|page| ("page", page)));
                get("/src/{commit}/", &[("commit", commit.as_str())], &query).await
            };
            let listed: Value = expect_success(source("1", None).await?, provider, what)?.json()?;
            files.extend(named(&listed["values"], "type", "commit_file"));
            complete = false;
            let depth = DEPTH.to_string();
            let mut page: Option<String> = None;
            for _ in 0..FILE_PAGES {
                let response = source(&depth, page.as_deref()).await?;
                // A listing that took Bitbucket too long: the top will do.
                if !response.successful() {
                    break;
                }
                let listed: Value = response.json()?;
                files.extend(named(&listed["values"], "type", "commit_file"));
                let deeper = named(&listed["values"], "type", "commit_directory")
                    .any(|folder| folder.trim_end_matches('/').split('/').count() >= DEPTH);
                page = next_page(&listed);
                if page.is_none() {
                    complete = !deeper;
                    break;
                }
            }
        }
    }
    Ok(Ok(Contents {
        repo: path_of(provider, &about).unwrap_or_else(|| repo.to_string()),
        branch,
        files: files.into_iter().collect(),
        complete,
    }))
}

/// The paths of the entries whose `key` is `kind`.
fn named<'a>(entries: &'a Value, key: &'a str, kind: &'a str) -> impl Iterator<Item = String> + 'a {
    entries
        .as_array()
        .into_iter()
        .flatten()
        .filter(move |entry| entry[key] == kind)
        .filter_map(|entry| Some(entry["path"].as_str()?.to_string()))
}

/// The page that comes next, by the name Bitbucket gives it. The address itself is not
/// followed, so the token goes nowhere but the connection's own API.
fn next_page(listed: &Value) -> Option<String> {
    let query = listed["next"].as_str()?.split_once('?')?.1;
    let page = query.split('&').find_map(|pair| pair.strip_prefix("page="))?;
    let plain = !page.is_empty()
        && page
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'=' | b'%'));
    plain.then(|| page.replace("%3D", "=").replace("%3d", "="))
}
