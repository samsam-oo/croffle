//! Explicit device-authorized updates; no URL or background installation API.
use super::releases::number;
use super::*;

const RECONNECT_LIMIT: Duration = Duration::from_secs(300);

#[derive(Clone, Default, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Status {
    version: String,
    platform: String,
    daemon: bool,
    can_update: bool,
    busy: bool,
    state: String,
    target: String,
    error: String,
}

impl Status {
    fn valid(&self) -> bool {
        number(&self.version).is_some()
            && self.version.len() <= 64
            && self.platform.len() <= 64
            && !self.platform.is_empty()
            && self
                .platform
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            && matches!(
                self.state.as_str(),
                "idle" | "busy" | "downloading" | "verifying" | "restarting" | "done" | "failed"
            )
            && (self.target.is_empty()
                || (self.target.len() <= 64 && number(&self.target).is_some()))
            && self.error.len() <= 1024
            && !self.error.chars().any(char::is_control)
            && (!self.can_update || self.daemon)
    }
}

pub(super) struct Tracked {
    conn: u64,
    status: Status,
    pending: Option<(String, Instant)>,
}

impl Tracked {
    pub(super) fn updating(&mut self, conn: u64) -> bool {
        self.expire();
        self.conn == conn
            && (self.pending.is_some()
                || matches!(
                    self.status.state.as_str(),
                    "downloading" | "verifying" | "restarting"
                ))
    }

    pub(super) fn keep_on_disconnect(&self) -> bool {
        self.pending.is_some()
    }

    fn expire(&mut self) {
        if self
            .pending
            .as_ref()
            .is_some_and(|(_, since)| since.elapsed() >= RECONNECT_LIMIT)
        {
            self.pending = None;
            self.status.state = "failed".into();
            self.status.error = "update result unknown; reconnect timed out".into();
        }
    }
}

#[derive(Serialize)]
struct View {
    #[serde(flatten)]
    status: Status,
    online: bool,
    supported: bool,
    latest_version: String,
    available: bool,
    release_error: String,
    manual_command: &'static str,
    verification: &'static str,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    version: String,
    force: bool,
}

/// The account owns its workspace's nodes. Directory managers do not gain cross-workspace access.
async fn authorized(state: &Services, device: i64, node: i64) -> Result<(), Fault> {
    let id = state.accounts.id().await?;
    let manager: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.users WHERE id = $1 AND provisioned AND NOT suspended AND role IN ('owner', 'admin'))",
    ).bind(id).fetch_one(state.accounts.control()).await?;
    if !manager {
        return Err(Fault::Forbidden);
    }
    let owner: Option<Option<i64>> = sqlx::query_scalar(
        "SELECT linked_device_id FROM croffle.devices WHERE id = $1 AND kind = 'node'",
    )
    .bind(node)
    .fetch_optional(&state.pool)
    .await?;
    match owner {
        Some(None) => Ok(()),
        Some(Some(owner)) if owner == device => Ok(()),
        Some(Some(_)) => Err(Fault::Forbidden),
        None => Err(Fault::Invalid),
    }
}

