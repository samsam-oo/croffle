//! The signals that end a croffle program.

/// Resolves on `SIGINT` or (on Unix) `SIGTERM`. Handlers are installed
/// before this returns, so an early signal is not lost.
#[cfg(unix)]
pub fn signal() -> Result<impl Future<Output = ()>, &'static str> {
    use tokio::signal::unix::{SignalKind, signal};
    const SIGNALS: &str = "could not install signal handlers";
    let mut interrupt = signal(SignalKind::interrupt()).map_err(|_| SIGNALS)?;
    let mut terminate = signal(SignalKind::terminate()).map_err(|_| SIGNALS)?;
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
        }
    })
}

#[cfg(not(unix))]
pub fn signal() -> Result<impl Future<Output = ()>, &'static str> {
    use tokio::signal::windows::{ctrl_break, ctrl_c, ctrl_close};
    const SIGNALS: &str = "could not install signal handlers";
    let mut interrupt = ctrl_c().map_err(|_| SIGNALS)?;
    let mut brk = ctrl_break().map_err(|_| SIGNALS)?;
    let mut close = ctrl_close().map_err(|_| SIGNALS)?;
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = brk.recv() => {}
            _ = close.recv() => {}
        }
    })
}
