//! One approval for the rest of a sign-in: having chosen an account at one
//! step, the user need not choose it again at the password or code step.
//!
//! It lives in memory only, for the chat, bot, site and Vault epoch it was
//! given in, and ends [`KEPT`] after the user's answer. Each kind of field
//! is filled at most once under it, in the name of the device that approved
//! it, so revoking that device ends it. It is not a trusted site: nothing is
//! saved. The bot is not told of it, and whatever does not fit asks again.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

use super::{Context, Decision, Form, FormBinding, Permission, Selection, Submission, names};
use crate::Fault;
use crate::vault::{self, Item, Names, Role};

const KEPT: Duration = Duration::from_secs(600);

/// What the user approved.
enum Choice {
    /// The proposed account, entered as the username. The login that has it
    /// is looked up at the next step and takes this one's place.
    Account,
    Login(Box<vault::Login>),
    /// A saved item of this very site that may be used automatically.
    Saved {
        id: String,
        name: String,
    },
}

pub(super) struct Approval {
    session: i64,
    bot: i64,
    epoch: i64,
    origin: String,
    device: i64,
    /// The account proposed on the approved card.
    account: Option<String>,
    choice: Choice,
    /// What was filled under it, the approved step included.
    entered: Vec<Role>,
    pub(super) until: Instant,
}

impl Approval {
    /// The answer to a card that offered it. `Invalid` for what no later
    /// step could use without asking. `items` are the site's saved ones.
    pub(super) fn new(
        form: &Form,
        device: i64,
        decision: &Decision,
        items: &[Item],
    ) -> Result<Self, Fault> {
        let choice = match decision {
            Decision::Enter {
                values,
                save: false,
            } => {
                let account = form.account.as_ref().ok_or(Fault::Invalid)?;
                match form.fields.as_slice() {
                    [field]
                        if Role::requested(field) == Some(Role::Username)
                            && values.0.get(&field.id) == Some(account) =>
                    {
                        Choice::Account
                    }
                    _ => return Err(Fault::Invalid),
                }
            }
            Decision::Use(Selection::Login(login)) => Choice::Login(login.clone()),
            Decision::Use(Selection::Saved(id)) => {
                let item = items
                    .iter()
                    .find(|item| item.id == *id && item.approval == "auto")
                    .ok_or(Fault::Invalid)?;
                Choice::Saved {
                    id: item.id.clone(),
                    name: item.name.clone(),
                }
            }
            _ => return Err(Fault::Invalid),
        };
        Ok(Self {
            session: form.caller.session,
            bot: form.caller.bot,
            epoch: form.caller.epoch,
            origin: form.origin.clone(),
            device,
            account: form.account.clone(),
            choice,
            entered: Vec::new(),
            until: Instant::now() + KEPT,
        })
    }

    fn covers(&self, form: &Form, roles: &[Role]) -> bool {
        let caller = &form.caller;
        self.session == caller.session
            && self.bot == caller.bot
            && self.epoch == caller.epoch
            && self.origin == form.origin
            && !roles.iter().any(|role| self.entered.contains(role))
            && form
                .account
                .as_ref()
                .is_none_or(|account| self.is_for(account))
    }

    /// Whether it is for the account that the bot proposes now.
    fn is_for(&self, account: &str) -> bool {
        let same = |known: &String| known.to_lowercase() == account.to_lowercase();
        self.account.as_ref().is_some_and(same)
            || match &self.choice {
                Choice::Account => false,
                Choice::Login(login) => names(&login.item.name, account),
                Choice::Saved { name, .. } => names(name, account),
            }
    }

    /// Fills `form` with what was approved; `None` if that is no longer
    /// clear, and the user has to choose.
    pub(super) async fn submission(
        mut self,
        context: &Context<'_>,
        form: &Form,
        bound: &FormBinding,
    ) -> Option<Submission> {
        let selection = match &self.choice {
            Choice::Saved { id, .. } => {
                let items = form.items(context.pool).await.ok()?;
                let mut items = items.iter();
                let item = items.find(|item| item.id == *id)?;
                if !form.automatic_saved(item, bound) {
                    return None;
                }
                Selection::Saved(id.clone())
            }
            Choice::Login(login) => Selection::Login(Box::new(login.for_fields(&form.fields)?)),
            Choice::Account => Selection::Login(Box::new(self.login(context, form).await?)),
        };
        if let Selection::Login(login) = &selection {
            self.choice = Choice::Login(login.clone());
        }
        Some(Submission {
            device: self.device,
            decision: Decision::Use(selection),
            permission: Permission::Approved { until: self.until },
            submits: form.submits,
            next_steps: Some(Box::new(self)),
        })
    }

    /// The approved account's only login of this site, from every reader's
    /// answer. One without a username isn't it, and doesn't make it unclear.
    async fn login(&self, context: &Context<'_>, form: &Form) -> Option<vault::Login> {
        let account = self.account.as_deref()?;
        let search = form.search(self.device, account, Names::recent());
        let mut found = vault::logins(context.pool, context.nodes, search)
            .await
            .ok()?;
        if found.unavailable || found.entries.len() != 1 {
            return None;
        }
        found
            .entries
            .pop()
            .filter(|login| login.is_account(account))
    }
}

/// At most one for each chat.
#[derive(Default)]
pub(super) struct Approvals(Mutex<Vec<Approval>>);

impl Approvals {
    fn current(&self) -> MutexGuard<'_, Vec<Approval>> {
        let mut approvals = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        approvals.retain(|approval| now < approval.until);
        approvals
    }

    /// The one that covers this step. It is gone unless the step is filled,
    /// and [`Self::keep`] puts it back.
    pub(super) fn take(&self, form: &Form, roles: &[Role]) -> Option<Approval> {
        let mut approvals = self.current();
        let index = approvals
            .iter()
            .position(|approval| approval.covers(form, roles))?;
        Some(approvals.swap_remove(index))
    }

    /// Keeps `approval` for the steps after the one that filled `form`.
    pub(super) fn keep(&self, mut approval: Approval, form: &Form) {
        approval
            .entered
            .extend(form.fields.iter().filter_map(Role::requested));
        let mut approvals = self.current();
        approvals.retain(|other| other.session != approval.session);
        approvals.push(approval);
    }

    pub(super) fn end(&self, session: i64) {
        self.current()
            .retain(|approval| approval.session != session);
    }

    pub(super) fn clear(&self) {
        self.current().clear();
    }
}
