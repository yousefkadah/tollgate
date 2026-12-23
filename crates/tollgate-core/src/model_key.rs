//! Which key a model route may use, and where that key may go.
//!
//! A route names the variable its key is in, and the address its calls go to. Whoever
//! manages an organization's routes sets both in a browser, on a server whose environment
//! holds more than model keys. So neither is theirs alone to choose: whoever runs the
//! server names the variables that hold a model key and the servers each may go to
//! ([`KeyHosts`]), and a route can only pick among them. Tollgate's own secrets are never
//! model keys, even if someone names one.

use std::fmt;

/// The keys that need no naming, each with its own provider's server.
const USUAL: [(&str, &str); 3] = [
    ("ANTHROPIC_API_KEY", "api.anthropic.com"),
    ("OPENAI_API_KEY", "api.openai.com"),
    ("GEMINI_API_KEY", "generativelanguage.googleapis.com"),
];

/// What a route's credential starts with when it names a variable.
const REFERENCE: &str = "env:";

/// Variables Tollgate reads secrets of its own from, besides everything that starts with
/// [`OWN_PREFIX`].
const OWN_SECRETS: [&str; 23] = [
    "APP_KEY",
    "APP_PREVIOUS_KEYS",
    "AWS_ACCESS_KEY_ID",
    "AWS_SECRET_ACCESS_KEY",
    "AWS_SESSION_TOKEN",
    "DATABASE_URL",
    "OTEL_EXPORTER_OTLP_HEADERS",
    "OTEL_EXPORTER_OTLP_TRACES_HEADERS",
    "PGPASSWORD",
    "REDIS_URL",
    "RESEND_API_KEY",
    "REVERB_APP_KEY",
    "REVERB_APP_SECRET",
    "REVERB_SERVER_TLS_KEY",
    "SENTRY_DSN",
    "SLACK_BOT_TOKEN",
    "SLACK_BOT_USER_OAUTH_TOKEN",
    "SLACK_CLIENT_SECRET",
    "SLACK_SIGNING_SECRET",
    "SSO_CLIENT_ID",
    "SSO_CLIENT_SECRET",
    "TELNYX_API_KEY",
    "TELNYX_KEY",
];

const OWN_PREFIX: &str = "TOLLGATE_";

/// Why a route may not use the key it names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The credential isn't `env:` and the name of a variable.
    NotAReference,
    /// The variable holds one of Tollgate's own secrets.
    OwnSecret {
        /// The variable.
        name: String,
    },
    /// The address isn't `https://`, a plain server name and perhaps a port and a path.
    NotAnAddress,
    /// Nobody named the variable as a model key.
    Unlisted {
        /// The variable.
        name: String,
        /// The server the route would send it to.
        host: String,
    },
    /// The key may not go to that server.
    OtherHost {
        /// The variable.
        name: String,
        /// The server the route would send it to.
        host: String,
        /// The servers it may go to.
        may: Vec<String>,
    },
}

impl Refusal {
    /// What is wrong, in a few words that fit inside a sentence.
    pub fn reason(&self) -> String {
        match self {
            Refusal::NotAReference => "it names no variable to read its key from".to_string(),
            Refusal::OwnSecret { name } => format!("{name} is one of Tollgate's own secrets, never a model key"),
            Refusal::NotAnAddress => "its address isn't https:// and a plain server name".to_string(),
            Refusal::Unlisted { name, .. } => format!("{name} isn't named as a model key on this server"),
            Refusal::OtherHost { name, host, .. } => format!("{name} may not go to {host}"),
        }
    }
}

/// What is wrong, with what to do about it.
impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::NotAReference => {
                f.write_str("Name an environment variable, like env:ANTHROPIC_API_KEY. Keys are never stored.")
            }
            Refusal::OwnSecret { .. } => write!(f, "{}.", self.reason()),
            Refusal::NotAnAddress => {
                f.write_str("Use an https:// address with a plain server name, like https://api.anthropic.com.")
            }
            Refusal::Unlisted { name, host } => write!(
                f,
                "{name} isn't named as a model key on this server. If it is one, whoever runs Tollgate adds {name}={host} to TOLLGATE_MODEL_KEY_HOSTS in .env and starts it again."
            ),
            Refusal::OtherHost { name, host, may } => write!(
                f,
                "{name} may go to {} only, not to {host}. To allow it, whoever runs Tollgate adds {name}={host} to TOLLGATE_MODEL_KEY_HOSTS in .env and starts it again.",
                may.join(" and ")
            ),
        }
    }
}

