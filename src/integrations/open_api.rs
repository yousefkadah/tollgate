//! The API of a system that a company built itself ([`super::own_system`]), as it describes
//! itself in the way most APIs do (OpenAPI): a public file that says which requests it takes and
//! where people sign in.
//!
//! The file is believed only about the server it is on. Of its requests those that read are
//! looked at, and the trust core decides by their names and inputs which of them are used. What
//! it says in sentences is for people, and never read.
//!
//! <https://spec.openapis.org/oas/v3.1.0>

use laravel::http::client;
use laravel::prelude::*;
use serde_json::{Map, Value};
use tollgate_core::connect;
use tollgate_core::tracker;

use super::mcp::{NoSignIn, Refusal, SignIn};
use super::no_redirects;
use super::own_system::Offer;

/// How often one part of the file may point on to another.
const HOPS: usize = 5;

/// An API, as its file describes it.
pub struct Api {
    /// Where that file is.
    address: String,
    about: Value,
    /// Where its requests go, such as `https://crm.example.com/api/v1`, if that is on the same
    /// server.
    base: Option<String>,
}

/// The API that the file at `address` describes. `None` if something else answers there.
pub async fn at(address: &str) -> Result<Option<Api>, Refusal> {
    let response = client::get(address)
        .configure_transport(no_redirects)
        .user_agent("Tollgate")
        .accept_json()
        .timeout(30.seconds())
        // What answers with an endless stream isn't waited for.
        .stream()
        .await
        .map_err(|_| Refusal::Unanswered)?;
    if matches!(response.status().as_u16(), 429 | 500..) {
        return Err(Refusal::Unanswered);
    }
    let is_json = response
        .header("content-type")
        .is_some_and(|kind| kind.contains("json"));
    if !response.successful() || !is_json {
        return Ok(None);
    }
    let whole = response.into_response().await.map_err(|_| Refusal::Unanswered)?;
    let about: Value = whole.json().unwrap_or_default();
    let is_one = about["openapi"]
        .as_str()
        .is_some_and(|version| version.starts_with("3."));
    Ok(is_one.then(|| Api {
        base: base(&about, address),
        address: address.to_string(),
        about,
    }))
}

/// Where the API described at `address` takes requests: the first place it names on that server.
fn base(about: &Value, address: &str) -> Option<String> {
    let named = about["servers"].as_array().filter(|servers| !servers.is_empty());
    let Some(servers) = named else {
        return Some(root(address));
    };
    servers.iter().find_map(|server| {
        let there = resolved(server["url"].as_str()?, address);
        let is_plain = connect::is_on(&there, address) && !there.contains(['{', '?', '#']);
        is_plain.then(|| there.trim_end_matches('/').to_string())
    })
}

/// `url`, which may leave out the server that `address` is on.
fn resolved(url: &str, address: &str) -> String {
    match url.starts_with('/') && !url.starts_with("//") {
        true => format!("{}{url}", root(address)),
        false => url.to_string(),
    }
}

/// The server that `address` is on.
fn root(address: &str) -> String {
    address.splitn(4, '/').take(3).collect::<Vec<_>>().join("/")
}

impl Api {
    /// The requests that only read, and what each takes.
    pub fn offers(&self) -> Vec<Offer> {
        let (Some(base), Some(paths)) = (&self.base, self.about["paths"].as_object()) else {
            return Vec::new();
        };
        paths
            .iter()
            .filter(|(path, about)| path.starts_with('/') && about["get"].is_object())
            .map(|(path, about)| {
                let operation = &about["get"];
                let (takes, needs) = self.inputs(&about["parameters"], &operation["parameters"]);
                Offer {
                    name: operation["operationId"]
                        .as_str()
                        .map_or_else(|| name(path), String::from),
                    only_reads: true,
                    takes,
                    needs,
                    at: format!("{base}{path}"),
                    permissions: self.permissions(operation),
                }
            })
            .collect()
    }

    /// What a request takes, by name, and what of that it does nothing without. `shared` is for
    /// every request at its address, and its `own` go first.
    fn inputs(&self, shared: &Value, own: &Value) -> (Map<String, Value>, Vec<String>) {
        let (mut takes, mut needs) = (Map::new(), Vec::new());
        for input in [shared, own].into_iter().filter_map(Value::as_array).flatten() {
            let input = self.part(input);
            let Some(name) = input["name"].as_str() else { continue };
            let required = input["required"] == true;
            // Tollgate gives nothing that goes elsewhere, such as a header.
            if !required && !["path", "query"].contains(&input["in"].as_str().unwrap_or_default()) {
                continue;
            }
            takes.insert(name.to_string(), self.part(&input["schema"]).clone());
            if required {
                needs.push(name.to_string());
            }
        }
        (takes, needs)
    }

    /// `value`, or the part of the file it points to.
    fn part<'a>(&'a self, mut value: &'a Value) -> &'a Value {
        for _ in 0..HOPS {
            let Some(there) = value["$ref"].as_str().and_then(|there| there.strip_prefix('#')) else {
                break;
            };
            value = self.about.pointer(there).unwrap_or(&Value::Null);
        }
        value
    }

