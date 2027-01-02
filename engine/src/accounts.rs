//! The directory is always read from the primary workspace, even after a
//! transfer of ownership. A workspace has its own pool scope and live services.
//! Only the listener owns the registry; states kept in it (including those
//! held by workers) have weak handles back to it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use tokio::sync::{Mutex as AsyncMutex, OnceCell};
use tokio::task::JoinSet;

use crate::channels::Intake as _;
use crate::documents::idle::learning;
use crate::http::AppState;
use crate::notifications::Notifications;
use crate::{Fault, ai, chat, documents, outbound, people, secrets, vault};

pub(crate) mod api;
mod database;
pub(crate) mod directory;
pub(crate) mod links;
pub(crate) mod routing;
pub(crate) mod social;

pub(crate) use croffle_engine_core::accounts::{
    Accounts, ROUTE_BYTES, Registry, for_pool, member_id, valid_id,
};
pub use database::check_primary;

/// The live services of the workspaces of one [`Registry`].
#[derive(Default)]
pub(crate) struct Live {
    primary: Mutex<Option<AppState>>,
    /// Unset for a bare HTTP router, which does not run background jobs.
    initial: OnceLock<&'static str>,
    workspaces: Mutex<HashMap<String, Arc<Workspace>>>,
    /// Wait here rather than using up the control pool waiting on member_setup.
    provisioning: AsyncMutex<()>,
}

#[derive(Default)]
struct Workspace {
    state: OnceCell<AppState>,
    workers: AsyncMutex<Option<JoinSet<()>>>,
    expiry: OnceLock<JoinSet<()>>,
    issued: Arc<tokio::sync::Notify>,
}

#[derive(sqlx::FromRow)]
pub(crate) struct Entry {
    is_primary: bool,
    provisioned: bool,
    workspace_imported: bool,
    suspended: bool,
}

impl Live {
    // Furnish even a bare AppState with its original workspace. Capture
    // configured services at startup, then freeze that state for workers
    // and the listener together.
    pub(crate) fn bind(
        &self,
        registry: &Registry,
        state: impl FnOnce() -> AppState,
        initial: Option<&'static str>,
    ) {
        let mut primary = self.primary.lock().unwrap_or_else(PoisonError::into_inner);
        if self.initial.get().is_none() {
            let state = state();
            registry.opened(None, state.changes.clone());
            *primary = Some(state);
            if let Some(initial) = initial {
                self.initial.get_or_init(|| initial);
            }
        }
    }

    fn primary(&self) -> Result<AppState, Fault> {
        self.primary
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .ok_or(Fault::Unavailable)
    }

    /// Snapshot already loaded workspaces; never start recovery or workers
    /// while shutting down. Startup opens all provisioned workspaces first.
    pub(crate) fn states(&self) -> Result<Vec<AppState>, Fault> {
        let mut states = vec![self.primary()?];
        states.extend(
            self.workspaces
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .values()
                .filter_map(|workspace| workspace.state.get().cloned()),
        );
        Ok(states)
    }

    fn slot(&self, id: &str) -> Arc<Workspace> {
        let mut workspaces = self
            .workspaces
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(workspace) = workspaces.get(id) {
            return Arc::clone(workspace);
        }
        let workspace = Arc::new(Workspace::default());
        workspaces.insert(id.to_owned(), Arc::clone(&workspace));
        workspace
    }
}

/// The live workspaces of an [`Accounts`].
pub(crate) trait Workspaces {
    fn live(&self) -> Result<Arc<Live>, Fault>;
    fn state(&self) -> Result<AppState, Fault>;
    /// The services of participant `id` if its workspace is already open.
    /// Never opens one and is no source of authority.
    fn opened(&self, id: &str) -> Option<AppState>;
    async fn entry(&self, id: &str) -> Result<Entry, Fault>;
    async fn workspace(&self, id: &str) -> Result<AppState, Fault>;
    async fn workspace_for_auth(&self, id: &str) -> Result<AppState, Fault>;
    async fn open(&self, id: &str, entry: &Entry) -> Result<AppState, Fault>;
    async fn load(&self, id: &str, provisioned: bool) -> Result<AppState, Fault>;
    async fn start(&self) -> Result<(), Fault>;
    async fn refresh(&self, id: &str) -> Result<(), Fault>;
}

