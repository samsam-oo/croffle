//! Live routing for the older, environment-credentialled adapters.

use std::borrow::Cow;

use super::*;

impl Channels {
    /// The saved sponsor and rooms, using only credentials enabled at
    /// startup. Environment room variables seed the setting at startup;
    /// subsequent saved changes win until the next process start.
    /// No provider is contacted and no setting is written.
    pub async fn linked<'a>(&'a self, pool: &PgPool) -> Result<Cow<'a, Self>, Fault> {
        if self.adapters.is_empty() {
            return Ok(Cow::Borrowed(self));
        }
        let saved: Option<sqlx::types::Json<Rooms>> =
            sqlx::query_scalar("SELECT value FROM croffle.settings WHERE key = $1")
                .bind(SETTING)
                .fetch_optional(pool)
                .await?;
        let Some(sqlx::types::Json(saved)) = saved else {
            return Ok(Cow::Borrowed(self));
        };
        let room = |platform| match platform {
            "slack" => saved.slack.as_deref(),
            "discord" => saved.discord.as_deref(),
            "telegram" => saved.telegram.as_deref(),
            _ => None,
        };
        if saved.sponsor == self.sponsor
            && self
                .adapters
                .iter()
                .all(|adapter| room(adapter.platform()) == Some(adapter.room()))
        {
            return Ok(Cow::Borrowed(self));
        }
        let mut adapters = Vec::with_capacity(self.adapters.len());
        for adapter in &self.adapters {
            if let Some(room) = room(adapter.platform()) {
                adapters.push(if room == adapter.room() {
                    Arc::clone(adapter)
                } else {
                    adapter.relink(room)?
                });
            }
        }
        Ok(Cow::Owned(Self {
            sponsor: saved.sponsor,
            adapters,
            managed: Arc::clone(&self.managed),
        }))
    }
}
