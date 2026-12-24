//! People's own ChatGPT plans: connecting one, keeping its sign-in fresh, counting what
//! Tollgate uses of it and letting it go. Whether a sign-in counts, whether a run may use
//! a plan and when a limit stops it are the trust core's decisions
//! (`tollgate_core::plan`); this module keeps the books.

use std::collections::BTreeMap;
use std::fmt;

use laravel::cache;
use laravel::db::col;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::str;
use laravel::time::ZonedDateTime;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tollgate_core::plan::{self, Allowance, SignIn, Standing};
use tollgate_core::routing::Usage;

use crate::actions::{journal, restorations};
use crate::integrations::chatgpt::{self, Renewal, Tokens};
use crate::models::{AgentRun, ChatgptAccount, GatewayRequest, HelperCall, ReviewerRun, User};

/// How long a person has to finish signing in.
const ATTEMPT_SECONDS: i64 = 15 * 60;

/// How long before it ends an access token is renewed. Tokens last an hour.
const RENEW_BEFORE_SECONDS: i64 = 5 * 60;

/// The address OpenAI sends people back to when Tollgate isn't on their own computer.
/// Nothing answers there: they copy the address and paste it into Tollgate.
const NOBODY_LISTENS: &str = "http://127.0.0.1:1455";

/// A sign-in under way, kept in the person's session. The verifier never leaves the
/// server, so a code is worthless without this session.
#[derive(Clone, Serialize, Deserialize)]
pub struct Attempt {
    pub user_id: u64,
    pub state: String,
    pub nonce: String,
    verifier: String,
    pub redirect_uri: String,
    /// The registration signing in again, or `None` to register.
    client_id: Option<String>,
    host_id: String,
    started_at: i64,
}

impl Attempt {
    /// Starts signing `user` in from the page at `origin`. Signs in again to the account
    /// connected before, unless `another` asks for a different one.
    pub async fn begin(user: &User, origin: &str, another: bool) -> laravel::Result<Attempt> {
        let known = account(user.id).await?;
        let base = loopback(origin).unwrap_or_else(|| NOBODY_LISTENS.to_string());
        Ok(Attempt {
            user_id: user.id,
            state: str::random(43),
            nonce: str::random(43),
            verifier: str::random(64),
            redirect_uri: format!("{base}{}", chatgpt::CALLBACK_PATH),
            client_id: known
                .as_ref()
                .filter(|_| !another)
                .map(|account| account.client_id.clone()),
            host_id: known.map_or_else(|| format!("urn:uuid:{}", str::uuid()), |account| account.host_id),
            started_at: now(),
        })
    }

    /// The next try, once OpenAI issued `client_id` but refused the code that came with
    /// it. OpenAI asks apps to keep that ID and sign in with it.
    fn again(&self, client_id: String) -> Attempt {
        Attempt {
            state: str::random(43),
            nonce: str::random(43),
            verifier: str::random(64),
            client_id: Some(client_id),
            started_at: now(),
            ..self.clone()
        }
    }

    /// Where the person signs in.
    pub fn url(&self) -> String {
        chatgpt::authorize_url(
            self.client_id.as_deref(),
            &self.host_id,
            &self.redirect_uri,
            &self.state,
            &self.nonce,
            &self.verifier,
        )
    }

    /// Whether OpenAI sends the person straight back to Tollgate.
    pub fn returns_here(&self) -> bool {
        !self.redirect_uri.starts_with(NOBODY_LISTENS)
    }

    pub fn expired(&self) -> bool {
        now() - self.started_at > ATTEMPT_SECONDS
    }
}

/// Seconds since the epoch.
fn now() -> i64 {
    laravel::now().timestamp().as_second()
}

