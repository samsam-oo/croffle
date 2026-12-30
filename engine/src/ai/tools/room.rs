//! `/room call <bot id> [<bot id>...]` or `/room call all`: a bot that alone
//! answers the user's message in a group chat, or alone takes an automatic
//! turn there, brings other members in to answer it too, without writing a
//! mention.
//!
//! A call takes no brief and starts nothing by itself. It is checked at
//! once and kept in the running turn's [`Calls`]; only when the turn's reply
//! is stored does [`Chat`](crate::chat::Chat) start one turn of each called
//! member, which reads the same message or prompt and that reply. Another
//! call of the same turn adds members.
//!
//! An accepted call is logged as an `ai_tool` event `/room call` with the ID
//! of each bot it names, `all` resolved, and a `result` `ok`. A refused one
//! calls nobody: it is logged as `/room call` alone and an `error` with a
//! fault code, and answered with the reason, so that the caller can go on.

use std::str::SplitWhitespace;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};

use super::{Context, answer, logged, record};
use crate::Fault;
use crate::auth::{Auth, Kind};
use crate::chat::room;

/// How the agent's `croffle` tool uses `/room`.
pub(super) const HELP: &str = "/room call <bot id> [<bot id>...], or /room call all for everyone \
else, brings other participants of this group chat in to answer the same message, or in a turn \
Croffle started its note, too, once each, right after your finished reply; it is plain words, not \
JSON. It takes no brief: they see that message or note and your whole reply. Another call in the \
same turn adds participants. It answers {\"called\":[{\"bot_id\":n,\"name\":s}]}, everyone called \
in this turn so far, and \
\"refused\":\"<reason>\" beside it when this call added nobody. It works only in a group chat, in \
a turn that you alone answer.";

const LOGGED: &str = "/room call";

/// The members a running turn called, in order, each once. The turn owns
/// it; without one, a turn may call nobody.
#[derive(Debug, Default)]
pub struct Calls(Mutex<Vec<i64>>);

impl Calls {
    /// The members called so far.
    pub fn called(&self) -> Vec<i64> {
        self.lock().clone()
    }

    fn add(&self, bots: &[i64]) {
        let mut called = self.lock();
        for bot in bots {
            if !called.contains(bot) {
                called.push(*bot);
            }
        }
    }

    fn lock(&self) -> MutexGuard<'_, Vec<i64>> {
        // The list stays consistent even if a holder panicked.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The words after `/room call` of such an action.
pub(super) fn call(action: &str) -> Option<SplitWhitespace<'_>> {
    let mut words = action.split_whitespace();
    (words.next() == Some("/room") && words.next() == Some("call")).then_some(words)
}

/// Runs `/room call` with `words`. A call that is not allowed or names
/// anyone but other members is refused as a whole, with a reason in the
/// answer rather than a fault.
pub(super) async fn execute(
    context: &Context<'_>,
    words: SplitWhitespace<'_>,
) -> Result<String, Fault> {
    Auth::new(context.pool.clone())
        .check(context.device, Kind::Device)
        .await?;
    let others = room::others(context.pool, context.session, context.bot).await?;
    let (calls, bots) = match check(context, others.as_deref(), words) {
        Ok(checked) => checked,
        Err((fault, reason)) => {
            logged(context, LOGGED).await?;
            record(context, context.device, 0, Err(fault)).await?;
            let mut refused = called(context.calls, others.as_deref());
            refused["refused"] = reason.into();
            return answer(refused);
        }
    };
    let ids: String = bots.iter().map(|bot| format!(" {bot}")).collect();
    logged(context, &format!("{LOGGED}{ids}")).await?;
    calls.add(&bots);
    record(context, context.device, 0, Ok("ok")).await?;
    answer(called(Some(calls), others.as_deref()))
}

/// Where the turn keeps its calls and whom `words` call among `others`, the
/// caller's fellow members; or why nobody is called.
fn check<'a>(
    context: &Context<'a>,
    others: Option<&[(i64, String)]>,
    words: SplitWhitespace<'_>,
) -> Result<(&'a Calls, Vec<i64>), (Fault, String)> {
    let Some(others) = others else {
        return Err((
            Fault::Forbidden,
            "This is a direct chat: nobody else is here to call.".to_owned(),
        ));
    };
    let Some(calls) = context.calls else {
        return Err((
            Fault::Forbidden,
            "Only a bot that alone answers a message may call others, and in this turn you do \
             not. Answer for yourself."
                .to_owned(),
        ));
    };
    let bots = named(context.bot, others, words).map_err(|reason| (Fault::Invalid, reason))?;
    Ok((calls, bots))
}

/// The distinct members `words` name: `all` of `others`, or each by its ID.
fn named(
    caller: i64,
    others: &[(i64, String)],
    words: SplitWhitespace<'_>,
) -> Result<Vec<i64>, String> {
    if words.clone().eq(["all"]) {
        return Ok(others.iter().map(|(id, _)| *id).collect());
    }
    let mut bots = Vec::new();
    for word in words {
        let Ok(bot) = word.parse::<i64>() else {
            bots.clear();
            break;
        };
        if bot == caller {
            return Err(format!(
                "bot_id {bot} is you. Nobody was added: call only other participants."
            ));
        }
        if !others.iter().any(|(id, _)| *id == bot) {
            return Err(format!(
                "bot_id {bot} is no participant of this group chat. Nobody was added: use the \
                 ids of the participants line."
            ));
        }
        if !bots.contains(&bot) {
            bots.push(bot);
        }
    }
    if bots.is_empty() {
        return Err(
            "Give the ids of one or more other participants, separated by spaces, or only all. \
             Nobody was added."
                .to_owned(),
        );
    }
    Ok(bots)
}

/// The answer that names everyone `calls` holds.
fn called(calls: Option<&Calls>, others: Option<&[(i64, String)]>) -> Value {
    let bots = calls.map(Calls::called).unwrap_or_default();
    let others = others.unwrap_or_default();
    let called: Vec<Value> = bots
        .iter()
        .filter_map(|bot| others.iter().find(|(id, _)| id == bot))
        .map(|(id, name)| json!({"bot_id": id, "name": name}))
        .collect();
    json!({ "called": called })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named_in(action: &str) -> Result<Vec<i64>, String> {
        let others = [(3, "Bea".to_owned()), (4, "Cy".to_owned())];
        named(1, &others, call(action).expect("a call"))
    }

    #[test]
    fn a_call_names_other_members_by_id_or_all() {
        assert_eq!(named_in("/room call all"), Ok(vec![3, 4]));
        assert_eq!(named_in("/room call 4 3\n4"), Ok(vec![4, 3]));
        for (refused, reason) in [
            ("/room call", "separated by spaces"),
            ("/room call Bea", "separated by spaces"),
            ("/room call 3 all", "separated by spaces"),
            ("/room call 3,4", "separated by spaces"),
            ("/room call 3 1", "bot_id 1 is you"),
            ("/room call 3 9", "bot_id 9 is no participant"),
        ] {
            let answer = named_in(refused).expect_err(refused);
            assert!(answer.contains(reason), "{refused}: {answer}");
        }
        for other in ["/room", "/room list", "/roomcall 3", "please /room call 3"] {
            assert!(call(other).is_none(), "{other}");
        }
    }
}
