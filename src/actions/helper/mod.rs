//! The setup helper: an AI that answers whoever sets Tollgate up and fills in its forms.
//!
//! It changes nothing. Its answer is text and at most one form, filled in, which the
//! person reads and sends themselves. What it may be told and what it may fill in are the
//! trust core's decisions (`tollgate_core::helper`), and a person's plan or the
//! organization's budget pays for it, as for a run.
//!
//! Someone alone can have their own Claude Code help instead, which they start themselves
//! (`claude_code`). It reads what [`look`] shows it, and what it answers comes in by
//! [`hand_in`], through the same checks.

mod drafts;
mod instructions;
pub mod look;
mod model;

use std::collections::BTreeMap;

use laravel::model::create;
use laravel::time::ToSpan;
use laravel::{cache, db, str};
use serde::Deserialize;
use serde_json::{Map, Value};
use tollgate_core::helper::{TALK_TOKENS, secret_in};
use tollgate_core::ticket;

use crate::models::{HelperCall, HelperMessage, Organization, User};
use drafts::{Draft, Suggestion};
use model::{Asking, Turn};

/// How many of the latest messages the model reads again.
const REMEMBERED: usize = 40;

/// The longest answer someone's Claude Code may hand in, in characters.
const LONGEST: usize = 4000;

/// What a person asks, from the page they are on.
pub struct Question {
    pub text: String,
    pub page: String,
    /// What the form on that page said when it was refused, by field.
    pub errors: BTreeMap<String, String>,
}

/// The conversation `user` has with the helper about `organization`, oldest first.
pub async fn conversation(organization: &Organization, user: &User) -> laravel::Result<Vec<HelperMessage>> {
    HelperMessage::query()
        .filter(HelperMessage::organization_id.eq(organization.id) & HelperMessage::user_id.eq(user.id))
        .order_by(HelperMessage::id.asc())
        .get()
        .await
}

/// Why the helper can't answer now, if it can't, in words for `user`.
pub async fn unavailable(organization: &Organization, user: &User) -> laravel::Result<Option<String>> {
    Ok(model::choose(organization, user).await?.err())
}

/// Forgets the conversation. What it used stays counted.
pub async fn start_over(organization: &Organization, user: &User) -> laravel::Result<()> {
    HelperMessage::query()
        .filter(HelperMessage::organization_id.eq(organization.id) & HelperMessage::user_id.eq(user.id))
        .delete()
        .await?;
    Ok(())
}

/// Asks the helper and keeps both messages, or says why there is no answer and keeps
/// neither. Callers check that the question holds no secret.
pub async fn ask(
    organization: &Organization,
    user: &User,
    question: Question,
) -> laravel::Result<Result<Vec<HelperMessage>, String>> {
    let answered = cache::lock(&format!("helper:{}:{}", organization.id, user.id), 10.minutes())?
        .get(async || answer(organization, user, &question).await)
        .await?;
    Ok(answered.unwrap_or_else(|| Err("The helper is still answering your last question.".into())))
}

async fn answer(
    organization: &Organization,
    user: &User,
    question: &Question,
) -> laravel::Result<Result<Vec<HelperMessage>, String>> {
    let route = match model::choose(organization, user).await? {
        Ok(route) => route,
        Err(why) => return Ok(Err(why)),
    };
    // What the person's Claude Code read and said is between the two of them.
    let mut said = conversation(organization, user).await?;
    said.retain(|message| !message.by_claude_code);
    let talk = said
        .first()
        .map_or_else(|| str::uuid().to_string(), |message| message.talk.clone());
    if used(&talk).await? >= TALK_TOKENS {
        return Ok(Err(
            "This conversation is as long as it can get. Start a new conversation to go on.".into(),
        ));
    }

    let instructions = instructions::write(organization, user, question).await?;
    let asking = Asking {
        organization,
        user,
        talk: &talk,
        route: &route,
        instructions: &instructions,
    };
    let mut turns: Vec<Turn> = said
        .iter()
        .skip(said.len().saturating_sub(REMEMBERED))
        .map(turn)
        .collect();
    turns.push(Turn {
        from_person: true,
        text: question.text.clone(),
    });
    let written: Vec<&str> = said
        .iter()
        .filter(|message| message.from_person)
        .map(|message| message.text.as_str())
        .chain([question.text.as_str()])
        .collect();

    // A suggestion Tollgate refuses goes back once, with the reason.
    let mut told = false;
    let reply = loop {
        let raw = match asking.next(&turns).await? {
            Ok(raw) => raw,
            Err(why) => return Ok(Err(why)),
        };
        let reply = read(organization, user, &raw, &written).await?;
        let Some(why) = reply.refused.as_ref().filter(|_| !told) else {
            break reply;
        };
        told = true;
        turns.push(Turn {
            from_person: false,
            text: raw,
        });
        turns.push(Turn {
            from_person: true,
            text: format!(
                "Tollgate didn't accept that form, and the person hasn't seen it: {why} Answer their message again, with a form that fits or without one."
            ),
        });
    };
    if reply.text.is_empty() {
        return Ok(Err("The AI gave no answer. Ask again.".into()));
    }

    let kept = db::transaction(async |_tx| {
        let asked = create!(HelperMessage {
            organization_id: organization.id,
            user_id: user.id,
            talk: &talk,
            from_person: true,
            text: &question.text,
        })
        .await?;
        let answered = create!(HelperMessage {
            organization_id: organization.id,
            user_id: user.id,
            talk: &talk,
            from_person: false,
            text: &reply.text,
            suggestion: reply.suggestion.as_ref().map(serde_json::to_value).transpose()?,
            draft: reply.draft.as_ref().map(serde_json::to_value).transpose()?,
            refused: reply.refused.clone(),
        })
        .await?;
        Ok(vec![asked, answered])
    })
    .await?;
    Ok(Ok(kept))
}

