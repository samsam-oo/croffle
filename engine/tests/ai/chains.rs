//! What automatic turns start themselves, end to end: a scheduled run plans
//! its next check and delegates, a report hands on more, and each result
//! still finds its way back. All of it ends after a few steps, while a
//! repeating schedule goes on for as long as it stands. The limits themselves
//! are in `bots_tools.rs`, `schedule_tools.rs`, `notices.rs`, and `jobs.rs`.
//! Nested in `handoffs.rs` for its helpers.

use croffle_engine::config::ApprovalMode;
use serde_json::json;

use super::super::{DAY, Env};
use super::delegation::{
    BRAVO_REPLY, Line, RANGER_BRIEF, asked, delegate, line, pass, receipt, replies, state, texts,
    works,
};
use super::{SCOUT_BRIEF, SCRIBE_BRIEF, bots, crew, handoff, ok_json, prompt_of, quoted};
use crate::fakes::{TOKEN_A, TOKEN_B};
use crate::support::begun;

const LIMITED: &str = "limited";

/// Root and depth of every automatic turn, oldest first.
async fn places(env: &Env) -> Vec<(i64, i16)> {
    sqlx::query_as("SELECT root, depth FROM croffle.turn_chains ORDER BY turn")
        .fetch_all(&env.pool)
        .await
        .expect("read chains")
}

fn create(kind: &str, repeat: &str) -> String {
    let request = json!({"op": "create", "kind": kind, "text": "Look again.",
                         "after_seconds": 3600, "repeat": repeat});
    format!("/schedule {request}")
}

/// A scheduled run sets its next check and delegates a part. Both come back
/// to its chat, as one step after the run.
#[tokio::test(flavor = "multi_thread")]
async fn a_scheduled_turn_plans_its_next_check_and_delegates() {
    let env = Env::start_in(ApprovalMode::Auto).await;
    let ((scout, _), _) = crew(&env).await;
    env.add("prompt", "Watch the release.", -1, "once", None)
        .await;
    let answers = works(
        &env,
        TOKEN_A,
        &[create("reminder", "once"), delegate(scout, SCOUT_BRIEF)],
    )
    .await;
    let check = ok_json(&answers[0])["id"].as_i64().expect("schedule ID");
    let handed = receipt(&answers[1]);
    let root = places(&env).await[0].0;
    assert_eq!(begun(&env.pool, root).await, 2);

    replies(&env, TOKEN_B).await;
    replies(&env, TOKEN_A).await;
    let report = &texts(&env, env.session, "report").await[0];
    assert!(report.ends_with(quoted(BRAVO_REPLY).trim_end()), "{report}");
    assert_eq!(handoff(&env, handed).await.0, "done");
    env.advance(check, 3601).await;
    replies(&env, TOKEN_A).await;
    assert_eq!(
        texts(&env, env.session, "check_back").await,
        ["Look again."]
    );
    assert_eq!(
        places(&env).await,
        [(root, 1), (root, 2), (root, 2), (root, 2)]
    );
    assert_eq!(pass(&env).await, 0);
    env.finish().await;
}

/// The report turn of a job delegates another part of it: the job waits again
/// and its last reply goes up. So does the report turn in the user's chat,
/// where a new tree begins.
#[tokio::test(flavor = "multi_thread")]
async fn report_turns_hand_on_more_and_the_last_reply_goes_up() {
    let env = Env::start_in(ApprovalMode::Auto).await;
    let Line {
        scout,
        scribe,
        ranger,
    } = line(&env).await;
    let root = receipt(&asked(&env, &[delegate(scout.0, SCOUT_BRIEF)]).await[0]);
    receipt(&works(&env, TOKEN_B, &[delegate(scribe.0, SCRIBE_BRIEF)]).await[0]);
    replies(&env, TOKEN_A).await;

    let more = receipt(&works(&env, TOKEN_B, &[delegate(ranger.0, RANGER_BRIEF)]).await[0]);
    let part: (Option<i64>, i16, i64) =
        sqlx::query_as("SELECT root_id, depth, session_id FROM croffle.handoffs WHERE id = $1")
            .bind(more)
            .fetch_one(&env.pool)
            .await
            .expect("read handoff");
    assert_eq!(part, (Some(root), 2, scout.1), "a part of Scout's job");
    replies(&env, TOKEN_B).await;
    assert_eq!(state(&env, root, scout.0).await, "waiting");
    assert!(texts(&env, env.session, "report").await.is_empty());
    replies(&env, TOKEN_B).await;

    let again = receipt(&works(&env, TOKEN_A, &[delegate(scribe.0, SCRIBE_BRIEF)]).await[0]);
    let report = &texts(&env, env.session, "report").await[0];
    assert!(report.ends_with(quoted(BRAVO_REPLY).trim_end()), "{report}");
    let own: Option<i64> = sqlx::query_scalar("SELECT root_id FROM croffle.handoffs WHERE id = $1")
        .bind(again)
        .fetch_one(&env.pool)
        .await
        .expect("read handoff");
    assert_eq!(own, None);
    replies(&env, TOKEN_A).await;
    replies(&env, TOKEN_A).await;
    assert_eq!(texts(&env, env.session, "report").await.len(), 2);
    assert_eq!(state(&env, root, scout.0).await, "done");
    assert_eq!(pass(&env).await, 0);

    let places = places(&env).await;
    let user = places[0].0;
    assert!(places.iter().all(|(root, _)| *root == user), "{places:?}");
    let depths: Vec<i16> = places.iter().map(|(_, depth)| *depth).collect();
    assert_eq!(depths, [1, 2, 2, 3, 3, 1, 2, 2]);
    assert_eq!(begun(&env.pool, user).await, 3, "but for the user's own");
    env.finish().await;
}

