//! Signing in with a work account at Microsoft: which answers count, and what one may open.
//!
//! A company registers Tollgate in its own Microsoft, so Microsoft answers for that company
//! alone. It says who someone is. What they may do is said by people, as [`crate::people`]
//! decides.
//!
//! A person is known by the ID Microsoft gave them in the company, never by an address: Microsoft
//! says itself that an address may change hands, and a guest brings theirs from outside.
//!
//! Whoever looks after an app at Microsoft can get answers meant for it about anyone who uses
//! it. So where several people work, one of them alone doesn't choose the app
//! ([`need_for_app`]): they could sign in as the second person everything else waits for.

use std::fmt;

use crate::people::{Need, session_holds};
use crate::solo::People;

/// Where Microsoft signs people in.
pub const SIGN_IN: &str = "https://login.microsoftonline.com";

/// What Microsoft keeps personal accounts under. Anyone can make one, so it is no company's.
pub const PERSONAL: &str = "9188040d-6c67-4c5b-b112-36a304b66dad";

/// What an answer from Microsoft says, once its signature was checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// `iss`: who issued it.
    pub issuer: String,
    /// `tid`: the company the account is in.
    pub company: String,
    /// `aud`: the apps it was issued to.
    pub apps: Vec<String>,
    /// `oid`: the person, the same in every app of the company and for good.
    pub person: String,
    /// `nonce`: the attempt it answers.
    pub nonce: Option<String>,
    /// `exp`, in seconds since the epoch.
    pub expires_at: u64,
}

/// The attempt to sign in that an answer must be for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attempt<'a> {
    /// The ID of the company at Microsoft.
    pub company: &'a str,
    /// The ID Tollgate has in the company's Microsoft.
    pub app: &'a str,
    /// The random value sent with this attempt.
    pub nonce: &'a str,
    /// Now, in seconds since the epoch.
    pub now: u64,
}

/// Why an answer doesn't sign anyone in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnswerRefused {
    /// Another company's Microsoft gave it.
    OtherCompany,
    /// It wasn't given to this Tollgate alone.
    OtherApp,
    /// It doesn't answer this attempt.
    OtherAttempt,
    /// It has expired.
    Expired,
    /// It names nobody.
    NoPerson,
}

impl fmt::Display for AnswerRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            AnswerRefused::OtherCompany => "That account belongs to another company. Use your work account.",
            AnswerRefused::OtherApp => "Microsoft's answer was meant for another app.",
            AnswerRefused::OtherAttempt => "Microsoft answered another attempt. Start again.",
            AnswerRefused::Expired => "Microsoft's answer came too late. Start again.",
            AnswerRefused::NoPerson => "Microsoft didn't say who signed in.",
        })
    }
}

impl std::error::Error for AnswerRefused {}

/// An ID as Microsoft writes them, such as `8eaef023-2b34-4da1-9baa-8bc8c9d6a490`, in small
/// letters. `None` for anything else.
pub fn id(text: &str) -> Option<String> {
    let text = text.trim();
    let parts: Vec<&str> = text.split('-').collect();
    let shaped = parts.iter().map(|part| part.len()).eq([8, 4, 4, 4, 12])
        && parts
            .iter()
            .all(|part| part.bytes().all(|byte| byte.is_ascii_hexdigit()));
    shaped.then(|| text.to_ascii_lowercase())
}

/// Who issues the answers of the company with this ID.
pub fn issuer(company: &str) -> String {
    format!("{SIGN_IN}/{company}/v2.0")
}

/// Why an address leads to no company.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoCompany {
    /// Microsoft knows none there.
    Unknown,
    /// It is where personal accounts are.
    Personal,
}

/// The ID of the company whose answers `text` issues.
pub fn company_of(text: &str) -> Result<String, NoCompany> {
    let company = text
        .strip_prefix(SIGN_IN)
        .and_then(|rest| rest.strip_prefix('/'))
        .and_then(|rest| rest.strip_suffix("/v2.0"))
        .and_then(id)
        .ok_or(NoCompany::Unknown)?;
    if company == PERSONAL {
        return Err(NoCompany::Personal);
    }
    Ok(company)
}

/// Whom `answer` signs in, if it is for `attempt`: the company and the person in it.
pub fn accept(answer: &Answer, attempt: &Attempt<'_>) -> Result<String, AnswerRefused> {
    let company = id(attempt.company).ok_or(AnswerRefused::OtherCompany)?;
    if answer.issuer != issuer(&company) || id(&answer.company).as_ref() != Some(&company) {
        return Err(AnswerRefused::OtherCompany);
    }
    if attempt.app.is_empty() || answer.apps != [attempt.app] {
        return Err(AnswerRefused::OtherApp);
    }
    if attempt.nonce.is_empty() || answer.nonce.as_deref() != Some(attempt.nonce) {
        return Err(AnswerRefused::OtherAttempt);
    }
    if answer.expires_at <= attempt.now {
        return Err(AnswerRefused::Expired);
    }
    let person = id(&answer.person).ok_or(AnswerRefused::NoPerson)?;
    Ok(format!("{company}/{person}"))
}