impl std::error::Error for Refusal {}

/// The variables that hold a model key, each with the servers it may go to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyHosts(Vec<(String, String)>);

impl KeyHosts {
    /// The usual keys with their own providers, and those in `listed`: `NAME=server` pairs
    /// separated by commas, the server in lowercase and with its port unless that is 443. A
    /// variable with several servers is listed once for each.
    ///
    /// Any other entry is dropped without a word, since it may be a key pasted in the wrong
    /// place: using it is refused with the entry that was needed.
    pub fn read(listed: &str) -> KeyHosts {
        let mut pairs: Vec<(String, String)> = USUAL.map(|(name, host)| (name.into(), host.into())).into();
        for entry in listed.split(',') {
            let Some((name, host)) = entry.split_once('=') else {
                continue;
            };
            let (name, host) = (name.trim(), host.trim());
            let lowercase = !host.bytes().any(|b| b.is_ascii_uppercase());
            // A bare word is no server on the internet, and may be a key.
            let server = host.contains('.') || host.contains(':');
            let Some(host) = authority(host).filter(|_| lowercase && server) else {
                continue;
            };
            let pair = (name.to_string(), host);
            if is_variable(name) && !is_own_secret(name) && !pairs.contains(&pair) {
                pairs.push(pair);
            }
        }
        KeyHosts(pairs)
    }

    /// Each variable with a server it may go to.
    pub fn pairs(&self) -> &[(String, String)] {
        &self.0
    }

    /// The variable a route with `credential` reads its key from, if its calls, which go to
    /// `address`, may carry that key.
    pub fn variable<'a>(&self, credential: &'a str, address: &str) -> Result<&'a str, Refusal> {
        let name = credential
            .strip_prefix(REFERENCE)
            .filter(|name| is_variable(name))
            .ok_or(Refusal::NotAReference)?;
        if is_own_secret(name) {
            return Err(Refusal::OwnSecret { name: name.into() });
        }
        let host = host_of(address).ok_or(Refusal::NotAnAddress)?;
        let may: Vec<String> = self
            .0
            .iter()
            .filter(|(listed, _)| listed == name)
            .map(|(_, host)| host.clone())
            .collect();
        if may.contains(&host) {
            Ok(name)
        } else if may.is_empty() {
            Err(Refusal::Unlisted {
                name: name.into(),
                host,
            })
        } else {
            Err(Refusal::OtherHost {
                name: name.into(),
                host,
                may,
            })
        }
    }
}

fn is_variable(name: &str) -> bool {
    name.bytes().next().is_some_and(|b| b.is_ascii_uppercase() || b == b'_')
        && name
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

fn is_own_secret(name: &str) -> bool {
    name.starts_with(OWN_PREFIX) || OWN_SECRETS.contains(&name)
}

/// The server an address names. `None` unless every client reads it the same way: clients
/// disagree over backslashes, user names, escapes and stray spaces, so none may be in it.
fn host_of(address: &str) -> Option<String> {
    if !address.bytes().all(|b| b.is_ascii_graphic() && b != b'\\') {
        return None;
    }
    let rest = address.strip_prefix("https://")?;
    let (server, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    // Calls are made by adding a path, which a query or a fragment would swallow.
    (!path.contains(['?', '#'])).then_some(())?;
    authority(server)
}

/// `server` as a lowercase name with its port, unless that is 443.
fn authority(server: &str) -> Option<String> {
    let (name, port) = match server.split_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (server, None),
    };
    let plain =
        !name.is_empty() && name.len() <= 253 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b));
    let name = plain.then(|| name.to_ascii_lowercase())?;
    let Some(port) = port else { return Some(name) };
    let digits = !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit());
    match digits.then(|| port.parse::<u16>().ok()).flatten()? {
        0 => None,
        443 => Some(name),
        port => Some(format!("{name}:{port}")),
    }
}
