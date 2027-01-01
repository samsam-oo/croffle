//! A single dispatcher per workspace. Remove an intent before sending it:
//! an ambiguous reply must never cause a second start, prompt or decision.
use super::{
    ApprovalMode, Fault, Hub, PgPool, Step, changed, dispatch, escalate, guard, settings, text,
};
use futures_util::{StreamExt, stream};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use std::time::Duration;

pub async fn recover(pool: &PgPool) -> Result<(), Fault> {
    sqlx::query("UPDATE croffle.acp_sessions SET state='failed',result='engine_restarted: interrupted_unknown; work may have executed; inspect results, never resend automatically',ended_at=now(),updated_at=now(),
        pending=NULL,dispatch=NULL,queued='{}',wake=(state<>'stopping'),wake_turn=NULL WHERE ended_at IS NULL")
        .execute(pool).await?;
    Ok(())
}

pub async fn worker(pool: PgPool, nodes: Hub) {
    loop {
        if let Err(fault) = pass(&pool, &nodes).await {
            tracing::warn!(acp.fault = fault.code(), "coding worker pass failed");
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

pub async fn pass(pool: &PgPool, nodes: &Hub) -> Result<(), Fault> {
    let ids: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM croffle.acp_sessions WHERE ended_at IS NULL ORDER BY id",
    )
    .fetch_all(pool)
    .await?;
    stream::iter(ids)
        .for_each_concurrent(3, |id| async move {
            if let Err(fault) = advance(pool, nodes, id).await {
                tracing::warn!(
                    acp.id = id,
                    acp.fault = fault.code(),
                    "coding worker interrupted"
                );
                if let Ok(mut tx) = pool.begin().await
                    && end(&mut tx, id, "failed", "interrupted").await.is_ok()
                    && tx.commit().await.is_ok()
                {
                    changed(pool);
                }
            }
        })
        .await;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Worker {
    node_id: i64,
    bot_id: i64,
    device_id: i64,
    worker_key: String,
    manual: bool,
    state: String,
    dispatch: Option<Value>,
    waiting_start: bool,
    expired: bool,
    orphan: bool,
    unanswered: bool,
}
impl Worker {
    async fn send(&self, pool: &PgPool, nodes: &Hub, mut action: Value) -> Result<Value, Fault> {
        action["id"] = self.worker_key.as_str().into();
        nodes
            .acp(pool, self.device_id, self.bot_id, self.node_id, action)
            .await
    }
}

async fn advance(pool: &PgPool, nodes: &Hub, id: i64) -> Result<(), Fault> {
    let mut tx = pool.begin().await?;
    let Some(w)=sqlx::query_as::<_,Worker>("SELECT node_id,bot_id,device_id,worker_key,manual,state,
        CASE WHEN dispatch->>'op'='start' THEN dispatch || jsonb_build_object('folder',folder,'task',task) ELSE dispatch END AS dispatch,
        coalesce(pending->>'kind'='start',false) AS waiting_start,
        (created_at<now()-interval '24 hours' OR (pending IS NOT NULL AND updated_at<now()-interval '1 hour')) AS expired,
        NOT EXISTS (SELECT 1 FROM croffle.bots b JOIN croffle.devices d ON d.id=a.device_id AND d.kind='device'
                    JOIN croffle.node_grants g ON g.node_id=a.node_id AND g.scopes & 3=3 AND (g.bot_ids IS NULL OR a.bot_id=ANY(g.bot_ids))
                    WHERE b.id=a.bot_id) AS orphan,
        ((wake_turn IS NOT NULL AND NOT EXISTS(SELECT 1 FROM croffle.sessions s WHERE s.id=a.chat_id AND s.ai_turn=a.wake_turn))
            OR updated_at<now()-interval '2 minutes') AS unanswered
        FROM croffle.acp_sessions a WHERE id=$1 AND ended_at IS NULL FOR UPDATE")
        .bind(id).fetch_optional(&mut *tx).await? else {return Ok(())};
    let stopping = w.state == "stopping";
    if stopping || w.expired || w.orphan {
        tx.rollback().await?;
        let stopped = w.waiting_start
            || w.send(pool, nodes, json!({"op":"stop"}))
                .await
                .is_ok_and(|v| v == json!({}));
        let mut tx = pool.begin().await?;
        let reason = if !stopped {
            "link_lost"
        } else if w.expired {
            "time_limit"
        } else if w.orphan {
            "access_revoked"
        } else {
            "request"
        };
        end(
            &mut tx,
            id,
            if stopped && stopping {
                "stopped"
            } else {
                "failed"
            },
            reason,
        )
        .await?;
        tx.commit().await?;
        changed(pool);
        return Ok(());
    }
    if w.waiting_start {
        return Ok(());
    }
    if w.state == "bot_question" && w.unanswered {
        escalate(&mut tx, id).await?;
        tx.commit().await?;
        changed(pool);
        return Ok(());
    }
    if w.dispatch.is_some() {
        sqlx::query("UPDATE croffle.acp_sessions SET dispatch=NULL,state='running',updated_at=now() WHERE id=$1").bind(id).execute(&mut *tx).await?;
        tx.commit().await?;
        changed(pool);
    } else {
        tx.rollback().await?;
    }
    let action = w.dispatch.clone().unwrap_or_else(|| json!({"op":"poll"}));
    let reply = w.send(pool, nodes, action).await;
    let applied = match reply {
        Err(Fault::Forbidden | Fault::Unauthorized) => Err("access_revoked"),
        Err(_) => Err("link_lost"),
        Ok(v) if v.get("error").is_some() => Err(reason(&v["error"])),
        Ok(v) if w.dispatch.is_some() && v == json!({}) => Ok(()),
        Ok(mut v) if w.dispatch.is_none() && v["events"].is_array() => {
            if let Value::Array(events) = v["events"].take() {
                apply(pool, id, &w, events).await.map_err(|fault| {
                    if fault == Fault::Limited {
                        "output_limit"
                    } else {
                        "invalid_progress"
                    }
                })
            } else {
                Err("invalid_progress")
            }
        }
        _ => Err("invalid_progress"),
    };
    if let Err(reason) = applied {
        if !matches!(
            reason,
            "unsupported_node" | "session_lost" | "adapter_missing" | "worker_limit"
        ) {
            let _ = w.send(pool, nodes, json!({"op":"stop"})).await;
        }
        let mut tx = pool.begin().await?;
        end(&mut tx, id, "failed", reason).await?;
        tx.commit().await?;
        changed(pool);
    }
    Ok(())
}

fn reason(value: &Value) -> &'static str {
    match value.as_str() {
        Some("login_required") => "login_required",
        Some("unsupported_node") => "unsupported_node",
        Some("adapter_missing") => "adapter_missing",
        Some("adapter_version") => "adapter_version",
        Some("adapter_crashed") => "adapter_crashed",
        Some("session_lost") => "session_lost",
        Some("access_revoked") => "access_revoked",
        Some("worker_limit") => "worker_limit",
        Some("invalid_folder") => "invalid_folder",
        Some("request_too_large") => "request_too_large",
        Some("frame_limit" | "output_limit") => "output_limit",
        Some("time_limit" | "startup_timeout" | "request_expired" | "adapter_timeout") => {
            "time_limit"
        }
        Some("prompt_incomplete") => "prompt_incomplete",
        _ => "adapter_error",
    }
}

pub(super) async fn end(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    state: &str,
    result: &str,
) -> Result<(), Fault> {
    sqlx::query("UPDATE croffle.acp_sessions SET state=$2,result=$3,ended_at=now(),updated_at=now(),pending=NULL,dispatch=NULL,
        queued='{}',wake=($2<>'stopped' AND state<>'stopping'),wake_turn=NULL WHERE id=$1 AND ended_at IS NULL")
        .bind(id).bind(state).bind(text::cut(result,4096)).execute(&mut **tx).await?;
    Ok(())
}

async fn apply(pool: &PgPool, id: i64, w: &Worker, events: Vec<Value>) -> Result<(), Fault> {
    if events.is_empty() {
        return Ok(());
    }
    if events.len() > 32 {
        return Err(Fault::Invalid);
    }
    let mut tx = pool.begin().await?;
    let count = events.len();
    let (state, answers, queued, total): (String, i32, Option<String>, i32) = sqlx::query_as(
        "UPDATE croffle.acp_sessions SET progress_count=progress_count+$2 WHERE id=$1
         RETURNING state,bot_answers,queued[1],progress_count",
    )
    .bind(id)
    .bind(count as i32)
    .fetch_one(&mut *tx)
    .await?;
    if state == "stopping" {
        return Ok(());
    }
    if total > 10_000 {
        return Err(Fault::Limited);
    }
    for (i, event) in events.into_iter().enumerate() {
        let mut step: Step = serde_json::from_value(event).map_err(|_| Fault::Invalid)?;
        let kind = step.kind.as_str();
        if step.text.len() > super::MAX_BYTES
            || !matches!(
                kind,
                "step"
                    | "output"
                    | "diff"
                    | "message"
                    | "done"
                    | "failed"
                    | "question"
                    | "approval"
            )
            || (matches!(kind, "done" | "failed" | "question" | "approval") && i + 1 != count)
            || (state != "running" && kind != "failed")
            || step.text.contains('\0')
            || step
                .file
                .as_ref()
                .is_some_and(|s| s.len() > 1024 || s.contains('\0'))
            || step.added.is_some_and(|n| n < 0)
            || step.removed.is_some_and(|n| n < 0)
            || step.size.is_some_and(|n| n < 0)
        {
            return Err(Fault::Invalid);
        }
        let sensitive = guard::check_shown(&step.text).is_err();
        if matches!(kind, "approval" | "question")
            && (sensitive
                || step.cut
                || step.text.trim().is_empty()
                || step
                    .text
                    .chars()
                    .any(|c| text::invisible(c) && c != '\n' && c != '\t'))
        {
            return Err(Fault::Invalid);
        }
        if sensitive {
            step.text = guard::WITHHELD.into();
            step.cut = true;
        }
        if step
            .file
            .as_deref()
            .is_some_and(|file| guard::check_shown(file).is_err())
        {
            step.file = Some(guard::WITHHELD.into());
        }
        if kind == "failed" {
            step.text = reason(&Value::String(step.text)).into();
        }
        let request_id = step.save(&mut tx, id).await?;
        match kind {
            "failed" => end(&mut tx, id, "failed", &step.text).await?,
            "done" => {
                if let Some(next) = &queued {
                    sqlx::query("UPDATE croffle.acp_sessions SET queued=queued[2:] WHERE id=$1")
                        .bind(id)
                        .execute(&mut *tx)
                        .await?;
                    dispatch(&mut tx, id, json!({"op":"instruct","text":next}), false).await?;
                } else {
                    end(&mut tx, id, "done", &step.text).await?;
                }
            }
            "approval" | "question" => {
                if kind == "approval" {
                    let mode = if w.manual {
                        ApprovalMode::Manual
                    } else {
                        ApprovalMode::Auto
                    };
                    if settings::approvals_in(&mut tx, w.bot_id, mode)
                        .await?
                        .commands
                        == ApprovalMode::Auto
                    {
                        Step::plain("auto_approved", "").save(&mut tx, id).await?;
                        dispatch(&mut tx, id, json!({"op":"decide","allow":true}), false).await?;
                        continue;
                    }
                }
                let bot = kind == "question" && answers < 3 && !protected(&step.text);
                let pending = json!({"kind":kind,"text":step.text,"id":request_id});
                sqlx::query("UPDATE croffle.acp_sessions SET pending=$2,state=$3,wake=$4,wake_turn=NULL,updated_at=now() WHERE id=$1")
                    .bind(id).bind(pending).bind(if bot{"bot_question"}else{kind}).bind(bot).execute(&mut *tx).await?;
            }
            _ => {}
        }
    }
    tx.commit().await?;
    changed(pool);
    Ok(())
}

/// Conservative prefilter in addition to the bot's instruction to defer every
/// non-technical or uncertain choice. Never treat a permission as a question.
pub(super) fn protected(text: &str) -> bool {
    let lower = text.to_lowercase();
    [
        "product",
        "pricing",
        "cost",
        "price",
        "pay ",
        "paid",
        "bill",
        "charge",
        "spend",
        "budget",
        "purchase",
        "subscription",
        "$",
        "taste",
        "design",
        "color",
        "colour",
        "style",
        "prefer",
        "brand",
        "deploy",
        "publish",
        "release",
        "push",
        "delete",
        "drop ",
        "remove",
        "destroy",
        "erase",
        "rm ",
        "production",
        "permission",
        "approve",
        "consent",
        "credential",
        "password",
        "제품",
        "기획",
        "기능",
        "상품",
        "비용",
        "금액",
        "가격",
        "유료",
        "요금",
        "과금",
        "결제",
        "예산",
        "구독",
        "취향",
        "선호",
        "스타일",
        "디자인",
        "색상",
        "배포",
        "출시",
        "게시",
        "푸시",
        "푸쉬",
        "삭제",
        "제거",
        "지울",
        "지워",
        "운영",
        "권한",
        "승인",
        "비밀번호",
    ]
    .iter()
    .any(|word| lower.contains(word))
}
