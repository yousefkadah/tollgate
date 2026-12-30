//! Jira, which Tollgate reaches in one of two ways. With a token, it asks a Jira's own API. For
//! someone who allowed Tollgate at Atlassian, it asks Atlassian's server for AI tools instead:
//! apps that can't keep a secret are let in only there.
//!
//! Issues look alike either way. The server's answers aren't documented, so whatever can't be
//! read is said, and never taken for an empty issue: what an issue hides, or who wrote it, must
//! not get lost.
//!
//! Read December 2026: the addresses the server gives, and how it answers in the reports at
//! <https://github.com/atlassian/atlassian-mcp-server/issues> and to other apps whose code is
//! public.

use laravel::http::client;
use laravel::prelude::*;
use laravel::task;
use serde_json::{Value, json};
use tollgate_core::connect;

use super::mcp::{Refusal, Server};
use super::{Connection, expect_success, no_redirects, server_address, sign_in};
use crate::models::Provider;
use crate::support::heap;

/// Atlassian's server for AI tools, which a sign-in is for.
pub const SERVER: &str = "https://mcp.atlassian.com/v2/mcp";

/// Reading issues, searching them, and commenting on them: nothing that deletes, and nothing
/// but Jira. Without the first two, the server doesn't say which sites there are, and answers
/// nothing about any of them.
pub const SCOPES: &str = "read:me read:account read:jira:agent-interface search:jira:agent-interface \
                          write:jira:agent-interface offline_access";

/// What Tollgate reads of an issue.
const FIELDS: [&str; 5] = ["summary", "description", "reporter", "labels", "status"];

/// How much the server shows of an issue. In its usual, shorter view it leaves out who wrote
/// it, also when asked for that.
const VIEW: &str = "evidence";

/// The most issues read at once.
const PAGE: usize = 100;

/// How often something is asked for before a refusal counts. People report that the server
/// refuses about one call in eight by mistake, and answers the same one a moment later.
const TRIES: usize = 4;

/// Where people sign in at Atlassian, and Tollgate introduces itself.
pub struct SignIn {
    pub authorize: String,
    pub token: String,
    pub register: String,
}

/// Whether `address` is one of Atlassian's own. People sign in there, and what keeps them
/// signed in is sent there.
pub fn is_atlassians(address: &str) -> bool {
    connect::is_at(address, "atlassian.com")
}

/// Asks the server where its sign-in is, as the protocol has every such server say it. `Err`
/// says why nobody can sign in just now.
pub async fn sign_in() -> Result<SignIn, String> {
    let found = async {
        let server = read("https://mcp.atlassian.com/.well-known/oauth-protected-resource/v2/mcp").await?;
        let issuer = server["authorization_servers"][0]
            .as_str()
            .filter(|_| server["resource"] == SERVER)
            .filter(|issuer| is_atlassians(issuer))?;
        let (host, path) = issuer.strip_prefix("https://")?.split_once('/')?;
        let about = read(&format!("https://{host}/.well-known/oauth-authorization-server/{path}")).await?;
        let address = |name: &str| about[name].as_str().filter(|url| is_atlassians(url)).map(String::from);
        Some(SignIn {
            authorize: address("authorization_endpoint").filter(|_| about["issuer"] == *issuer)?,
            token: address("token_endpoint")?,
            register: address("registration_endpoint")?,
        })
    };
    found
        .await
        .ok_or_else(|| "Atlassian didn't answer. Try again in a moment, or connect it another way.".to_string())
}

async fn read(address: &str) -> Option<Value> {
    let response = client::get(address)
        .configure_transport(no_redirects)
        .accept_json()
        .timeout(30.seconds())
        .await
        .ok()?;
    response.json().ok().filter(|_| response.successful())
}

/// The site that `address` is on, which may be any page of it that someone copied, or only
/// its name.
pub fn site_of(address: &str) -> Option<String> {
    let address = address.trim();
    let rest = address.strip_prefix("https://").unwrap_or(address);
    server_address(&format!("https://{}", rest.split(['/', '?', '#']).next()?))
}

/// The addresses of the Jira sites the person who signed in let Tollgate use.
pub async fn sites(access: &str) -> Result<Vec<String>, Refusal> {
    let said = ask(access, "getAccessibleAtlassianResources", json!({}), TRIES).await?;
    let mut sites = Vec::new();
    // A site can be listed once for each product on it.
    for site in listed(&said, &["resources", "sites"]).ok_or(Refusal::Unanswered)? {
        if has_jira(site)
            && let Some(address) = site["url"].as_str().and_then(server_address)
            && !sites.contains(&address)
        {
            sites.push(address);
        }
    }
    Ok(sites)
}

