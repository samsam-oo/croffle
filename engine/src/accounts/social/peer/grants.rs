//! Standing grants travel in one direction as complete public sets. Room
//! access is never part of the wire type.

use serde::{Deserialize, Serialize};
use sqlx::PgConnection;

use super::{Event, link, settings};
use crate::{Fault, people};

#[derive(Deserialize, Serialize, sqlx::FromRow)]
#[serde(deny_unknown_fields)]
pub(in crate::accounts::social) struct Bot {
    id: i64,
    name: String,
    allow_bots: bool,
}

// Older queued grants can carry either value. Revalidate the actual public
// grant (including its frozen name), not the obsolete wire flag.
impl PartialEq for Bot {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.name == other.name
    }
}

pub(super) async fn snapshot(
    db: &mut PgConnection,
    owner: &str,
    peer: &str,
) -> Result<Vec<Bot>, Fault> {
    Ok(sqlx::query_as(
        "SELECT bot_id AS id, bot_name AS name, true AS allow_bots FROM croffle.bot_shares \
         WHERE owner_id = $1 AND friend_id = $2 ORDER BY bot_id",
    )
    .bind(owner)
    .bind(peer)
    .fetch_all(db)
    .await?)
}

pub(in crate::accounts::social) async fn publish(
    db: &mut PgConnection,
    owner: &str,
    peer: &str,
    adding: bool,
) -> Result<(), Fault> {
    let Some(link) = link(db, owner, peer).await? else {
        return Ok(());
    };
    // Revocation must work locally even while the peer is administratively off.
    if adding {
        settings::check(db, &link.domain).await?;
    }
    let bots = snapshot(db, owner, peer).await?;
    Event::Grants {
        ticket: link.ticket,
        actor: owner.to_owned(),
        target: peer.to_owned(),
        bots,
    }
    .send(db, &link.domain)
    .await
}

pub(super) async fn receive(
    db: &mut PgConnection,
    owner: &str,
    peer: &str,
    bots: Vec<Bot>,
) -> Result<(), Fault> {
    if bots.len() > 64 {
        return Err(Fault::Invalid);
    }
    let mut ids = Vec::with_capacity(bots.len());
    let mut names = Vec::with_capacity(bots.len());
    for bot in bots {
        if bot.id <= 0
            || ids.last().is_some_and(|id| *id >= bot.id)
            || bot.name.chars().count() > 64
        {
            return Err(Fault::Invalid);
        }
        people::label(&bot.name, 64 * 4)?;
        ids.push(bot.id);
        names.push(bot.name);
    }
    // A different frozen label denotes a new grant after revocation. Run
    // the same room closures as a local revocation before inserting it.
    sqlx::query(
        "DELETE FROM croffle.bot_shares s WHERE owner_id = $1 AND friend_id = $2 \
         AND NOT EXISTS (SELECT FROM unnest($3::bigint[], $4::text[]) b(id, name) \
                         WHERE b.id = s.bot_id AND b.name = s.bot_name)",
    )
    .bind(owner)
    .bind(peer)
    .bind(&ids)
    .bind(&names)
    .execute(&mut *db)
    .await?;
    if !ids.is_empty() {
        sqlx::query(
            "INSERT INTO croffle.bot_shares (owner_id, friend_id, bot_id, bot_name, allow_bots, rules) \
             SELECT $1, $2, id, name, true, '' FROM unnest($3::bigint[], $4::text[]) AS grants(id, name) \
             ON CONFLICT (workspace_id, owner_id, friend_id, bot_id) DO NOTHING",
        )
        .bind(owner)
        .bind(peer)
        .bind(ids)
        .bind(names)
        .execute(db)
        .await?;
    }
    Ok(())
}
