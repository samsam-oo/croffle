//! The authenticated server speaks only for IDs bound to that domain. A
//! request ticket binds replies, acceptance, removal and grants to one edge;
//! neither a guessed ID nor an old conversation can establish a friendship.

mod grants;
mod profile;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgConnection, Postgres, Transaction};

use super::{directory, valid_id};
use crate::Fault;
use crate::federation::{self, settings};
use grants::Bot;
use profile::Profile;

pub(super) use grants::publish;
pub(crate) use profile::profiles;
pub(super) use profile::prune;

#[derive(Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Event {
    Request {
        ticket: String,
        username: String,
        profile: Profile,
    },
    Missing {
        ticket: String,
    },
    Resolved {
        ticket: String,
        target: String,
        profile: Profile,
    },
    Accept {
        ticket: String,
        actor: String,
        target: String,
    },
    End {
        ticket: String,
        actor: String,
        target: String,
    },
    Grants {
        ticket: String,
        actor: String,
        target: String,
        bots: Vec<Bot>,
    },
    Profile {
        profile: Profile,
    },
}

impl Event {
    async fn send(&self, db: &mut PgConnection, domain: &str) -> Result<(), Fault> {
        let body = serde_json::to_value(self).map_err(|_| Fault::Unavailable)?;
        federation::enqueue(db, domain, "social", body).await
    }
}

#[derive(sqlx::FromRow)]
pub(super) struct Link {
    domain: String,
    ticket: String,
}

pub(super) async fn link(
    db: &mut PgConnection,
    me: &str,
    peer: &str,
) -> Result<Option<Link>, Fault> {
    Ok(sqlx::query_as(
        "SELECT domain, ticket FROM croffle.social_links WHERE me = $1 AND peer = $2",
    )
    .bind(me)
    .bind(peer)
    .fetch_optional(db)
    .await?)
}

impl Link {
    pub(super) async fn changed(
        self,
        db: &mut PgConnection,
        me: &str,
        peer: &str,
        accept: bool,
    ) -> Result<(), Fault> {
        let Self { domain, ticket } = self;
        let actor = me.to_owned();
        let target = peer.to_owned();
        // Keep a block private. The peer loses the edge exactly as on a
        // rejection or removal. Unblocking never resurrects that edge.
        let event = if accept {
            settings::check(db, &domain).await?;
            Event::Accept {
                ticket,
                actor,
                target,
            }
        } else {
            Event::End {
                ticket,
                actor,
                target,
            }
        };
        event.send(db, &domain).await
    }
}

/// One local account row serializes all its remote requests. Count unresolved
/// addresses as well as visible contacts so responses always have a slot.
async fn capacity(db: &mut PgConnection, me: &str) -> Result<bool, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM croffle.social_links WHERE me = $1) + \
                (SELECT count(*) FROM croffle.blocks b JOIN croffle.remote_people p \
                     ON p.id = b.blocked_id WHERE b.owner_id = $1) + \
                (SELECT count(*) FROM croffle.social_requests WHERE me = $1 AND expires > now()) < 128",
    ).bind(me).fetch_one(db).await?)
}

pub(super) async fn request(db: &mut PgConnection, me: &str, input: &str) -> Result<(), Fault> {
    let input = input.trim();
    let Some((name, domain)) = input.split_once('@').filter(|(name, _)| !name.is_empty()) else {
        return super::request(db, me, &directory::username(input)?).await;
    };
    if name.trim() != name {
        return Err(Fault::Invalid);
    }
    let username = directory::username(name)?;
    if settings::domain(db).await?.as_deref() == Some(domain) {
        return super::request(db, me, &username).await;
    }
    settings::check(db, domain).await?;
    let profile = Profile::local(db, me).await?;
    let known: Option<String> = sqlx::query_scalar(
        "SELECT relation FROM croffle.social_contacts WHERE me = $1 AND username = $2 || '@' || $3",
    )
    .bind(me)
    .bind(&username)
    .bind(domain)
    .fetch_optional(&mut *db)
    .await?;
    if let Some(relation) = known {
        return Err(if relation == "blocked" {
            Fault::Invalid
        } else {
            Fault::Conflict
        });
    }
    if !capacity(db, me).await? {
        return Err(Fault::Limited);
    }
    let ticket = sqlx::query_scalar(
        "INSERT INTO croffle.social_requests AS r (me, domain, username, revision) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (workspace_id, me, domain, username) DO UPDATE SET ticket = EXCLUDED.ticket, \
            revision = EXCLUDED.revision, expires = EXCLUDED.expires WHERE r.expires <= now() RETURNING ticket",
    ).bind(me).bind(domain).bind(&username).bind(profile.revision)
        .fetch_optional(&mut *db).await?.ok_or(Fault::Conflict)?;
    Event::Request {
        ticket,
        username,
        profile,
    }
    .send(db, domain)
    .await
}

