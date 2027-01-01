//! Re-seals the files of earlier engines, at startup only.
//!
//! Earlier engines sealed their files directly under the engine's root key;
//! now each kind has a key derived from it. [`migrate`] brings every file a
//! row still names to the current format before the derived keys are
//! published, so nothing else ever reads the old one. A file already in the
//! current format is only checked, so a restart after an interrupted run
//! finishes the rest.
//!
//! Rows are read and locked, never changed: IDs, generations, and statuses
//! stay, and with them the approvals bound to them. Files no row names are
//! left to the sweeps of their stores.

use std::path::Path;

use crate::db::PgPool;

use crate::mcp::oauth::store::{self, Vault};
use crate::nodes::browser::proxy;
use crate::{Fault, integrations, settings, vault};

/// One kind of sealed file.
struct Kind {
    /// Its directory inside the AI home.
    dir: &'static str,
    /// Leads the associated data of its files and names its key.
    domain: &'static [u8],
    /// Locks the rows that name its files, in ID order, and answers each
    /// file's ID, scope, and generation.
    files: &'static str,
}

/// Every kind, in the order their rows are locked. `FOR NO KEY UPDATE` keeps
/// out every writer of a file or its row, but not rows that reference one.
const KINDS: [Kind; 5] = [
    // The URL comes from the whole registry, not a bot's view of it: a
    // server without bots keeps its sign-in.
    Kind {
        dir: store::DIR,
        domain: store::DOMAIN,
        files: "SELECT g.server_id, \
                    (SELECT server ->> 'url' FROM croffle.settings s, \
                         jsonb_array_elements(s.value -> 'servers') server \
                     WHERE s.key = 'mcp' AND server ->> 'id' = g.server_id), \
                    g.generation \
                FROM croffle.mcp_oauth_grants g \
                ORDER BY g.server_id FOR NO KEY UPDATE OF g",
    },
    Kind {
        dir: integrations::vault::DIR,
        domain: integrations::vault::DOMAIN,
        files: "SELECT id, provider, generation FROM croffle.integration_profiles \
                ORDER BY id FOR NO KEY UPDATE",
    },
    Kind {
        dir: super::CHANNEL_DIR,
        domain: super::CHANNEL_DOMAIN,
        files: "SELECT id, provider, generation FROM croffle.channel_connections \
                ORDER BY id FOR NO KEY UPDATE",
    },
    Kind {
        dir: super::NOTIFICATION_DIR,
        domain: super::NOTIFICATION_DOMAIN,
        files: "SELECT device_id::text, scope, generation FROM croffle.notifications \
                ORDER BY device_id, web_push FOR NO KEY UPDATE",
    },
    // Not locked: there never was an earlier format, so these are only
    // checked. One that is replaced meanwhile is missing, which is fine.
    Kind {
        dir: proxy::DIR,
        domain: proxy::DOMAIN,
        files: "SELECT id::text, browser_proxy, browser_proxy_generation \
                FROM croffle.bot_records \
                WHERE browser_proxy_generation IS NOT NULL ORDER BY id",
    },
];

/// Re-seals every file a row names under the keys derived from `root`, in
/// the AI home `home`. A missing file is left to its store. Any other
/// failure, also a file that `root` does not open, is an error, whatever the
/// status of its row.
///
/// One transaction holds the MCP server lock and then the rows of all
/// [`KINDS`] until all files are written. The stores replace or stop naming
/// a file only under its row's lock, so an engine starting or refreshing a
/// token at the same time waits and never has its file replaced by an older
/// one.
pub(super) async fn migrate(pool: &PgPool, root: &[u8; 32], home: &Path) -> Result<(), Fault> {
    let mut tx = pool.begin().await?;
    settings::lock_mcp(&mut tx).await?;
    for kind in &KINDS {
        let files: Vec<(String, Option<String>, String)> =
            sqlx::query_as(kind.files).fetch_all(&mut *tx).await?;
        if files.is_empty() {
            continue;
        }
        let vault = Vault::new(root, home.to_path_buf(), kind.dir, kind.domain)?;
        for (id, scope, generation) in &files {
            // Without its scope, the URL of a registered server, a file
            // cannot be checked.
            scope
                .as_deref()
                .ok_or(Fault::Unavailable)
                .and_then(|scope| vault.migrate(id, scope, generation, root))
                .inspect_err(|fault| {
                    tracing::error!(
                        dir = kind.dir,
                        error = fault.code(),
                        "a sealed file does not open with the engine's secret key or could \
                         not be re-sealed"
                    );
                })?;
        }
    }
    vault::check_files(pool, &mut tx, root, home).await?;
    Ok(tx.commit().await?)
}