/// Whether `site` has a Jira, unless the server doesn't say what is on it.
fn has_jira(site: &Value) -> bool {
    site["products"].as_array().is_none_or(|products| {
        let mut names = products.iter().filter_map(|product| product["id"].as_str());
        names.any(|name| name.starts_with("jira"))
    })
}

/// The issue `key`.
pub async fn issue(connection: &Connection, key: &str) -> laravel::Result<Value> {
    const WHAT: &str = "show the issue";
    if connection.signed_in {
        let given = json!({
            "issueIdOrKey": key,
            "fields": FIELDS,
            "view": VIEW,
            "responseContentFormat": "markdown",
        });
        let said = read_only(connection, "getJiraIssue", given, WHAT).await?;
        let among = listed(&said, &["issues"]).unwrap_or_default();
        let issue = [&said, &said["issue"]]
            .into_iter()
            .chain(among)
            .find(|issue| is_readable(issue))
            .ok_or_else(unreadable)?;
        if leaves_out_the_text(connection, issue) {
            return Err(laravel::abort_with(
                422,
                format!(
                    "Jira left out the text of {key}, so an agent would get only its title. Open it in Jira, and \
                     describe the task yourself."
                ),
            ));
        }
        return Ok(issue.clone());
    }
    let response = connection
        .api()
        .get("/issue/{key}")
        .url_parameters([("key", key)])
        .query([("fields", "summary,description,reporter")])
        .await?;
    Ok(expect_success(response, Provider::Jira, WHAT)?.json()?)
}

/// The issues `jql` finds, at most `most`.
pub async fn search(connection: &Connection, jql: &str, most: usize) -> laravel::Result<Vec<Value>> {
    const WHAT: &str = "search the issues";
    if connection.signed_in {
        let said = read_only(connection, "searchJiraIssuesUsingJql", looking_for(jql, most), WHAT).await?;
        let found = listed(&said, &["issues"]).ok_or_else(unreadable)?;
        if !found.iter().all(is_readable) {
            return Err(unreadable());
        }
        return Ok(found.to_vec());
    }
    // Jira Cloud, which signs in with an email address, has replaced the older search.
    let path = if connection.email.is_some() {
        "/search/jql"
    } else {
        "/search"
    };
    let response = connection
        .api()
        .get(path)
        .query([
            ("jql", jql),
            ("fields", &FIELDS.join(",")),
            ("maxResults", &most.min(PAGE).to_string()),
        ])
        .await?;
    let found: Value = expect_success(response, Provider::Jira, WHAT)?.json()?;
    Ok(found["issues"].as_array().cloned().unwrap_or_default())
}

fn looking_for(jql: &str, most: usize) -> Value {
    json!({
        "jql": jql,
        "fields": FIELDS,
        "maxResults": most.min(PAGE),
        "view": VIEW,
        "responseContentFormat": "markdown",
    })
}

/// Posts `message` as a comment on the issue `key`.
pub async fn comment(connection: &Connection, key: &str, message: &str) -> laravel::Result<()> {
    const WHAT: &str = "add the comment";
    if connection.signed_in {
        let given = json!({ "issueIdOrKey": key, "commentBody": message });
        // Asked once: a refusal may come after the comment is there.
        let posted = at_its_site(connection, "addOrEditJiraIssueComment", given, 1).await;
        return posted.map(|_| ()).map_err(|refusal| said_no(refusal, WHAT));
    }
    let response = connection
        .api()
        .post("/issue/{key}/comment")
        .url_parameters([("key", key)])
        .json(json!({ "body": message }))
        .await?;
    expect_success(response, Provider::Jira, WHAT)?;
    Ok(())
}

/// Whether Tollgate can use the site a sign-in is for: asked for the newest issue, it answers
/// something Tollgate can read.
pub async fn works(connection: &Connection) -> Result<bool, Refusal> {
    // Jira refuses a search without a limit.
    let given = looking_for("created >= -30d ORDER BY created DESC", 1);
    let said = at_its_site(connection, "searchJiraIssuesUsingJql", given, TRIES).await?;
    Ok(listed(&said, &["issues"]).is_some_and(|found| found.iter().all(is_readable)))
}