impl Workspaces for Accounts {
    fn live(&self) -> Result<Arc<Live>, Fault> {
        self.registry()?.app()
    }

    /// The live services of this workspace itself, for what has only its pool
    /// ([`for_pool`]). Never a source of authority.
    fn state(&self) -> Result<AppState, Fault> {
        let live = self.live()?;
        match self.member() {
            None => live.primary(),
            Some(id) => {
                let open = live.slot(id).state.get().cloned();
                open.ok_or(Fault::Unavailable)
            }
        }
    }

    fn opened(&self, id: &str) -> Option<AppState> {
        let registry = self.registry().ok()?;
        let live = self.live().ok()?;
        if registry.is_primary(id) {
            return live.primary().ok();
        }
        live.workspaces
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)?
            .state
            .get()
            .cloned()
    }

    async fn entry(&self, id: &str) -> Result<Entry, Fault> {
        if !valid_id(id) {
            return Err(Fault::Invalid);
        }
        sqlx::query_as(
            "SELECT is_primary, provisioned, workspace_imported, suspended \
             FROM croffle.users WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(self.control())
        .await?
        .ok_or(Fault::Unauthorized)
    }

    /// Resolve a participant, never a source of authority. Recheck the
    /// directory even for an already open workspace.
    async fn workspace(&self, id: &str) -> Result<AppState, Fault> {
        let entry = self.entry(id).await?;
        if entry.suspended {
            return Err(Fault::Forbidden);
        }
        self.open(id, &entry).await
    }

    /// Authentication must be able to distinguish a suspended device from
    /// a revoked one. Opening its workspace does not enable any workers.
    async fn workspace_for_auth(&self, id: &str) -> Result<AppState, Fault> {
        self.open(id, &self.entry(id).await?).await
    }

    async fn open(&self, id: &str, entry: &Entry) -> Result<AppState, Fault> {
        if !entry.provisioned {
            return Err(Fault::Unauthorized);
        }
        if !entry.workspace_imported {
            return Err(Fault::Unavailable);
        }
        if entry.is_primary {
            return self.live()?.primary();
        }
        self.load(id, true).await
    }

    async fn load(&self, id: &str, provisioned: bool) -> Result<AppState, Fault> {
        let registry = self.registry()?;
        let live = self.live()?;
        let slot = live.slot(id);
        let state = slot
            .state
            .get_or_try_init(|| async {
                let root = live.primary()?;
                let pool = database::open(self.control(), id, provisioned).await?;
                secrets::check_member(&pool).await?;
                ai::data::seed(&pool, live.initial.get().copied().unwrap_or_default()).await?;
                // One still joining has no committed row, and nothing to settle.
                if provisioned && self.entry(id).await?.suspended {
                    chat::suspend(&pool).await?;
                } else {
                    chat::recover(&pool).await?;
                }
                learning::initialize(&pool).await?;
                let accounts = Self::new(
                    pool.clone(),
                    self.control().clone(),
                    &registry,
                    Some(id.to_owned()),
                );
                let nodes = crate::nodes::Hub::member(&pool);
                let mut state = AppState::workspace(
                    pool,
                    root.ai.for_member(id)?,
                    nodes,
                    accounts,
                    root.drain().clone(),
                )
                .with_approval_mode(root.chat.approval_default());
                // Never copy the primary's channel sponsors, CLI logins,
                // default browser socket or notification acknowledgements.
                state.notifications = Notifications::for_member(outbound::client()?, &state.pool)?;
                state.telemetry = root.telemetry;
                state.live = root.live;
                state.stream_answers = root.stream_answers;
                registry.opened(Some(id.to_owned()), state.changes.clone());
                Ok::<_, Fault>(state)
            })
            .await?;
        Ok(state.clone())
    }

    /// Check every published workspace, including suspended users', before
    /// starting any readers. Unpublished workspaces never run workers.
    async fn start(&self) -> Result<(), Fault> {
        check_primary(self.control()).await?;
        self.id().await?;
        let ids: Vec<String> =
            sqlx::query_scalar("SELECT id FROM croffle.users WHERE provisioned ORDER BY id")
                .fetch_all(self.control())
                .await?;
        for id in &ids {
            self.workspace_for_auth(id).await?;
        }
        for id in &ids {
            self.refresh(id).await?;
        }
        Ok(())
    }

    /// Serialize start/stop per workspace, reading the committed status
    /// *after* taking the lock. A delayed resume cannot undo a later ban.
    async fn refresh(&self, id: &str) -> Result<(), Fault> {
        let live = self.live()?;
        let slot = live.slot(id);
        let mut workers = slot.workers.lock().await;
        let entry = self.entry(id).await.inspect_err(|_| {
            drop(workers.take());
        })?;
        if !entry.provisioned {
            return Ok(());
        }
        let state = self.open(id, &entry).await?;
        // The primary scope also hosts other managers' invitations, even
        // when its own account has been suspended after ownership transfer.
        if live.initial.get().is_some() {
            slot.expiry.get_or_init(|| {
                let mut tasks = JoinSet::new();
                tasks.spawn(links::expire(state.clone(), slot.issued.clone()));
                tasks
            });
        }
        if entry.suspended {
            if let Some(mut running) = workers.take() {
                running.shutdown().await;
            }
            // Interrupt live turns as well as the background readers. The
            // chat's liveness check sees the lost turn and drops its CLI.
            chat::suspend(&state.pool).await?;
            state.events.notify();
        } else if workers.is_none() && live.initial.get().is_some() {
            *workers = Some(start_workers(&state).await?);
        }
        Ok(())
    }
}

