use serde_json::{Value, json};

use super::{Auth, FILES, Fault, Hub, Kind, PgPool, Reply, SHELL};

impl Hub {
    /// One link-local coding worker action. Never reissue a command on a new link.
    pub async fn acp(
        &self,
        pool: &PgPool,
        device: i64,
        bot: i64,
        node: i64,
        args: Value,
    ) -> Result<Value, Fault> {
        let stop = args["op"] == "stop";
        let scope = if stop { 0 } else { SHELL | FILES };
        let check = || async {
            Auth::new(pool.clone()).check(device, Kind::Device).await?;
            self.allowed_for(pool, node, scope, bot).await
        };
        if !stop {
            check().await?;
        }
        let answer = self.task(node, scope, "croffle/acp", Some(args)).await?;
        if !stop {
            check().await?;
            self.current(node, answer.conn, scope)?;
        }
        let (id, text) = answer.plain()?;
        let reply: Reply<Value> = serde_json::from_str(&text).map_err(|_| Fault::Unavailable)?;
        if reply.jsonrpc != "2.0" || reply.id != id {
            return Err(Fault::Unavailable);
        }
        match (reply.result, reply.error) {
            (Some(value), None) if value.is_object() => Ok(value),
            (None, Some(error)) if error.code == -32601 => Ok(json!({"error":"unsupported_node"})),
            _ => Err(Fault::Unavailable),
        }
    }
}