impl Hub {
    /// Takes what a node says of itself; whether that is news. A node repeats
    /// it every second, and each page reads all of it again on any news.
    pub(super) fn update_status(&self, node: i64, conn: u64, text: &str) -> Result<bool, Fault> {
        if !text.trim_ascii_start().starts_with('{') {
            return Err(Fault::Invalid);
        }
        let status: Status = serde_json::from_str(text).map_err(|_| Fault::Invalid)?;
        if !status.valid() {
            return Err(Fault::Invalid);
        }
        let mut table = self.table();
        if !table.links.get(&node).is_some_and(|link| link.conn == conn) {
            return Err(Fault::Forbidden);
        }
        let previous = table.updates.remove(&node);
        let before = previous
            .as_ref()
            .map(|tracked| (tracked.conn, tracked.status.clone()));
        let pending = previous.and_then(|tracked| tracked.pending);
        let mut tracked = Tracked {
            conn,
            status,
            pending,
        };
        if let Some((target, _)) = &tracked.pending {
            if tracked.status.version == *target {
                tracked.status.state = "done".into();
                tracked.status.target = target.clone();
                tracked.status.error.clear();
                tracked.pending = None;
            } else if matches!(tracked.status.state.as_str(), "failed" | "busy") {
                tracked.pending = None;
            } else if tracked.status.state == "idle" {
                // Old process can reconnect during a download. Never claim success from a socket alone.
                tracked.status.state = "restarting".into();
                tracked.status.target = target.clone();
            }
        }
        tracked.expire();
        let news =
            before.is_none_or(|(conn, status)| conn != tracked.conn || status != tracked.status);
        table.updates.insert(node, tracked);
        Ok(news)
    }

    fn update_view(
        &self,
        node: i64,
        release: Option<&super::releases::Release>,
        release_error: String,
    ) -> View {
        let mut table = self.table();
        let conn = table.links.get(&node).map(|link| link.conn);
        let in_flight = table.tasks.values().any(|task| task.node == node)
            || table.streams.values().any(|stream| stream.node == node);
        let tracked = table.updates.get_mut(&node);
        let supported = tracked
            .as_ref()
            .is_some_and(|tracked| conn == Some(tracked.conn));
        let mut status = if let Some(tracked) = tracked {
            tracked.expire();
            tracked.status.clone()
        } else {
            Status {
                state: "idle".into(),
                ..Status::default()
            }
        };
        status.busy |= in_flight;
        let latest_version = release
            .and_then(|release| release.version())
            .unwrap_or_default()
            .to_owned();
        let available = supported
            && conn.is_some()
            && status.daemon
            && status.can_update
            && !matches!(
                status.state.as_str(),
                "downloading" | "verifying" | "restarting"
            )
            && release_error.is_empty()
            && release.is_some_and(|release| release.available(&status.platform))
            && number(&latest_version)
                .zip(number(&status.version))
                .is_some_and(|(new, old)| new > old);
        View {
            status,
            online: conn.is_some(),
            supported,
            latest_version,
            available,
            release_error,
            manual_command: "cargo install --path node --locked --force --bin croffle",
            verification: "github_https_sha256_no_signature",
        }
    }

    /// Whether the connected node told its version, so that a newer one is news
    /// even for a node that only its own computer can update.
    fn update_reported(&self, node: i64) -> bool {
        let table = self.table();
        table.links.get(&node).is_some_and(|link| {
            table
                .updates
                .get(&node)
                .is_some_and(|tracked| tracked.conn == link.conn)
        })
    }

    fn update_capable(&self, node: i64) -> bool {
        let table = self.table();
        table.links.get(&node).is_some_and(|link| {
            table.updates.get(&node).is_some_and(|tracked| {
                tracked.conn == link.conn && tracked.status.daemon && tracked.status.can_update
            })
        })
    }

