//! Which account a pool belongs to, and the resource invalidations of its
//! open workspace. What a workspace runs belongs to the app, which keeps it
//! in the [`Registry`] of its listener.

use std::any::Any;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use tokio::sync::OnceCell;

use crate::Fault;
use crate::changes::Changes;
use crate::db::PgPool;

/// Bytes of the workspace route that leads a credential.
pub(crate) const ROUTE_BYTES: usize = 8;

pub(crate) fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub(crate) fn member_id(pool: &PgPool) -> Option<String> {
    pool.member_id().map(str::to_owned)
}

/// Only the listener owns it; every [`Accounts`] has a weak handle back.
#[derive(Default)]
pub(crate) struct Registry {
    primary_id: OnceCell<String>,
    /// The open workspaces, the original one as `None`.
    changes: Mutex<HashMap<Option<String>, Changes>>,
    /// What the app runs for them.
    app: OnceLock<Arc<dyn Any + Send + Sync>>,
}

impl Registry {
    /// What the app keeps here, made the first time it is asked for.
    pub(crate) fn app<T: Default + Send + Sync + 'static>(&self) -> Result<Arc<T>, Fault> {
        let app = self.app.get_or_init(|| Arc::new(T::default()));
        Arc::clone(app).downcast().map_err(|_| Fault::Unavailable)
    }

    /// Records the workspace of `member`, or the original one, as open.
    pub(crate) fn opened(&self, member: Option<String>, changes: Changes) {
        self.changes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(member, changes);
    }

    fn changes(&self, member: Option<&String>) -> Option<Changes> {
        self.changes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&member.cloned())
            .cloned()
    }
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

    /// The account of this workspace; `None` for the original one.
    pub(crate) fn member(&self) -> Option<&String> {
        self.0.member.as_ref()
    }

    pub(crate) fn registry(&self) -> Result<Arc<Registry>, Fault> {
        self.0.registry.upgrade().ok_or(Fault::Unavailable)
    }

    /// The invalidations of this workspace itself while it is open.
    pub(crate) fn changes(&self) -> Option<Changes> {
        self.registry().ok()?.changes(self.member())
    }

    /// Wake only an already-open participant. Notifications never open a
    /// workspace, grant authority, or carry another participant's identity.
    pub(crate) fn changed(&self, id: &str, method: croffle_proto::v1::RpcMethod) {
        let Ok(registry) = self.registry() else {
            return;
        };
        let primary = registry
            .primary_id
            .get()
            .is_some_and(|primary| primary == id);
        let member = (!primary).then(|| id.to_owned());
        if let Some(changes) = registry.changes(member.as_ref()) {
            changes.publish(method);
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
}
