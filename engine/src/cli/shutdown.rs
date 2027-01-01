//! Production stops have a work deadline; development reloads do not.

use crate::accounts::Workspaces as _;
use crate::http::AppState;
use croffle_engine_core::drain::WORK_GRACE;
use std::time::Duration;

/// Existing ACP sessions keep running on nodes even between engine polls.
/// Their durable state, not only chat passes, therefore counts as work.
async fn finish(state: &AppState) {
    let drain = state.drain();
    drain.reload();
    // Refresh only after new admission. Development follow-ups may provision
    // a workspace or start ACP; production stops forbid both.
    let mut states = Vec::new();
    let mut states_generation = None;
    loop {
        drain.idle().await;
        let Some(generation) = drain.idle_generation() else {
            continue;
        };
        if states_generation != Some(generation) {
            let Ok(opened) = state.accounts.live().and_then(|live| live.states()) else {
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            };
            states = opened;
            states_generation = Some(generation);
        }
        let idle = async {
            for workspace in &states {
                let busy: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM croffle.acp_sessions WHERE ended_at IS NULL)",
                )
                .fetch_one(&workspace.pool)
                .await?;
                if busy {
                    return Ok::<_, crate::Fault>(false);
                }
            }
            Ok(true)
        }
        .await;
        if idle == Ok(true) && drain.seal(generation) {
            return;
        }
        // A database error cannot make shutdown discard accepted work early.
        // The production deadline still bounds the whole wait.
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn stop(state: &AppState, candidate: bool) {
    state.drain().stop();
    tracing::info!(target: super::LOG, "shutdown requested; draining");
    if !candidate {
        if tokio::time::timeout(WORK_GRACE, finish(state))
            .await
            .is_err()
        {
            tracing::info!(target: super::LOG, "shutdown work deadline elapsed");
        } else {
            tracing::info!(target: super::LOG, "drained");
        }
    }
    state.drain().reconnect();
    tracing::info!(target: super::LOG, "shutdown requested");
}

/// Install handlers synchronously so a signal immediately after readiness
/// cannot be missed. SIGTERM during a development drain switches to the
/// bounded production drain instead of discarding running work immediately.
#[cfg(unix)]
pub(super) fn signal(
    state: AppState,
    candidate: bool,
) -> std::io::Result<impl Future<Output = ()>> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    let mut reload = signal(SignalKind::user_defined1())?;
    Ok(async move {
        let mut stopping = std::pin::pin!(async {
            tokio::select! {
                _ = interrupt.recv() => {}
                _ = terminate.recv() => {}
            }
        });
        tokio::select! {
            () = &mut stopping => stop(&state, candidate).await,
            _ = reload.recv() => {
                tracing::info!(
                    target: super::LOG,
                    active = state.drain().active(),
                    "reload requested; draining"
                );
                tokio::select! {
                    () = &mut stopping => stop(&state, candidate).await,
                    () = finish(&state) => {
                        tracing::info!(target: super::LOG, "drained");
                        state.drain().reconnect();
                    }
                }
            }
        }
    })
}

#[cfg(not(unix))]
pub(super) fn signal(
    state: AppState,
    candidate: bool,
) -> std::io::Result<impl Future<Output = ()>> {
    let mut ctrl_c = tokio::signal::windows::ctrl_c()?;
    Ok(async move {
        ctrl_c.recv().await;
        stop(&state, candidate).await;
    })
}