    fn start_update(
        &self,
        node: i64,
        body: Start,
        release: &super::releases::Release,
        stored_busy: bool,
    ) -> Result<(), Fault> {
        let mut table = self.table();
        {
            let Table { links, updates, .. } = &mut *table;
            updates.retain(|node, tracked| {
                links.contains_key(node)
                    || tracked
                        .pending
                        .as_ref()
                        .is_some_and(|(_, since)| since.elapsed() < RECONNECT_LIMIT)
            });
        }
        let link = table.links.get(&node).ok_or(Fault::Unavailable)?;
        let (conn, frames) = (link.conn, link.frames.clone());
        let in_flight = table.tasks.values().any(|task| task.node == node)
            || table.streams.values().any(|stream| stream.node == node);
        let tracked = table
            .updates
            .get_mut(&node)
            .filter(|tracked| tracked.conn == conn)
            .ok_or(Fault::Conflict)?;
        tracked.expire();
        let status = &tracked.status;
        if !status.daemon
            || !status.can_update
            || !release.available(&status.platform)
            || release.version() != Some(body.version.as_str())
            || !number(&body.version)
                .zip(number(&status.version))
                .is_some_and(|(new, old)| new > old)
        {
            return Err(Fault::Conflict);
        }
        if tracked.pending.is_some()
            || matches!(
                status.state.as_str(),
                "downloading" | "verifying" | "restarting"
            )
        {
            return Err(Fault::Conflict);
        }
        if (status.busy || in_flight || stored_busy) && !body.force {
            return Err(Fault::Conflict);
        }
        // Reserve queue space synchronously under the hub lock. Failure never marks a request started.
        frames
            .try_send(Frame {
                kind: "update".into(),
                text: json!({"version":body.version,"force":body.force}).to_string(),
                ..Frame::default()
            })
            .map_err(|_| Fault::Unavailable)?;
        tracked.status.state = "downloading".into();
        tracked.status.target = body.version.clone();
        tracked.status.error.clear();
        tracked.pending = Some((body.version, Instant::now()));
        Ok(())
    }
}

async fn stored_busy(pool: &PgPool, node: i64) -> Result<bool, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.background_commands WHERE node_id = $1 AND state IN ('starting', 'running')) \
         OR EXISTS (SELECT 1 FROM croffle.acp_sessions WHERE node_id = $1 AND ended_at IS NULL)",
    ).bind(node).fetch_one(pool).await?)
}
pub async fn status(
    State(state): State<Services>,
    node: Result<Path<i64>, PathRejection>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let device = api::device(&state, &headers).await?;
        let Path(node) = node.map_err(|_| Fault::Invalid)?;
        authorized(&state, device, node).await?;
        let busy = stored_busy(&state.pool, node).await?;
        let (release, error) = if state.nodes.update_reported(node) {
            super::releases::latest().await
        } else {
            (None, String::new())
        };
        let mut view = state.nodes.update_view(node, release.as_deref(), error);
        view.status.busy |= busy;
        Ok::<_, Fault>(view)
    }
    .await;
    match result {
        Ok(view) => api::respond(StatusCode::OK, &view),
        Err(fault) => http::fault(fault),
    }
}

pub async fn start(
    State(state): State<Services>,
    node: Result<Path<i64>, PathRejection>,
    request: Request,
) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let Ok(Path(node)) = node else {
        return http::fault(Fault::Invalid);
    };
    if let Err(fault) = authorized(&state, device, node).await {
        return http::fault(fault);
    }
    let body: Start = match api::read_json_within(request, 1024).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    if body.version.len() > 64 || number(&body.version).is_none() {
        return http::fault(Fault::Invalid);
    }
    if !state.nodes.update_capable(node) {
        return http::fault(Fault::Conflict);
    }
    let (release, error) = super::releases::latest().await;
    let Some(release) = release.filter(|_| error.is_empty()) else {
        return http::fault(Fault::Unavailable);
    };
    // Recheck after the network await; revocation/suspension may have happened meanwhile.
    if let Err(fault) = state.auth.check(device, Kind::Device).await {
        return http::fault(fault);
    }
    if let Err(fault) = authorized(&state, device, node).await {
        return http::fault(fault);
    }
    let busy = match stored_busy(&state.pool, node).await {
        Ok(busy) => busy,
        Err(fault) => return http::fault(fault),
    };
    match state.nodes.start_update(node, body, &release, busy) {
        Ok(()) => {
            state
                .changes
                .publish(croffle_proto::v1::RpcMethod::NodeUpdateStatus);
            let mut view = state.nodes.update_view(node, Some(&release), error);
            view.status.busy |= busy;
            api::respond(StatusCode::ACCEPTED, &view)
        }
        Err(fault) => http::fault(fault),
    }
}

#[cfg(test)]
mod tests;
