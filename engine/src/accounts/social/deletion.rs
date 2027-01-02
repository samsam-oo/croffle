//! Losing the bot ends access under the same rules as Stop sharing, including
//! rooms where the owner gave access just for that conversation.

use sqlx::PgConnection;

use super::directory::{self, Tx};
use super::peer;
use crate::http::AppState;
use crate::{Fault, people};

pub(crate) struct Deletion {
    owner: String,
    control: Tx,
    member: Option<Tx>,
    _budget: tokio::sync::SemaphorePermit<'static>,
    accounts: crate::accounts::Accounts,
}

/// Serialize with grants and admission before the caller takes workspace
/// locks (including the device and the bot). Bot numbers are workspace-local.
pub(crate) async fn deletion(state: &AppState) -> Result<Deletion, Fault> {
    let owner = state.accounts.id().await?;
    let budget = directory::connection_budget().await?;
    let (mut control, member) = directory::transactions(state, state.pool.begin().await?).await?;
    sqlx::query(
        "SELECT FROM croffle.users WHERE id = $1 AND provisioned AND NOT suspended FOR NO KEY UPDATE",
    )
    .bind(&owner)
    .fetch_optional(&mut *control)
    .await?
    .ok_or(Fault::Forbidden)?;
    Ok(Deletion {
        owner,
        control,
        member,
        accounts: state.accounts.clone(),
        _budget: budget,
    })
}

impl Deletion {
    pub(crate) fn workspace(&mut self) -> &mut Tx {
        self.member.as_mut().unwrap_or(&mut self.control)
    }

    pub(crate) async fn commit(mut self, bot: i64) -> Result<(), Fault> {
        people::close_invitations(self.workspace(), Some(bot)).await?;
        let recipients: Vec<String> = sqlx::query_scalar(
            "SELECT friend_id FROM croffle.bot_shares WHERE owner_id = $1 AND bot_id = $2",
        )
        .bind(&self.owner)
        .bind(bot)
        .fetch_all(&mut *self.control)
        .await?;
        revoke(&mut self.control, &self.owner, bot).await?;
        // No distributed transaction: fail closed. Commit revocation first
        // while still holding the member bot lock against a new grant. Finish
        // both commits even if the caller disconnects between them.
        if let Some(member) = self.member {
            tokio::spawn(async move {
                let _budget = self._budget;
                self.control.commit().await?;
                for participant in recipients {
                    self.accounts
                        .changed(&participant, croffle_proto::v1::RpcMethod::SocialGet);
                }
                member.commit().await
            })
            .await
            .map_err(|_| Fault::Unavailable)??;
        } else {
            self.control.commit().await?;
            for participant in recipients {
                self.accounts
                    .changed(&participant, croffle_proto::v1::RpcMethod::SocialGet);
            }
        }
        Ok(())
    }
}

async fn revoke(db: &mut PgConnection, owner: &str, bot: i64) -> Result<(), Fault> {
    // Closing through the directory preserves posts and queues delivery to
    // every workspace and peer. Departed seats no longer control a room.
    sqlx::query("SELECT croffle.local_revoke($1, NULL, $2)")
        .bind(owner)
        .bind(bot)
        .execute(&mut *db)
        .await?;
    sqlx::query("DELETE FROM croffle.local_bot_access WHERE owner_id = $1 AND bot_id = $2")
        .bind(owner)
        .bind(bot)
        .execute(&mut *db)
        .await?;
    // A guest may have approved adding the bot before the ordering host has
    // seated it. Withdraw the approval so a delayed offer cannot install it.
    sqlx::query(
        "DELETE FROM croffle.room_approvals WHERE author = $1 AND item = 'expand' \
         AND EXISTS (SELECT FROM jsonb_array_elements(owned) b WHERE b->0 = to_jsonb($2::bigint))",
    )
    .bind(owner)
    .bind(bot)
    .execute(&mut *db)
    .await?;
    let peers: Vec<String> = sqlx::query_scalar(
        "WITH removed AS (DELETE FROM croffle.bot_shares WHERE owner_id = $1 AND bot_id = $2 \
         RETURNING friend_id) SELECT l.peer FROM removed r JOIN croffle.social_links l \
         ON l.me = $1 AND l.peer = r.friend_id ORDER BY l.domain, l.peer",
    )
    .bind(owner)
    .bind(bot)
    .fetch_all(&mut *db)
    .await?;
    for user in peers {
        peer::publish(db, owner, &user, false).await?;
    }
    Ok(())
}
