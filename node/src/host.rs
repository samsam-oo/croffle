//! The computer's host name, which the engine shows as the node's name until
//! the user gives it another one in the app.

use crate::wire;

/// This computer's full host name as the system reports it, `.local` or a
/// domain included. Empty when it is not a name [`wire::is_hostname`]
/// allows; the app then shows the node's number.
pub fn name() -> String {
    #[cfg(unix)]
    let system = rustix::system::uname();
    #[cfg(unix)]
    let host = system.nodename().to_str().unwrap_or_default();
    #[cfg(windows)]
    let system = std::env::var("COMPUTERNAME").unwrap_or_default();
    #[cfg(windows)]
    let host = system.as_str();
    if wire::is_hostname(host) {
        host.to_owned()
    } else {
        String::new()
    }
}