    /// What someone has to allow for `operation`. APIs write that down where the standard has it,
    /// or beside the operation, as Laravel's do.
    fn permissions(&self, operation: &Value) -> Vec<String> {
        let Some((scheme, flow)) = self.sign_in_there() else {
            return Vec::new();
        };
        let mut named = operation["security"].as_array().into_iter().flatten();
        let standard = named.find_map(|way| way[scheme].as_array().filter(|names| !names.is_empty()));
        let names = match standard {
            Some(names) => names.iter().collect(),
            None => vec![&operation["x-permission"]],
        };
        names
            .into_iter()
            .filter_map(Value::as_str)
            .filter(|name| flow["scopes"].get(name).is_some())
            .map(String::from)
            .collect()
    }

    /// The sign-in where a person allows a program, and what the file calls it.
    fn sign_in_there(&self) -> Option<(&str, &Value)> {
        let schemes = self.about["components"]["securitySchemes"].as_object()?;
        schemes.iter().find_map(|(name, scheme)| {
            let flow = &self.part(scheme)["flows"]["authorizationCode"];
            flow.is_object().then_some((name.as_str(), flow))
        })
    }

    /// Where people sign in, and Tollgate introduces itself. The standard has no word for the
    /// latter, so that is `oauth/register` beside the API's other requests.
    pub fn sign_in(&self) -> Result<SignIn, NoSignIn> {
        let base = self.base.as_ref().ok_or(NoSignIn::Elsewhere)?;
        let (_, flow) = self.sign_in_there().ok_or(NoSignIn::Unsaid)?;
        let at = |name: &str| {
            let there = resolved(flow[name].as_str().ok_or(NoSignIn::Unsaid)?, &self.address);
            match connect::is_on(&there, &self.address) {
                true => Ok(there),
                false => Err(NoSignIn::Elsewhere),
            }
        };
        Ok(SignIn {
            authorize: at("authorizationUrl")?,
            token: at("tokenUrl")?,
            register: format!("{base}/oauth/register"),
            scope: String::new(),
            resource: None,
        })
    }
}

/// What a request is about that has no name, by its address: `get-tasks` for `/tasks/{id}`.
fn name(path: &str) -> String {
    let does = if path.trim_end_matches('/').ends_with('}') {
        "get"
    } else {
        "list"
    };
    let words = path
        .split('/')
        .filter(|step| !step.is_empty() && !step.starts_with('{'));
    [does].into_iter().chain(words).collect::<Vec<_>>().join("-")
}

/// Reads what is at `place`, one of the addresses in [`Api::offers`], as whoever has the `token`.
/// That goes only to the server that is their `own`.
pub async fn read(own: &str, token: &str, place: &str, given: Map<String, Value>) -> Result<Value, Refusal> {
    let mut place = place.to_string();
    let mut query = Vec::new();
    for (name, value) in given {
        let value = value.as_str().map_or_else(|| value.to_string(), String::from);
        match place.contains(&format!("{{{name}}}")) {
            true => place = tracker::place(&place, &name, &value).ok_or(Refusal::Refused(None))?,
            false => query.push((name, value)),
        }
    }
    if place.contains('{') || !connect::is_on(&place, own) {
        return Err(Refusal::Refused(None));
    }
    let request = client::get(&place)
        .configure_transport(no_redirects)
        .user_agent("Tollgate")
        .accept_json()
        .timeout(30.seconds())
        .token(token)
        .query(query);
    let response = request.await.map_err(|_| Refusal::Unanswered)?;
    let status = response.status().as_u16();
    if response.successful() {
        return response.json().map_err(|_| Refusal::Unanswered);
    }
    tracing::warn!(place, status, "a system's API refused");
    Err(match status {
        401 => Refusal::NotAllowed,
        400..=428 | 430..=499 => Refusal::Refused(Some(status.into())),
        _ => Refusal::Unanswered,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn requests_go_to_the_server_the_file_is_on() {
        let address = "https://crm.example.com:8443/developers/openapi.json";
        let base = |servers: Value| base(&json!({ "servers": servers }), address);
        let own = Some("https://crm.example.com:8443/api/v1".to_string());
        for named in ["https://crm.example.com:8443/api/v1", "/api/v1", "/api/v1/"] {
            assert_eq!(base(json!([{ "url": named }])), own, "{named}");
        }
        assert_eq!(
            base(json!([{ "url": "https://eu.example.com" }, { "url": "/api/v1" }])),
            own
        );
        for none in [json!(null), json!([])] {
            assert_eq!(base(none), Some("https://crm.example.com:8443".to_string()));
        }
        for elsewhere in [
            "https://crm.example.com/api",
            "http://crm.example.com:8443/api",
            "//evil.test/api",
            "https://{region}.example.com",
            "/{version}",
            "/api?to=1",
            "api",
        ] {
            assert_eq!(base(json!([{ "url": elsewhere }])), None, "{elsewhere}");
        }
    }

    #[test]
    fn an_address_says_what_it_is_about() {
        for (path, named) in [
            ("/tasks", "list-tasks"),
            ("/tasks/{id}", "get-tasks"),
            ("/desk/{desk}/tickets/{ticket}/", "get-desk-tickets"),
        ] {
            assert_eq!(name(path), named);
        }
    }
}