/// Two bots that answer each other's messages stop after four, and go on
/// once the user writes again.
#[tokio::test(flavor = "multi_thread")]
async fn messages_back_and_forth_end_after_four_steps() {
    let env = Env::start_in(ApprovalMode::Auto).await;
    let ((scout, _), _) = crew(&env).await;
    let to = |target: i64| {
        [bots(
            &json!({"op": "send", "target": target, "text": "And?"}),
        )]
    };
    for _ in 0..2 {
        assert!(asked(&env, &to(scout)).await[0].0);
        for (token, target) in [(TOKEN_B, env.bot), (TOKEN_A, scout), (TOKEN_B, env.bot)] {
            let answers = works(&env, token, &to(target)).await;
            assert!(answers[0].0, "{answers:?}");
        }
        assert_eq!(
            works(&env, TOKEN_A, &to(scout)).await,
            [(false, LIMITED.to_owned())]
        );
        assert_eq!(pass(&env).await, 0);
    }
    env.finish().await;
}

/// Each run of a repeating schedule has a budget of its own, or the schedule
/// would stop working one day.
#[tokio::test(flavor = "multi_thread")]
async fn a_repeating_schedule_never_uses_up_its_budget() {
    let env = Env::start_in(ApprovalMode::Auto).await;
    let (id, _) = env.add("prompt", "Look around.", -1, "daily", None).await;
    let actions = vec![create("reminder", "once"); 5];
    for run in 0..6 {
        let answers = works(&env, TOKEN_A, &actions).await;
        assert!(answers.iter().all(|(ok, _)| *ok), "run {run}: {answers:?}");
        env.advance(id, DAY).await;
    }
    let places = places(&env).await;
    let turns: Vec<i64> = sqlx::query_scalar("SELECT turn FROM croffle.turn_chains ORDER BY turn")
        .fetch_all(&env.pool)
        .await
        .expect("read turns");
    let alone: Vec<(i64, i16)> = turns.into_iter().map(|turn| (turn, 1)).collect();
    assert_eq!(places, alone, "30 items, each run its own root");
    env.finish().await;
}

/// Runs of schedules make repeating schedules only so many times over.
#[tokio::test(flavor = "multi_thread")]
async fn schedules_made_by_schedules_end() {
    let env = Env::start_in(ApprovalMode::Auto).await;
    let (mut id, _) = env.add("prompt", "Look around.", -1, "daily", None).await;
    let next = [create("prompt", "daily")];
    for _ in 1..4 {
        let answers = works(&env, TOKEN_A, &next).await;
        id = ok_json(&answers[0])["id"].as_i64().expect("schedule ID");
        env.advance(id, 3601).await;
    }
    assert_eq!(
        works(&env, TOKEN_A, &next).await,
        [(false, LIMITED.to_owned())]
    );
    let depths: Vec<i16> = places(&env).await.iter().map(|(_, depth)| *depth).collect();
    assert_eq!(depths, [1, 2, 3, 4]);

    // It still runs, and may end itself.
    env.advance(id, DAY + 3601).await;
    let cancel = format!("/schedule {}", json!({"op": "cancel", "id": id}));
    assert!(works(&env, TOKEN_A, &[cancel]).await[0].0);
    assert_eq!(env.due(id).await, None);
    assert!(prompt_of(&env, "alpha").contains("which repeats until it is cancelled"));
    env.finish().await;
}
