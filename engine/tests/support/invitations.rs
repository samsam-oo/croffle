//! Shared rooms of invitation codes, which nobody can create or join any
//! more, as the last release that could do so left them.

use std::sync::atomic::{AtomicU32, Ordering};

use aws_lc_rs::hkdf::{HKDF_SHA256, Salt};
use croffle_engine::db::PgPool;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// The secret key of an engine that joined a room, for [`credential`].
pub const ROOT: &str = "0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f";
/// The digest of the invitation such an engine redeemed.
const INVITE: [u8; 32] = [7; 32];

pub fn member(id: &str, name: &str, bot: Option<&str>, allow_bots: bool) -> Value {
    json!({"id":id, "name":name, "bot":bot, "allow_bots":allow_bots})
}

/// An open room, of which the first member is the host.
pub fn lobby(title: &str, members: &[Value]) -> Value {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let seed = format!("{title}{}", NEXT.fetch_add(1, Ordering::Relaxed));
    let id = hex::encode(&Sha256::digest(seed.as_bytes())[..16]);
    json!({"id":id, "title":title, "host":members[0]["id"], "status":"open",
           "members":members, "messages":[]})
}

pub fn text(value: &Value) -> &str {
    value.as_str().expect("text")
}

/// The copy of the host, in its `workspace`.
pub async fn hosted(control: &PgPool, workspace: &PgPool, room: &Value, bot: Option<i64>) {
    sqlx::query(
        "INSERT INTO croffle.people_rooms (id, me, bot_id, timeline) VALUES ($1, $2, $3, $4)",
    )
    .bind(text(&room["id"]))
    .bind(text(&room["host"]))
    .bind(bot)
    .bind(room)
    .execute(workspace)
    .await
    .expect("hosted room");
    sqlx::query("INSERT INTO croffle.people_hosts (room, user_id) VALUES ($1, $2)")
        .bind(text(&room["id"]))
        .bind(text(&room["host"]))
        .execute(control)
        .await
        .expect("host in the directory");
}

/// An open room that the owner of this installation started alone.
pub async fn own(pool: &PgPool, title: &str) -> Value {
    let owner: String = sqlx::query_scalar("SELECT id FROM croffle.users WHERE is_primary")
        .fetch_one(pool)
        .await
        .expect("owner");
    let room = lobby(title, &[member(&owner, "Owner", None, false)]);
    hosted(pool, pool, &room, None).await;
    room
}

/// Lets `member` in with `key`, in the workspace of the host.
pub async fn admitted(workspace: &PgPool, room: &Value, member: &str, key: &str) {
    sqlx::query("INSERT INTO croffle.people_guests (room, member, key_hash) VALUES ($1, $2, $3)")
        .bind(text(&room["id"]))
        .bind(member)
        .bind(Sha256::digest(key.as_bytes()).as_slice())
        .execute(workspace)
        .await
        .expect("guest");
}

/// The copy of the guest `me` of the host at `origin`.
pub async fn joined(workspace: &PgPool, room: &Value, me: &str, bot: Option<i64>, origin: &str) {
    sqlx::query(
        "INSERT INTO croffle.people_rooms (id, me, bot_id, timeline, origin, invite_hash) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(text(&room["id"]))
    .bind(me)
    .bind(bot)
    .bind(room)
    .bind(origin)
    .bind(INVITE.as_slice())
    .execute(workspace)
    .await
    .expect("joined room");
}

/// The key that an engine with the secret key [`ROOT`] uses for `room`.
pub fn credential(origin: &str, room: &Value, me: &str) -> String {
    let root = hex::decode(ROOT).expect("root key");
    let context = Sha256::new()
        .chain_update(origin)
        .chain_update(text(&room["id"]))
        .chain_update(me)
        .chain_update(INVITE)
        .finalize();
    hex::encode(derive(&derive(&root, b"croffle.people.guest.v1"), &context))
}

fn derive(root: &[u8], domain: &[u8]) -> [u8; 32] {
    let mut key = [0; 32];
    Salt::new(HKDF_SHA256, b"croffle.engine.secrets.v2")
        .extract(root)
        .expand(&[domain], HKDF_SHA256)
        .and_then(|okm| okm.fill(&mut key))
        .expect("derived key");
    key
}
