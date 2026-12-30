//! Execution-only Vault arguments. The template is the only command that may
//! enter approvals or durable job rows; values travel directly to a trusted node.

use serde_json::json;
use tokio::sync::oneshot;

use super::{
    Allowed, Context, Focus, active, ask, decided, record, running, schedule, shell, ungated,
};
use crate::auth::Auth;
use crate::config::ApprovalMode;
use crate::node_wire::SHELL;
use crate::nodes::ToolOutput;
use crate::vault::tool::{Destination, Plan, marked};
use crate::{Fault, guard};

/// Only marked commands use direct argv. Decode before detecting markers, so
/// JSON escapes cannot bypass either the credential guard or the private RPC.
pub(super) fn argv(command: &str) -> Result<Option<Vec<String>>, Fault> {
    if !command.trim_start().starts_with('[') && !marked(command) {
        return Ok(None);
    }
    let parsed = serde_json::from_str::<Vec<String>>(command);
    let contains = marked(command)
        || parsed
            .as_ref()
            .is_ok_and(|argv| argv.iter().any(|arg| marked(arg)));
    if !contains {
        return Ok(None);
    }
    let argv = parsed.map_err(|_| Fault::Invalid)?;
    let program = argv.first().ok_or(Fault::Invalid)?;
    if program.trim().is_empty() || marked(program) {
        return Err(Fault::Invalid);
    }
    for arg in &argv {
        if arg.contains('\0') {
            return Err(Fault::Invalid);
        }
        guard::check(arg)?;
    }
    Ok(Some(argv))
}

pub(super) async fn reachable(context: &Context<'_>, node: Option<i64>) -> Result<i64, Fault> {
    let node = match node {
        Some(node) => node,
        None => context.nodes.only(context.pool, SHELL, context.bot).await?,
    };
    context
        .nodes
        .allowed_for(context.pool, node, SHELL, context.bot)
        .await?;
    Ok(node)
}

pub(super) async fn prepare(context: &Context<'_>, argv: &[String]) -> Result<Plan, Fault> {
    let inputs: Vec<_> = argv.iter().map(String::as_str).collect();
    Plan::prepare(
        context.pool,
        context.nodes,
        context.device,
        context.bot,
        Destination::Node,
        &inputs,
    )
    .await
}

/// This is a single approval for both the exact command and all its secret uses.
pub(super) async fn gated(context: &Context<'_>, plan: &Plan) -> Result<bool, Fault> {
    Ok(context.approvals().await?.commands == ApprovalMode::Manual || plan.requires_approval())
}

/// Authorize after provider I/O, then hold these locks until the complete frame
/// is written. Nothing remains queued after the authorization is released.
pub(super) async fn authorize(
    context: &Context<'_>,
    allowed: Allowed,
    node: i64,
    plan: &Plan,
) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, Fault> {
    let mut tx = context.pool.begin().await?;
    running(&mut *tx, context).await?;
    schedule::lock_devices(&mut tx, &[context.device, allowed.device]).await?;
    if allowed.approval != 0 {
        decided(&mut tx, context, allowed.device, allowed.approval).await?;
    }
    context
        .nodes
        .allowed_for(&mut *tx, node, SHELL, context.bot)
        .await?;
    plan.authorize(&mut tx, allowed.device).await?;
    Ok(tx)
}

pub(super) async fn carried(
    tx: sqlx::Transaction<'static, sqlx::Postgres>,
    written: oneshot::Receiver<()>,
) -> Result<(), Fault> {
    // Authorization must survive cancellation of the tool future too.
    tokio::spawn(async move {
        written.await.map_err(|_| Fault::Unavailable)?;
        tx.commit().await.map_err(Fault::from)
    })
    .await
    .map_err(|_| Fault::Unavailable)?
}

pub(super) async fn execute(
    context: &Context<'_>,
    focus: &Focus,
    auth: &Auth,
    node: Option<i64>,
    command: &str,
    argv: &[String],
    purpose: Option<&str>,
) -> Result<ToolOutput, Fault> {
    let node = reachable(context, node).await?;
    let mut plan = prepare(context, argv).await?;
    let shown = format!("/run@{node} {command}");
    if shown.len() > croffle_proto::MAX_CHAT_TEXT_BYTES {
        return Err(Fault::Invalid);
    }
    let allowed = if gated(context, &plan).await? {
        ask(context, auth, &shown, None).await?
    } else {
        ungated(context, &shell::label(command, purpose)).await?
    };
    if allowed.approval != 0 {
        plan.approved();
    }
    let outcome = async {
        running(context.pool, context).await?;
        active(context, allowed.device).await?;
        let resolved = plan
            .resolve(context.pool, context.nodes, allowed.device)
            .await?;
        let tx = authorize(context, allowed, node, &plan).await?;
        let (written, received) = oneshot::channel();
        let output = context.nodes.private_command(
            node,
            "shell_private",
            json!({"argv": resolved.inputs, "masks": resolved.masks}),
            written,
        );
        carried(tx, received).await?;
        let output = output.await?;
        running(context.pool, context).await?;
        active(context, allowed.device).await?;
        context
            .nodes
            .allowed_for(context.pool, node, SHELL, context.bot)
            .await?;
        guard::check(&output)?;
        Ok::<_, Fault>(ToolOutput::from(output))
    }
    .await;
    record(
        context,
        allowed.device,
        allowed.approval,
        outcome
            .as_ref()
            .map(|output| shell::outcome(&output.text))
            .map_err(|fault| *fault),
    )
    .await?;
    let mut outcome = outcome;
    let note = focus.streak.finished(
        Some(node),
        command,
        outcome
            .as_ref()
            .map(|output| output.text.as_str())
            .map_err(|fault| *fault),
    );
    if let (Some(note), Ok(output)) = (note, &mut outcome) {
        output.text.push_str(note);
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marked_commands_are_strict_argv_and_never_a_marked_program() {
        let marker = "<vault:0123456789abcdef0123456789abcdef:key>";
        assert!(argv(&format!("client {marker}")).is_err());
        assert!(argv(&json!([marker, "x"]).to_string()).is_err());
        assert!(argv(&format!(r#"["client", "{marker}", 1]"#)).is_err());
        assert!(argv(&json!(["", marker]).to_string()).is_err());
        assert!(argv(&json!(["client", marker, "\0"]).to_string()).is_err());
        assert_eq!(argv("echo hi").expect("unmarked"), None);
        let command = json!(["client", format!("prefix-{marker}"), "$(literal)"]).to_string();
        assert_eq!(
            argv(&command).expect("argv").expect("marked")[2],
            "$(literal)"
        );
        let escaped = command.replace('<', "\\u003c");
        assert_eq!(
            argv(&escaped).expect("escaped"),
            argv(&command).expect("plain")
        );
    }

    #[test]
    fn decoded_literal_credentials_do_not_bypass_the_guard() {
        let credential = format!("sk-{}-{}", "proj", "Ab1".repeat(14));
        let escaped = credential.replace('A', "\\u0041");
        let command =
            format!(r#"["client","<vault:0123456789abcdef0123456789abcdef:key>","{escaped}"]"#);
        assert!(argv(&command).is_err());
    }
}