/// Where a page served from this computer can be sent back to: the same port on
/// `127.0.0.1`, the only host OpenAI accepts. `None` for a page served from elsewhere.
fn loopback(origin: &str) -> Option<String> {
    let authority = origin.strip_prefix("http://")?;
    let (host, port) = authority.split_once(':').unwrap_or((authority, "80"));
    (matches!(host, "127.0.0.1" | "localhost") && port.parse::<u16>().is_ok())
        .then(|| format!("http://127.0.0.1:{port}"))
}

/// How a sign-in ended.
pub enum Completed {
    Connected,
    /// Tollgate is registered now, and the person must pass by OpenAI once more.
    Again(Box<Attempt>),
}

/// Finishes `attempt` with the address OpenAI sent the person back to. Returns why the
/// plan wasn't connected, in words for the person, if it wasn't.
pub async fn complete(user: &User, attempt: &Attempt, address: &str) -> laravel::Result<Result<Completed, String>> {
    let answer = chatgpt::query(address);
    let value = |name: &str| answer.get(name).map(String::as_str).filter(|value| !value.is_empty());
    if attempt.user_id != user.id || value("state") != Some(&attempt.state) {
        return Ok(Err("That address belongs to another sign-in. Start again.".into()));
    }
    if attempt.expired() {
        return Ok(Err("The sign-in took too long. Start again.".into()));
    }
    if value("iss").is_some_and(|issuer| issuer != plan::ISSUER) {
        return Ok(Err(plan::SignInRefused::OtherIssuer.to_string()));
    }
    if let Some(error) = value("error") {
        return Ok(Err(not_allowed(error)));
    }
    let Some(code) = value("code") else {
        return Ok(Err("That address has no sign-in code in it.".into()));
    };
    // Only a registration may bring a client ID of its own.
    let client_id = match (&attempt.client_id, value("client_id")) {
        (Some(known), None) => known.clone(),
        (Some(known), Some(given)) if known == given => known.clone(),
        (None, Some(issued)) => issued.to_string(),
        _ => return Ok(Err("ChatGPT did not finish registering Tollgate. Start again.".into())),
    };

    let tokens = match chatgpt::exchange(&client_id, code, &attempt.verifier, &attempt.redirect_uri).await? {
        Ok(tokens) => tokens,
        // Only after registering, so it happens once.
        Err(why) if why == chatgpt::INVALID_GRANT && attempt.client_id.is_none() => {
            return Ok(Ok(Completed::Again(Box::new(attempt.again(client_id)))));
        }
        Err(why) => return Ok(Err(format!("OpenAI did not accept the sign-in ({why}). Start again."))),
    };
    let Some((identity, email)) = (match &tokens.id {
        Some(id_token) => chatgpt::identity(id_token).await?,
        None => None,
    }) else {
        return Ok(Err("The sign-in was not signed by OpenAI.".into()));
    };
    let known = account(user.id).await?;
    let subject = known
        .as_ref()
        .filter(|_| attempt.client_id.is_some())
        .map(|account| account.subject.clone());
    let sign_in = SignIn {
        client_id: &client_id,
        nonce: &attempt.nonce,
        subject: subject.as_deref(),
        now: u64::try_from(now()).unwrap_or_default(),
    };
    if let Err(refused) = plan::accept(&identity, &sign_in, tokens.scope.as_deref().unwrap_or_default()) {
        return Ok(Err(refused.to_string()));
    }

    let expires_at = laravel::now() + tokens.expires_in.max(0).seconds();
    match known {
        Some(mut account) => {
            // Signing in again replaces this sign-in, so the old one is ended first.
            if let Some(old) = account.refresh_token.as_ref().map(|token| token.to_string()) {
                chatgpt::revoke(&account.client_id, &old).await;
            }
            update!(account {
                client_id,
                subject: identity.subject,
                email,
                access_token: Some(tokens.access),
                refresh_token: Some(tokens.refresh),
                expires_at: Some(expires_at),
                connected_at: Some(laravel::now()),
                notice: None::<String>,
            })
            .await?;
        }
        None => {
            create!(ChatgptAccount {
                user_id: user.id,
                client_id,
                subject: identity.subject,
                host_id: &attempt.host_id,
                email,
                access_token: Some(tokens.access),
                refresh_token: Some(tokens.refresh),
                expires_at: Some(expires_at),
                connected_at: Some(laravel::now()),
            })
            .await?;
        }
    }
    Ok(Ok(Completed::Connected))
}