async fn blocked(db: &mut PgConnection, me: &str, peer: &str) -> Result<bool, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM croffle.blocks WHERE owner_id = $1 AND blocked_id = $2)",
    )
    .bind(me)
    .bind(peer)
    .fetch_one(db)
    .await?)
}

async fn connect(
    db: &mut PgConnection,
    me: &str,
    peer: &str,
    requester: &str,
    ticket: &str,
) -> Result<(), Fault> {
    sqlx::query(
        "INSERT INTO croffle.friends (left_id, right_id, requested_by, remote_ticket) \
         VALUES ($1, $2, $3, $4)",
    )
    .bind(me.min(peer))
    .bind(me.max(peer))
    .bind(requester)
    .bind(ticket)
    .execute(db)
    .await
    .map_err(directory::profile_error)?;
    Ok(())
}

/// Resolve only on the destination. Simultaneous proposals choose the
/// smaller requester ID on both servers, never an implicit acceptance.
async fn incoming(
    db: &mut PgConnection,
    domain: &str,
    ticket: &str,
    username: &str,
    from: &Profile,
) -> Result<Option<Profile>, Fault> {
    if !valid_id(ticket) || directory::username(username)? != username || !valid_id(&from.id) {
        return Err(Fault::Invalid);
    }
    let Some(me) = sqlx::query_as::<_, Profile>(
        "SELECT id, username, name, status, avatar, revision FROM croffle.users \
         WHERE username = $1 AND provisioned AND NOT suspended FOR NO KEY UPDATE",
    )
    .bind(username)
    .fetch_optional(&mut *db)
    .await?
    else {
        return Ok(None);
    };
    if blocked(db, &me.id, &from.id).await? || from.elsewhere(db, domain).await? {
        return Ok(None);
    }
    let crossed: Option<String> = sqlx::query_scalar(
        "SELECT ticket FROM croffle.social_requests \
         WHERE me = $1 AND domain = $2 AND username = $3 AND expires > now()",
    )
    .bind(&me.id)
    .bind(domain)
    .bind(&from.username)
    .fetch_optional(&mut *db)
    .await?;
    if let Some(outgoing) = crossed {
        if me.id < from.id {
            return Ok(None);
        }
        forget(db, domain, &outgoing).await?;
    }
    if link(db, &me.id, &from.id).await?.is_some() {
        // The original acknowledgement may have missed its deadline. Let
        // the same sender refresh an unanswered request without a new alert.
        let updated = sqlx::query(
            "UPDATE croffle.friends SET remote_ticket = $3 WHERE requested_by = $1 \
             AND $2 IN (left_id, right_id) AND NOT accepted",
        )
        .bind(&from.id)
        .bind(&me.id)
        .bind(ticket)
        .execute(&mut *db)
        .await?;
        if updated.rows_affected() == 0 {
            return Ok(None);
        }
        from.save(db, domain).await?;
    } else {
        if !capacity(db, &me.id).await? {
            return Ok(None);
        }
        from.save(db, domain).await?;
        connect(db, &me.id, &from.id, &from.id, ticket).await?;
    }
    Ok(Some(me))
}

async fn forget(db: &mut PgConnection, domain: &str, ticket: &str) -> Result<(), Fault> {
    sqlx::query("DELETE FROM croffle.social_requests WHERE domain = $1 AND ticket = $2")
        .bind(domain)
        .bind(ticket)
        .execute(db)
        .await?;
    Ok(())
}