/// Whether `identity`, as [`accept`] returns it, is a person in `company`.
pub fn speaks_for(company: &str, identity: &str) -> bool {
    !company.is_empty()
        && identity
            .strip_prefix(company)
            .is_some_and(|person| person.starts_with('/'))
}

/// Whose word it takes that the app `asked` lets people in, where `in_force` did until now, in
/// an organization of these `people`.
pub fn need_for_app(in_force: Option<&str>, asked: &str, people: People) -> Need {
    if people.alone() || in_force == Some(asked) {
        Need::OnePerson
    } else {
        Need::SecondPerson
    }
}

/// The account of someone who is signed in, and wants to come in through Microsoft from now on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Account {
    /// Whether they belong to the organization whose Microsoft it is.
    pub belongs: bool,
    /// Whether they belong to another one as well.
    pub elsewhere: bool,
    /// Whether they come in through Microsoft or an identity provider already.
    pub vouched_for: bool,
    /// Whether that person at Microsoft opens another account here.
    pub taken: bool,
}

/// Why an account isn't connected to a person at Microsoft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectRefused {
    /// It isn't in the organization whose Microsoft it is.
    NotHere,
    /// It is in another organization too, which that Microsoft doesn't speak for.
    Elsewhere,
    /// It is connected.
    Connected,
    /// The person at Microsoft opens another account.
    Taken,
}

impl fmt::Display for ConnectRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ConnectRefused::NotHere => "This Microsoft belongs to an organization you aren't in.",
            ConnectRefused::Elsewhere => {
                "You belong to another organization here as well, and your company's Microsoft doesn't speak for that \
                 one. Keep your password."
            }
            ConnectRefused::Connected => "You sign in somewhere else already.",
            ConnectRefused::Taken => "That Microsoft account opens another account here.",
        })
    }
}

impl std::error::Error for ConnectRefused {}

/// Whether `account` may be opened through Microsoft from now on.
pub fn may_connect(account: Account) -> Result<(), ConnectRefused> {
    if account.vouched_for {
        return Err(ConnectRefused::Connected);
    }
    if !account.belongs {
        return Err(ConnectRefused::NotHere);
    }
    if account.elsewhere {
        return Err(ConnectRefused::Elsewhere);
    }
    if account.taken {
        return Err(ConnectRefused::Taken);
    }
    Ok(())
}

/// The account someone at Microsoft opens is in another organization by now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InAnother;

impl fmt::Display for InAnother {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(
            "Their account here is in another organization, and your company's Microsoft doesn't speak for that one.",
        )
    }
}

impl std::error::Error for InAnother {}

/// Whether someone who came from Microsoft may get a role with the account they have here.
/// `elsewhere` is whether it belongs to another organization.
pub fn may_come_in(elsewhere: bool) -> Result<(), InAnother> {
    if elsewhere { Err(InAnother) } else { Ok(()) }
}

/// Whether someone new may get an account with a password. `allowed` is what whoever runs
/// Tollgate says about passwords. It counts once someone in charge comes in without one, and
/// never closes a password somebody still needs.
pub fn gives_passwords(allowed: bool, in_charge_without: bool) -> bool {
    allowed || !in_charge_without
}

/// Turning it off would leave nobody in charge with a way in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocksOut;

impl fmt::Display for LocksOut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(
            "Every chief engineer here gets in only through Microsoft. Someone in charge needs a password first.",
        )
    }
}

impl std::error::Error for LocksOut {}

/// Whether someone's password opens their account again once signing in through Microsoft is
/// turned off. Only if Microsoft vouched for them within the `hours` a sign-in holds: someone
/// whose account was closed there must not get back in with the password they once had.
/// `vouched` and `now` are in seconds.
pub fn password_returns(has_password: bool, vouched: Option<u64>, now: u64, hours: u64) -> bool {
    has_password && session_holds(vouched, now, hours)
}

/// Whether signing in through Microsoft may be turned off, with so many people in charge whose
/// password opens their account afterwards.
pub fn may_turn_off(in_charge_with_a_password: u64) -> Result<(), LocksOut> {
    if in_charge_with_a_password == 0 {
        return Err(LocksOut);
    }
    Ok(())
}