/// What to tell a person whom ChatGPT sent back with `error` instead of a code.
///
/// ChatGPT shows someone whose plan can't be used in other apps a page they can only
/// cancel, and that comes back like any other no.
fn not_allowed(error: &str) -> String {
    if error == "access_denied" {
        return "Nothing was connected, because the sign-in was not allowed at ChatGPT. If ChatGPT said that a \
                permission is unavailable, OpenAI does not let this account's plan or workspace be used in other apps. \
                Another workspace, a different plan or an API key can work."
            .into();
    }
    let code = if chatgpt::is_code(error) {
        format!(" ({error})")
    } else {
        String::new()
    };
    format!("ChatGPT refused the sign-in{code}, so nothing was connected.")
}

/// The person's account, connected or not, if they ever connected one.
pub async fn account(user_id: u64) -> laravel::Result<Option<ChatgptAccount>> {
    ChatgptAccount::first_where(ChatgptAccount::user_id.eq(user_id)).await
}

/// Whether the person has a plan a run could use now.
pub async fn standing(user_id: u64) -> laravel::Result<Standing> {
    let Some(account) = account(user_id).await? else {
        return Ok(Standing::NotConnected);
    };
    Ok(account.standing(week_used(user_id).await?))
}

/// The tokens Tollgate used of the person's plan in the last seven days.
pub async fn week_used(user_id: u64) -> laravel::Result<u64> {
    let now = laravel::now();
    used_between(user_id, now.clone() - i64::from(plan::WEEK_DAYS).days(), now).await
}

/// The tokens Tollgate used of the person's plan after `since`, up to `until`: their
/// runs' and what they asked the setup helper.
pub async fn used_between(user_id: u64, since: ZonedDateTime, until: ZonedDateTime) -> laravel::Result<u64> {
    let runs: Option<i64> = GatewayRequest::query()
        .filter(
            GatewayRequest::plan_user_id.eq(user_id)
                & GatewayRequest::created_at.gt(since.clone())
                & GatewayRequest::created_at.le(until.clone()),
        )
        .sum(GatewayRequest::plan_tokens)
        .await?;
    let helper: Option<i64> = HelperCall::query()
        .filter(HelperCall::user_id.eq(user_id) & HelperCall::created_at.gt(since) & HelperCall::created_at.le(until))
        .sum(HelperCall::plan_tokens)
        .await?;
    let count = |used: Option<i64>| used.and_then(|used| u64::try_from(used).ok()).unwrap_or(0);
    Ok(count(runs).saturating_add(count(helper)))
}

/// The tokens a run's agent, or the reviewer `reviewer`, has used of the plan.
async fn run_used(run_id: u64, reviewer: Option<u64>) -> laravel::Result<u64> {
    let used: Option<i64> = GatewayRequest::query()
        .filter(sent_by(run_id, reviewer))
        .sum(GatewayRequest::plan_tokens)
        .await?;
    Ok(used.and_then(|used| u64::try_from(used).ok()).unwrap_or(0))
}

/// The tokens each of `runs`' agents used of its requester's own plan. Runs the
/// organization paid for aren't in it.
pub async fn used_by_runs(runs: &[u64]) -> laravel::Result<BTreeMap<u64, i64>> {
    #[derive(laravel::db::FromRow)]
    struct Used {
        agent_run_id: i64,
        tokens: Option<i64>,
    }
    let used: Vec<Used> = laravel::db::table("gateway_requests")
        .select(("agent_run_id", col("plan_tokens").sum().alias("tokens")))
        .filter(
            col("agent_run_id").is_in(runs.to_vec())
                & col("reviewer_run_id").is_null()
                & !col("plan_user_id").is_null(),
        )
        .group_by(["agent_run_id"])
        .get()
        .await?;
    Ok(used
        .into_iter()
        .filter_map(|row| Some((u64::try_from(row.agent_run_id).ok()?, row.tokens.unwrap_or(0))))
        .collect())
}