async fn read_only(connection: &Connection, tool: &str, given: Value, what: &str) -> laravel::Result<Value> {
    at_its_site(connection, tool, given, TRIES)
        .await
        .map_err(|refusal| said_no(refusal, what))
}

/// Asks the server about the site the connection is for, which it takes by its address.
async fn at_its_site(connection: &Connection, tool: &str, mut given: Value, tries: usize) -> Result<Value, Refusal> {
    given["cloudId"] = json!(connection.web_url);
    let access = connection.token.as_deref().unwrap_or_default();
    heap(|| ask(access, tool, given, tries)).await
}

async fn ask(access: &str, tool: &str, given: Value, tries: usize) -> Result<Value, Refusal> {
    let server = Server::open(SERVER, access).await?;
    let mut pause = 300;
    for _ in 1..tries {
        match server.run(tool, given.clone()).await {
            // What isn't there won't be in a moment either.
            Err(Refusal::Refused(number)) if number != Some(404) => {}
            said => return said.map(unpacked),
        }
        task::sleep(pause.milliseconds()).await;
        pause *= 2;
    }
    server.run(tool, given).await.map(unpacked)
}

/// What `said` is about: since autumn 2026 the server packs that into `data`, beside notes of
/// its own.
fn unpacked(mut said: Value) -> Value {
    match said.get_mut("data") {
        Some(data) if data.is_object() || data.is_array() => data.take(),
        _ => said,
    }
}

fn said_no(refusal: Refusal, what: &str) -> laravel::Error {
    match refusal {
        Refusal::NotAllowed => laravel::abort_with(422, sign_in::ended(Provider::Jira)),
        Refusal::Refused(_) => laravel::Error::msg(format!("Jira refused to {what}.")),
        Refusal::Unanswered => laravel::Error::msg("Jira didn't answer. Try again in a moment."),
    }
}

fn unreadable() -> laravel::Error {
    laravel::Error::msg("Tollgate can't read what Jira answered. Connect it with a token instead.")
}

/// The list in an answer: the answer itself, or what it keeps under one of `names`.
fn listed<'a>(said: &'a Value, names: &[&str]) -> Option<&'a [Value]> {
    let list = |value: &'a Value| value.as_array().or_else(|| value["nodes"].as_array());
    list(said)
        .or_else(|| names.iter().find_map(|name| list(&said[*name])))
        .map(Vec::as_slice)
}

/// Whether `issue` came without its text, instead of saying that it has none. Jira's own API
/// leaves out only what a project doesn't have. What Atlassian's server leaves out, nobody
/// documents.
pub fn leaves_out_the_text(connection: &Connection, issue: &Value) -> bool {
    connection.signed_in && issue["fields"].get("description").is_none()
}

/// Whether Tollgate can read what it decides by: a title, a text that is text, and whether the
/// issue is done. The text or the author may be missing, and then no run starts by itself.
fn is_readable(issue: &Value) -> bool {
    let fields = &issue["fields"];
    issue["key"].is_string()
        && fields["summary"].is_string()
        && (fields["description"].is_string() || fields["description"].is_null())
        && fields["status"]["statusCategory"]["key"].is_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_issue_that_can_be_read_counts() {
        let whole = json!({ "key": "ENG-7", "fields": {
            "summary": "Fees are doubled",
            "description": null,
            "status": { "statusCategory": { "key": "new" } },
        } });
        assert!(is_readable(&whole));
        let without = |change: &dyn Fn(&mut Value)| {
            let mut issue = whole.clone();
            change(&mut issue);
            is_readable(&issue)
        };
        assert!(!without(&|issue| issue["key"] = Value::Null));
        assert!(!without(&|issue| issue["fields"]["summary"] = Value::Null));
        // Jira's own format for texts, whose hidden parts nobody would look for.
        assert!(!without(
            &|issue| issue["fields"]["description"] = json!({ "type": "doc" })
        ));
        assert!(!without(&|issue| issue["fields"]["status"] = json!("To Do")));
    }

    #[test]
    fn a_list_is_found_in_the_shapes_such_servers_use() {
        let one = json!([{ "key": "ENG-7" }]);
        for said in [
            one.clone(),
            json!({ "nodes": one }),
            json!({ "issues": one }),
            json!({ "issues": { "nodes": one } }),
        ] {
            assert_eq!(listed(&said, &["issues"]).map(<[Value]>::len), Some(1), "{said}");
        }
        assert_eq!(listed(&json!({ "message": "no" }), &["issues"]), None);
    }
}