async fn resolved(
    db: &mut PgConnection,
    domain: &str,
    ticket: String,
    target: String,
    profile: Profile,
) -> Result<(), Fault> {
    let user = sqlx::query_as::<_, (bool, i64)>(
        "SELECT suspended, revision FROM croffle.users WHERE id = $1 AND provisioned FOR NO KEY UPDATE",
    ).bind(&target).fetch_optional(&mut *db).await?.ok_or(Fault::Forbidden)?;
    let pending: Option<i64> = sqlx::query_scalar(
        "DELETE FROM croffle.social_requests WHERE ticket = $1 AND me = $2 AND domain = $3 \
         AND username = $4 AND expires > now() RETURNING revision",
    )
    .bind(&ticket)
    .bind(&target)
    .bind(domain)
    .bind(&profile.username)
    .fetch_optional(&mut *db)
    .await?;
    let revision = pending.ok_or(Fault::Forbidden)?;
    if user.0
        || blocked(db, &target, &profile.id).await?
        || link(db, &target, &profile.id).await?.is_some()
        || profile.elsewhere(db, domain).await?
    {
        return Event::End {
            ticket,
            actor: target,
            target: profile.id,
        }
        .send(db, domain)
        .await;
    }
    profile.save(db, domain).await?;
    connect(db, &target, &profile.id, &target, &ticket).await?;
    if revision != user.1 {
        Event::Profile {
            profile: Profile::local(db, &target).await?,
        }
        .send(db, domain)
        .await?;
    }
    Ok(())
}

/// Never let a foreign actor select a local principal or a relationship
/// between two other parties. Revocation also works during suspension.
async fn authorize(
    db: &mut PgConnection,
    domain: &str,
    ticket: &str,
    actor: &str,
    target: &str,
) -> Result<bool, Fault> {
    // Re-read the edge *after* acquiring the local lock. A block or a
    // removal followed by a new request can commit while we wait.
    sqlx::query("SELECT FROM croffle.users WHERE id = $1 AND provisioned FOR NO KEY UPDATE")
        .bind(target)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(Fault::Forbidden)?;
    sqlx::query_scalar(
        "SELECT accepted FROM croffle.social_links \
         WHERE me = $1 AND peer = $2 AND domain = $3 AND ticket = $4",
    )
    .bind(target)
    .bind(actor)
    .bind(domain)
    .bind(ticket)
    .fetch_optional(db)
    .await?
    .ok_or(Fault::Forbidden)
}

pub(crate) async fn receive(
    tx: &mut Transaction<'_, Postgres>,
    domain: &str,
    body: Value,
) -> Result<Vec<String>, Fault> {
    let db = &mut **tx;
    let event: Event = serde_json::from_value(body).map_err(|_| Fault::Invalid)?;
    let recipients = match &event {
        Event::Request { username, .. } => {
            sqlx::query_scalar("SELECT id FROM croffle.users WHERE username = $1 AND provisioned")
                .bind(username)
                .fetch_all(&mut *db)
                .await?
        }
        Event::Missing { ticket } => {
            sqlx::query_scalar(
                "SELECT me FROM croffle.social_requests WHERE domain = $1 AND ticket = $2",
            )
            .bind(domain)
            .bind(ticket)
            .fetch_all(&mut *db)
            .await?
        }
        Event::Resolved { target, .. }
        | Event::Accept { target, .. }
        | Event::End { target, .. }
        | Event::Grants { target, .. } => vec![target.clone()],
        Event::Profile { profile } => {
            sqlx::query_scalar(
                "SELECT me FROM croffle.social_links WHERE domain = $1 AND peer = $2",
            )
            .bind(domain)
            .bind(&profile.id)
            .fetch_all(&mut *db)
            .await?
        }
    };
    match event {
        Event::Request {
            ticket,
            username,
            profile,
        } => {
            let answer = match incoming(db, domain, &ticket, &username, &profile).await? {
                Some(me) => Event::Resolved {
                    ticket,
                    target: profile.id,
                    profile: me,
                },
                None => Event::Missing { ticket },
            };
            // Use the same destination lock as the sender. Never change a
            // leased envelope whose exact bytes may still be verified.
            sqlx::query(
                "INSERT INTO croffle.federation_sent AS s (domain, last_sent) VALUES ($1, 1) \
                 ON CONFLICT (workspace_id, domain) DO UPDATE SET last_sent = s.last_sent",
            )
            .bind(domain)
            .execute(&mut *db)
            .await?;
            if let Event::Resolved {
                target, profile, ..
            } = &answer
            {
                sqlx::query(
                    "DELETE FROM croffle.federation_outbox \
                     WHERE domain = $1 AND kind = 'social' AND body->>'op' = 'resolved' \
                       AND body->>'target' = $2 AND body->'profile'->>'id' = $3 \
                       AND proof IS NULL AND attempts = 0",
                )
                .bind(domain)
                .bind(target)
                .bind(&profile.id)
                .execute(&mut *db)
                .await?;
            }
            let replies: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM croffle.federation_outbox WHERE domain = $1 \
                 AND kind = 'social' AND body->>'op' IN ('missing', 'resolved')",
            )
            .bind(domain)
            .fetch_one(&mut *db)
            .await?;
            if replies >= 64 {
                return Err(Fault::Limited);
            }
            answer.send(db, domain).await
        }
        Event::Missing { ticket } => forget(db, domain, &ticket).await,
        Event::Resolved {
            ticket,
            target,
            profile,
        } => resolved(db, domain, ticket, target, profile).await,
        Event::Accept {
            ticket,
            actor,
            target,
        } => {
            authorize(db, domain, &ticket, &actor, &target).await?;
            sqlx::query(
                "UPDATE croffle.friends SET accepted = true WHERE remote_ticket = $1 \
                         AND requested_by = $2 AND $3 IN (left_id, right_id) AND NOT accepted",
            )
            .bind(ticket)
            .bind(target)
            .bind(actor)
            .execute(db)
            .await?;
            Ok(())
        }
        Event::End {
            ticket,
            actor,
            target,
        } => {
            // A rejection can overtake delivery of the initial profile.
            let pending = sqlx::query(
                "DELETE FROM croffle.social_requests WHERE domain = $1 AND ticket = $2 AND me = $3",
            )
            .bind(domain)
            .bind(&ticket)
            .bind(&target)
            .execute(&mut *db)
            .await?;
            if pending.rows_affected() == 0 {
                authorize(db, domain, &ticket, &actor, &target).await?;
                sqlx::query("DELETE FROM croffle.friends WHERE left_id = $1 AND right_id = $2 AND remote_ticket = $3")
                    .bind(actor.as_str().min(&target)).bind(actor.as_str().max(&target))
                    .bind(ticket).execute(&mut *db).await?;
                prune(db, &actor).await?;
            }
            Ok(())
        }
        Event::Grants {
            ticket,
            actor,
            target,
            bots,
        } => {
            if !authorize(db, domain, &ticket, &actor, &target).await? {
                return Err(Fault::Forbidden);
            }
            grants::receive(db, &actor, &target, bots).await
        }
        Event::Profile { profile } => profile.update(db, domain).await,
    }?;
    Ok(recipients)
}

