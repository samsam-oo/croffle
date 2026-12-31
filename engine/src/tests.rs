//! Unit tests that run a whole engine.

mod channel_tools;
mod integrations;

impl crate::testing::Served for crate::http::AppState {
    fn pool(&self) -> &crate::db::PgPool {
        &self.pool
    }

    fn router(&self) -> axum::Router {
        crate::http::router(self.clone())
    }
}
