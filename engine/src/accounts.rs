//! The directory is always read from the primary workspace, even after a
//! transfer of ownership. A workspace has its own pool scope and live services.
//! Only the listener owns the registry; states kept in it (including those
//! held by workers) have weak handles back to it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use crate::db::PgPool;
use tokio::sync::{Mutex as AsyncMutex, OnceCell};
use tokio::task::JoinSet;

use crate::documents::idle::learning;
use crate::http::AppState;
use crate::notifications::Notifications;
use crate::{Fault, ai, chat, documents, outbound, people, secrets, vault};

pub(crate) mod api;
mod database;
pub(crate) mod directory;
pub(crate) mod routing;
pub(crate) mod social;

pub use database::check_primary;
pub(crate) use database::member_id;

#[derive(Default)]
pub(crate) struct Registry {
    primary_id: OnceCell<String>,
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
}

#[derive(Clone)]
pub(crate) struct Accounts(Arc<Binding>);

struct Binding {
    pool: PgPool,
    control: PgPool,
    registry: Weak<Registry>,
    /// The original ID is loaded from the directory, not the owner's role.
    member: Option<String>,
}

// Lower-level tools that only have a PgPool must check suspension against
// the same directory as their caller, even across clones of one pool scope.
static BINDINGS: Mutex<Vec<Weak<Binding>>> = Mutex::new(Vec::new());

pub(crate) fn for_pool(pool: &PgPool) -> Option<Accounts> {
    BINDINGS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .rev()
        .filter_map(Weak::upgrade)
        .find(|binding| binding.pool.same_workspace(pool))
        .map(Accounts)
}

#[derive(sqlx::FromRow)]
struct Entry {
    is_primary: bool,
    provisioned: bool,
    workspace_imported: bool,
    suspended: bool,
}

impl Registry {
    // Furnish even a bare AppState with its original workspace. Capture
    // configured services at startup, then freeze that state for workers
    // and the listener together.
    pub(crate) fn bind(&self, state: impl FnOnce() -> AppState, initial: Option<&'static str>) {
        let mut primary = self.primary.lock().unwrap_or_else(PoisonError::into_inner);
        if self.initial.get().is_none() {
            *primary = Some(state());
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

impl Accounts {
    pub(crate) fn new(
        pool: PgPool,
        control: PgPool,
        registry: &Arc<Registry>,
        member: Option<String>,
    ) -> Self {
        let binding = Arc::new(Binding {
            pool,
            control,
            registry: Arc::downgrade(registry),
            member,
        });
        let mut bindings = BINDINGS.lock().unwrap_or_else(PoisonError::into_inner);
        bindings.retain(|known| known.strong_count() != 0);
        bindings.push(Arc::downgrade(&binding));
        Self(binding)
    }

    pub(crate) fn control(&self) -> &PgPool {
        &self.0.control
    }

    pub(crate) fn is_primary(&self) -> bool {
        self.0.member.is_none()
    }

    fn registry(&self) -> Result<Arc<Registry>, Fault> {
        self.0.registry.upgrade().ok_or(Fault::Unavailable)
    }

    /// The live services of this workspace itself, for what has only its pool
    /// ([`for_pool`]). Never a source of authority.
    pub(crate) fn state(&self) -> Result<AppState, Fault> {
        let registry = self.registry()?;
        match &self.0.member {
            None => registry.primary(),
            Some(id) => {
                let open = registry.slot(id).state.get().cloned();
                open.ok_or(Fault::Unavailable)
            }
        }
    }

    /// The services of participant `id` if its workspace is already open.
    /// Never opens one and is no source of authority.
    pub(crate) fn opened(&self, id: &str) -> Option<AppState> {
        let registry = self.registry().ok()?;
        if registry
            .primary_id
            .get()
            .is_some_and(|primary| primary == id)
        {
            return registry.primary().ok();
        }
        registry
            .workspaces
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)?
            .state
            .get()
            .cloned()
    }

    /// Wake only an already-open participant. Notifications never open a
    /// workspace, grant authority, or carry another participant's identity.
    pub(crate) fn changed(&self, id: &str, method: croffle_proto::v1::RpcMethod) {
        if let Some(state) = self.opened(id) {
            state.changes.publish(method);
        }
    }

    pub(crate) async fn id(&self) -> Result<String, Fault> {
        if let Some(id) = &self.0.member {
            return Ok(id.clone());
        }
        let registry = self.registry()?;
        let id = registry
            .primary_id
            .get_or_try_init(|| {
                sqlx::query_scalar("SELECT id FROM croffle.users WHERE is_primary")
                    .fetch_one(self.control())
            })
            .await?;
        Ok(id.clone())
    }

    async fn entry(&self, id: &str) -> Result<Entry, Fault> {
        if !database::valid_id(id) {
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
    pub(crate) async fn workspace(&self, id: &str) -> Result<AppState, Fault> {
        let entry = self.entry(id).await?;
        if entry.suspended {
            return Err(Fault::Forbidden);
        }
        self.open(id, &entry).await
    }

    /// Authentication must be able to distinguish a suspended device from
    /// a revoked one. Opening its workspace does not enable any workers.
    pub(crate) async fn workspace_for_auth(&self, id: &str) -> Result<AppState, Fault> {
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
            return self.registry()?.primary();
        }
        self.load(id, true).await
    }

    async fn load(&self, id: &str, provisioned: bool) -> Result<AppState, Fault> {
        let registry = self.registry()?;
        let slot = registry.slot(id);
        let state = slot
            .state
            .get_or_try_init(|| async {
                let root = registry.primary()?;
                let pool = database::open(self.control(), id, provisioned).await?;
                secrets::check_member(&pool).await?;
                ai::data::seed(&pool, registry.initial.get().copied().unwrap_or_default()).await?;
                chat::recover(&pool).await?;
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
                Ok::<_, Fault>(state)
            })
            .await?;
        Ok(state.clone())
    }

    /// Check every published workspace, including suspended users', before
    /// starting any readers. Unpublished workspaces never run workers.
    pub(crate) async fn start(&self) -> Result<(), Fault> {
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
    pub(crate) async fn refresh(&self, id: &str) -> Result<(), Fault> {
        let registry = self.registry()?;
        let slot = registry.slot(id);
        let mut workers = slot.workers.lock().await;
        let entry = self.entry(id).await.inspect_err(|_| {
            drop(workers.take());
        })?;
        if !entry.provisioned {
            return Ok(());
        }
        let state = self.open(id, &entry).await?;
        if entry.suspended {
            if let Some(mut running) = workers.take() {
                running.shutdown().await;
            }
            // Interrupt live turns as well as the background readers. The
            // chat's liveness check sees the lost turn and drops its CLI.
            chat::recover(&state.pool).await?;
            state.events.notify();
        } else if workers.is_none() && registry.initial.get().is_some() {
            *workers = Some(start_workers(&state).await?);
        }
        Ok(())
    }
}

async fn start_workers(state: &AppState) -> Result<JoinSet<()>, Fault> {
    let mut tasks = JoinSet::new();
    state.notifications.workers(state, &mut tasks).await?;
    state.channels.workers(state.clone(), &mut tasks);
    tasks.spawn(people::worker(state.clone()));
    tasks.spawn(chat::schedule::worker(state.clone()));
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
    ));
    tasks.spawn(documents::idle::dream::worker(
        state.pool.clone(),
        state.events.clone(),
        state.ai.clone(),
    ));
    tasks.spawn(learning::worker(
        state.pool.clone(),
        state.events.clone(),
        state.ai.clone(),
    ));
    Ok(tasks)
}