/// Under another domain of ours every peer has to be added again. Deleting an
/// edge closes its chats and withdraws its bots, as any removal does, but no
/// event tells the peer: the name its ticket belongs to is gone.
pub(crate) async fn sever(db: &mut PgConnection) -> Result<(), Fault> {
    // The policy lock is already exclusive. Do not wait for an editor
    // holding a profile while it waits to check that policy.
    let unused: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM croffle.remote_people ORDER BY id FOR UPDATE SKIP LOCKED",
    )
    .fetch_all(&mut *db)
    .await?;
    for sql in [
        "DELETE FROM croffle.friends WHERE remote_ticket IS NOT NULL",
        "DELETE FROM croffle.social_requests",
        "DELETE FROM croffle.social_updates",
    ] {
        sqlx::query(sql).execute(&mut *db).await?;
    }
    for id in unused {
        prune(db, &id).await?;
    }
    Ok(())
}

/// Revalidate queued disclosures, including after a policy hold. Ending an
/// edge is always safe because the receiving side also checks its ticket.
pub(crate) async fn deliverable(
    db: &mut PgConnection,
    domain: &str,
    body: &Value,
) -> Result<bool, Fault> {
    let event = Event::deserialize(body).map_err(|_| Fault::Invalid)?;
    match event {
        Event::Missing { .. } | Event::End { .. } => Ok(true),
        Event::Request { ticket, profile, .. } => Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM croffle.social_requests r JOIN croffle.users u ON u.id = r.me \
             WHERE r.ticket = $1 AND r.domain = $2 AND r.me = $3 AND r.expires > now() AND NOT u.suspended)",
        ).bind(ticket).bind(domain).bind(profile.id).fetch_one(db).await?),
        Event::Profile { profile } => profile.current(db, domain).await,
        Event::Resolved { ticket, target, profile: Profile { id: actor, .. } }
        | Event::Accept { ticket, actor, target } => Ok(link(db, &actor, &target).await?
            .is_some_and(|l| l.domain == domain && l.ticket == ticket)),
        Event::Grants { ticket, actor, target, bots } => Ok(link(db, &actor, &target).await?
            .is_some_and(|l| l.domain == domain && l.ticket == ticket)
            && grants::snapshot(db, &actor, &target).await? == bots),
    }
}