fn sent_by(run_id: u64, reviewer: Option<u64>) -> laravel::db::Condition {
    let sent = GatewayRequest::agent_run_id.eq(run_id) & GatewayRequest::refused.is_null();
    match reviewer {
        Some(id) => sent & GatewayRequest::reviewer_run_id.eq(id),
        None => sent & GatewayRequest::reviewer_run_id.is_null(),
    }
}

/// What the plan of the run's requester still allows its agent, or the reviewer
/// `reviewer`, whose own limit is `run_limit`.
pub async fn allowance(run: &AgentRun, reviewer: Option<u64>, run_limit: u64) -> laravel::Result<Allowance> {
    let account = account(run.requested_by_id).await?;
    Ok(Allowance {
        run_used: run_used(run.id, reviewer).await?,
        run_limit,
        week_used: week_used(run.requested_by_id).await?,
        week_limit: account.and_then(|account| account.week_limit()),
    })
}

/// The tokens to count for a call that reported `usage`.
pub async fn charge(run_id: u64, reviewer: Option<u64>, run_limit: u64, usage: Option<Usage>) -> laravel::Result<i64> {
    let used = match usage {
        Some(_) => 0,
        None => run_used(run_id, reviewer).await?,
    };
    Ok(i64::try_from(plan::charge(usage, used, run_limit)).unwrap_or(i64::MAX))
}

/// Counts what a settled agent or reviewer used. A call still under way when it was
/// stopped counts as all it had left, until the call ends and says otherwise.
pub async fn settle(run: &AgentRun, reviewer: Option<&ReviewerRun>, run_limit: u64) -> laravel::Result<()> {
    let id = reviewer.map(|reviewer| reviewer.id);
    let under_way = GatewayRequest::query()
        .filter(sent_by(run.id, id) & GatewayRequest::plan_tokens.is_null())
        .get()
        .await?;
    for mut request in under_way {
        let left = charge(run.id, id, run_limit, None).await?;
        update!(request {
            plan_tokens: Some(left)
        })
        .await?;
    }
    let mut entry = json!({ "tokens": run_used(run.id, id).await?, "limit": run_limit });
    if let Some(reviewer) = reviewer {
        entry["reviewer"] = json!(reviewer.name);
    }
    journal::record(run, "plan.settled", entry).await?;
    Ok(())
}

/// The person's access token, renewed first if it is about to end. `Err` says why there
/// is none.
///
/// A refresh token works once, so renewals of one account take turns: whoever waited
/// finds the token the first one stored.
pub async fn access_token(user_id: u64) -> laravel::Result<Result<String, NoToken>> {
    let Some(account) = account(user_id).await? else {
        return Ok(Err(NoToken::NotConnected));
    };
    if let Some(token) = fresh(&account) {
        return Ok(Ok(token));
    }
    cache::lock(&format!("chatgpt-account:{}", account.id), 90.seconds())?
        .block(60.seconds())
        .get(async || {
            let Some(mut account) = ChatgptAccount::find(account.id).await? else {
                return Ok(Err(NoToken::NotConnected));
            };
            if let Some(token) = fresh(&account) {
                return Ok(Ok(token));
            }
            if !restorations::acts().await? {
                return Ok(Err(NoToken::Waits));
            }
            let Some(refresh) = account.refresh_token.as_ref().map(|token| token.to_string()) else {
                return Ok(Err(NoToken::SignInAgain));
            };
            match chatgpt::renew(&account.client_id, &refresh).await {
                Renewal::Renewed(tokens) => {
                    let token = tokens.access.clone();
                    keep(&mut account, tokens).await?;
                    Ok(Ok(token))
                }
                Renewal::SignInAgain => {
                    update!(account {
                        access_token: None::<String>,
                        refresh_token: None::<String>,
                        expires_at: None::<laravel::time::Timestamp>,
                    })
                    .await?;
                    Ok(Err(NoToken::SignInAgain))
                }
                Renewal::Unavailable => Ok(Err(NoToken::NotNow)),
            }
        })
        .await
}