/// Upgrade candidates check member bindings and sealed files without opening
/// app runtimes, recovering turns, seeding providers, or launching workers.
pub(crate) async fn check_workspaces(control: &crate::db::PgPool) -> Result<(), Fault> {
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM croffle.users WHERE provisioned AND NOT is_primary ORDER BY id",
    )
    .fetch_all(control)
    .await?;
    for id in ids {
        let pool = database::open(control, &id, true).await?;
        secrets::check_member(&pool).await?;
    }
    Ok(())
}

async fn start_workers(state: &AppState) -> Result<JoinSet<()>, Fault> {
    let mut tasks = JoinSet::new();
    state.notifications.workers(state, &mut tasks).await?;
    state.channels.workers(state.clone(), &mut tasks);
    tasks.spawn(people::worker(state.clone()));
    tasks.spawn(chat::schedule::worker(state.clone()));
    tasks.spawn(chat::acp::worker(state.pool.clone(), state.nodes.clone()));
    tasks.spawn(chat::job::worker(
        state.pool.clone(),
        state.nodes.clone(),
        state.events.clone(),
    ));
    tasks.spawn(vault::warm_up(
        state.pool.clone(),
        state.nodes.clone(),
        None,
    ));
    tasks.spawn(documents::index(state.pool.clone()));
    tasks.spawn(documents::idle::worker(
        state.pool.clone(),
        state.events.clone(),
        state.ai.clone(),
        state.drain().clone(),
    ));
    tasks.spawn(documents::idle::dream::worker(
        state.pool.clone(),
        state.events.clone(),
        state.ai.clone(),
        state.drain().clone(),
    ));
    tasks.spawn(learning::worker(
        state.pool.clone(),
        state.events.clone(),
        state.ai.clone(),
        state.drain().clone(),
    ));
    Ok(tasks)
}