/// What the person's own Claude Code hands in: its answer, and at most one form it filled in.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    note: String,
    form: Option<String>,
    #[serde(default)]
    fields: Map<String, Value>,
}

/// Puts `answer` on the page of `user`, as the chat's own would be, or says why not. It is
/// never told what they wrote in Claude Code, so what must come from them is theirs to type.
/// Returns the page of the form it filled in, if it filled one in.
pub async fn hand_in(
    organization: &Organization,
    user: &User,
    answer: Answer,
) -> laravel::Result<Result<Option<String>, String>> {
    let note = answer.note.trim();
    if note.is_empty() {
        return Ok(Err("Say something in the note: it is what the person reads.".into()));
    }
    if note.chars().count() > LONGEST {
        return Ok(Err(format!("The note is longer than {LONGEST} characters.")));
    }
    if let Some(kind) = secret_in(note) {
        return Ok(Err(format!("The note holds {kind}. Leave it out.")));
    }
    let unseen = |c: char| c.is_control() && !matches!(c, '\n' | '\t');
    if ticket::inspect(note).has_hidden() || note.chars().any(unseen) {
        return Ok(Err("The note has hidden characters or comments in it.".into()));
    }
    let suggestion = match answer.form {
        Some(form) => Some(Suggestion {
            form,
            fields: answer.fields,
        }),
        None if answer.fields.is_empty() => None,
        None => return Ok(Err("It has fields without a form.".into())),
    };
    let draft = match &suggestion {
        Some(suggestion) => match drafts::draft(organization, user, suggestion, &[]).await? {
            Ok(draft) => Some(draft),
            Err(why) => return Ok(Err(why)),
        },
        None => None,
    };
    create!(HelperMessage {
        organization_id: organization.id,
        user_id: user.id,
        talk: str::uuid().to_string(),
        from_person: false,
        by_claude_code: true,
        text: note,
        suggestion: suggestion.as_ref().map(serde_json::to_value).transpose()?,
        draft: draft.as_ref().map(serde_json::to_value).transpose()?,
    })
    .await?;
    Ok(Ok(draft.map(|draft| draft.href)))
}

/// What the model answered, once Tollgate has read it.
struct Reply {
    text: String,
    /// The form it filled in, if Tollgate accepted it, and what it made of it.
    suggestion: Option<Suggestion>,
    draft: Option<Draft>,
    refused: Option<String>,
}

async fn read(organization: &Organization, user: &User, raw: &str, written: &[&str]) -> laravel::Result<Reply> {
    let (text, suggestion) = drafts::split(raw);
    let (suggestion, draft, refused) = match suggestion {
        None => (None, None, None),
        Some(Err(why)) => (None, None, Some(why)),
        Some(Ok(suggestion)) => match drafts::draft(organization, user, &suggestion, written).await? {
            Ok(draft) => (Some(suggestion), Some(draft), None),
            Err(why) => (None, None, Some(why)),
        },
    };
    let text = match (text.is_empty(), &draft, &refused) {
        (true, Some(_), _) => "Here it is, filled in.".to_string(),
        (true, _, Some(_)) => "I couldn't fill that in the way Tollgate allows.".to_string(),
        _ => text,
    };
    Ok(Reply {
        text,
        suggestion,
        draft,
        refused,
    })
}

/// A kept message as the model reads it again.
fn turn(message: &HelperMessage) -> Turn {
    let form = message
        .suggestion
        .as_ref()
        .map(|suggestion| format!("\n\n{}\n{suggestion}\n```", drafts::FENCE))
        .unwrap_or_default();
    Turn {
        from_person: message.from_person,
        text: format!("{}{form}", message.text),
    }
}

/// The tokens a conversation has used.
async fn used(talk: &str) -> laravel::Result<u64> {
    let calls = HelperCall::query().filter(HelperCall::talk.eq(talk)).get().await?;
    let count = |tokens: Option<i64>| tokens.and_then(|tokens| u64::try_from(tokens).ok()).unwrap_or(0);
    Ok(calls
        .iter()
        .map(|call| count(call.input_tokens).saturating_add(count(call.output_tokens)))
        .fold(0, u64::saturating_add))
}