/// Why there is no access token to a person's plan. It reads as a run's agent sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoToken {
    NotConnected,
    SignInAgain,
    /// OpenAI couldn't be asked, so it may work in a while.
    NotNow,
    /// Tollgate was put back from a backup, and may not be the one in use.
    Waits,
}

impl fmt::Display for NoToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            NoToken::NotConnected => "Whoever started this run has disconnected their ChatGPT plan.",
            NoToken::SignInAgain => "Whoever started this run must sign in to ChatGPT again.",
            NoToken::NotNow => "OpenAI could not renew the ChatGPT sign-in just now.",
            NoToken::Waits => restorations::WAITS,
        })
    }
}

fn fresh(account: &ChatgptAccount) -> Option<String> {
    let soon = (laravel::now() + RENEW_BEFORE_SECONDS.seconds()).timestamp();
    account.refresh_token.as_ref()?;
    account
        .expires_at
        .filter(|expires_at| *expires_at > soon)
        .and(account.access_token.as_ref())
        .map(|token| token.to_string())
}

async fn keep(account: &mut ChatgptAccount, tokens: Tokens) -> laravel::Result<()> {
    update!(account {
        access_token: Some(tokens.access),
        refresh_token: Some(tokens.refresh),
        expires_at: Some(laravel::now() + tokens.expires_in.max(0).seconds()),
    })
    .await?;
    Ok(())
}

/// Keeps what OpenAI said about the plan where its owner sees it: why it refused a call,
/// or `None` once one works. A sign-in OpenAI rejects is renewed before the next call.
pub async fn heard(user_id: u64, notice: Option<&'static str>, rejected: bool) -> laravel::Result<()> {
    let Some(mut account) = account(user_id).await? else {
        return Ok(());
    };
    if account.notice.as_deref() != notice {
        update!(account { notice }).await?;
    }
    if rejected {
        update!(account {
            expires_at: Some(laravel::now())
        })
        .await?;
    }
    Ok(())
}

/// Ends the sign-in at OpenAI and deletes its tokens. The registration is kept, as OpenAI
/// asks, for signing in again. Returns whether OpenAI confirmed that the sign-in ended.
pub async fn disconnect(mut account: ChatgptAccount) -> laravel::Result<bool> {
    let refresh = account.refresh_token.as_ref().map(|token| token.to_string());
    let confirmed = match &refresh {
        Some(token) => chatgpt::revoke(&account.client_id, token).await,
        None => true,
    };
    update!(account {
        access_token: None::<String>,
        refresh_token: None::<String>,
        expires_at: None::<laravel::time::Timestamp>,
        connected_at: None::<laravel::time::Timestamp>,
        notice: None::<String>,
    })
    .await?;
    Ok(confirmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_page_on_this_computer_is_returned_to() {
        assert_eq!(
            loopback("http://localhost:8000").as_deref(),
            Some("http://127.0.0.1:8000")
        );
        assert_eq!(
            loopback("http://127.0.0.1:3000").as_deref(),
            Some("http://127.0.0.1:3000")
        );
        assert_eq!(loopback("http://localhost").as_deref(), Some("http://127.0.0.1:80"));
        for elsewhere in [
            "https://localhost:8000",
            "https://tollgate.example.com",
            "http://localhost.evil.test:8000",
            "http://localhost:8000@evil.test",
            "http://127.0.0.1.evil.test",
        ] {
            assert_eq!(loopback(elsewhere), None, "{elsewhere}");
        }
    }
}
