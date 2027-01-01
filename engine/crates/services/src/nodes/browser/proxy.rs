//! The proxy of each bot's browser, or none for a direct connection.
//!
//! Address and username are columns of `croffle.bot_records`. The password is
//! one file `<AI home>/browser-proxies/<generation>` in the format and with the
//! permissions of [`store`], under a key that [`secrets`](crate::secrets)
//! derives for this purpose only. It opens only for the bot, the address and
//! the generation it was written for, so it never goes to another proxy.
//!
//! A new password goes under a fresh generation, written before the
//! transaction that names it. [`tidy`] runs after that one ended, and also
//! removes what a crash in between left behind.
//!
//! Every call to a browser carries the proxy of its bot ([`load`]), since any
//! call may start one. A proxy that cannot be loaded fails the call: nothing is
//! ever sent without it. The password is in no answer, event, log or error.

use std::collections::HashSet;

use crate::db::PgPool;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sqlx::{PgExecutor, Postgres, Transaction};
use url::Host;
use zeroize::Zeroizing;

use crate::Fault;
use crate::auth::lock_devices;
use crate::mcp::oauth::store::{self, Stored, Vault};

/// Directory of the sealed passwords inside the AI home; never a profile name
/// of an AI account (32 hex digits).
pub const DIR: &str = "browser-proxies";
/// Leads the associated data of every sealed password and names its key.
pub const DOMAIN: &[u8] = b"croffle.browser.proxy.v1";

const SCHEMES: [&str; 3] = ["http", "https", SOCKS];
const SOCKS: &str = "socks5";
/// Longest address, in bytes.
const MAX_SERVER: usize = 300;
/// Longest username and password, in bytes.
const MAX_USERNAME: usize = 255;
const MAX_PASSWORD: usize = 1024;

/// The proxy as a browser takes it. Not `Debug`: it may hold a password.
#[derive(Serialize)]
pub(super) struct Proxy {
    server: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    username: String,
    /// Empty for none.
    #[serde(serialize_with = "reveal", skip_serializing_if = "is_none")]
    password: Zeroizing<String>,
}

fn reveal<S: Serializer>(password: &Zeroizing<String>, to: S) -> Result<S::Ok, S::Error> {
    to.serialize_str(password)
}

fn is_none(password: &Zeroizing<String>) -> bool {
    password.is_empty()
}

/// What devices see of a proxy.
#[derive(Serialize)]
pub struct View {
    /// Empty for none.
    server: String,
    username: String,
    has_password: bool,
}

/// What a device asks to save. Not `Debug`: it may hold a password.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Save {
    server: String,
    username: String,
    /// Left out to keep the saved one, empty for none.
    #[serde(default, deserialize_with = "hide")]
    password: Option<Zeroizing<String>>,
}

/// A field that is there, which then must not be `null`.
fn hide<'de, D: Deserializer<'de>>(field: D) -> Result<Option<Zeroizing<String>>, D::Error> {
    String::deserialize(field).map(|password| Some(Zeroizing::new(password)))
}

impl Save {
    /// The same with its canonical address; `Invalid` for what no browser
    /// takes.
    pub fn checked(mut self) -> Result<Self, Fault> {
        let password = self.password.as_deref().map_or("", String::as_str);
        if self.username.len() > MAX_USERNAME
            || self.username.contains(|c: char| c == ':' || c.is_control())
            || password.len() > MAX_PASSWORD
            || password.contains(char::is_control)
            || (self.username.is_empty() && !password.is_empty())
        {
            return Err(Fault::Invalid);
        }
        if self.server.is_empty() {
            if !self.username.is_empty() {
                return Err(Fault::Invalid);
            }
            // No proxy keeps no password.
            self.password = Some(Zeroizing::default());
            return Ok(self);
        }
        self.server = address(&self.server)?;
        // Chromium signs in to no SOCKS proxy.
        if self.server.starts_with(SOCKS) && !self.username.is_empty() {
            return Err(Fault::Invalid);
        }
        Ok(self)
    }
}

/// The canonical form of a proxy's address, `<scheme>://<host>:<port>`, with
/// nothing in it that could mean more in an argument of the browser. The port
/// has to be written, and the host must not be this computer.
fn address(input: &str) -> Result<String, Fault> {
    let parts = || {
        let (scheme, rest) = input.split_once("://")?;
        let scheme = SCHEMES
            .into_iter()
            .find(|known| known.eq_ignore_ascii_case(scheme))?;
        let (host, port) = rest.rsplit_once(':')?;
        let port = Some(port)
            .filter(|port| port.bytes().all(|b| b.is_ascii_digit()))?
            .parse::<u16>()
            .ok()
            .filter(|port| *port > 0)?;
        // As in an `http` URL, also for `socks5`, whose hosts `Url` takes as
        // they are.
        let host = Host::parse(host).ok().filter(reachable)?;
        Some(format!("{scheme}://{host}:{port}"))
    };
    (input.len() <= MAX_SERVER)
        .then(parts)
        .flatten()
        .filter(|server| server.len() <= MAX_SERVER)
        .ok_or(Fault::Invalid)
}

/// Whether `host` has a plain name and is not this computer, by the rule the
/// browser has for pages. Addresses of a private network are allowed.
fn reachable(host: &Host) -> bool {
    let v4 = |ip: std::net::Ipv4Addr| ip.is_loopback() || ip.is_link_local() || ip.is_unspecified();
    match host {
        Host::Domain(name) => {
            let bare = name.trim_end_matches('.');
            !bare.is_empty()
                && name
                    .bytes()
                    .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-'))
                && bare != "localhost"
                && !bare.ends_with(".localhost")
        }
        Host::Ipv4(ip) => !v4(*ip),
        Host::Ipv6(ip) => {
            !(ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_unicast_link_local()
                || ip.to_ipv4_mapped().is_some_and(v4))
        }
    }
}

/// The columns of an active bot. `Invalid` for any other.
#[derive(sqlx::FromRow)]
struct Row {
    browser_proxy: String,
    browser_proxy_username: String,
    browser_proxy_generation: Option<String>,
}

impl Row {
    async fn read(db: impl PgExecutor<'_>, bot: i64) -> Result<Self, Fault> {
        sqlx::query_as(
            "SELECT browser_proxy, browser_proxy_username, browser_proxy_generation \
             FROM croffle.bot_records WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(bot)
        .fetch_optional(db)
        .await?
        .ok_or(Fault::Invalid)
    }
}

/// The proxy of `bot`, read through `db`, for one call to its browser; `None`
/// to connect directly. `Unavailable` when that is not known for sure, also
/// when the password is lost or the bot is gone.
pub(super) async fn load(
    db: impl PgExecutor<'_>,
    pool: &PgPool,
    bot: i64,
) -> Result<Option<Proxy>, Fault> {
    let row = Row::read(db, bot).await.map_err(|_| Fault::Unavailable)?;
    if row.browser_proxy.is_empty() {
        return Ok(None);
    }
    let password = match &row.browser_proxy_generation {
        None => Zeroizing::default(),
        Some(generation) => {
            match vault(pool)?.read(&bot.to_string(), &row.browser_proxy, generation)? {
                Stored::Found(password) => Zeroizing::new(password),
                Stored::Lost => return Err(Fault::Unavailable),
            }
        }
    };
    Ok(Some(Proxy {
        server: row.browser_proxy,
        username: row.browser_proxy_username,
        password,
    }))
}

/// What devices see of the proxy of `bot`; `Invalid` for an unknown bot.
pub async fn view(db: impl PgExecutor<'_>, bot: i64) -> Result<View, Fault> {
    let row = Row::read(db, bot).await?;
    Ok(View {
        server: row.browser_proxy,
        username: row.browser_proxy_username,
        has_password: row.browser_proxy_generation.is_some(),
    })
}

/// Saves the [`Save::checked`] `save` for the active `device`; its browser
/// takes it at its next start. `Invalid` for an unknown bot, and when the saved
/// password is to be kept for another address or username.
pub async fn save(pool: &PgPool, device: i64, bot: i64, save: &Save) -> Result<View, Fault> {
    let sealed = match save.password.as_deref() {
        Some(password) if !password.is_empty() => {
            let generation = store::new_generation()?;
            vault(pool)?.write(&bot.to_string(), &save.server, &generation, password)?;
            Some(generation)
        }
        _ => None,
    };
    let mut replaced = None;
    let saved = async {
        let mut tx = pool.begin().await?;
        lock_devices(&mut tx, &[device]).await?;
        replaced = update(&mut tx, bot, save, sealed.as_deref()).await?;
        let view = view(&mut *tx, bot).await?;
        tx.commit().await?;
        Ok(view)
    }
    .await;
    // However it ended: only what no bot names goes.
    let unused: Vec<&str> = [&sealed, &replaced]
        .into_iter()
        .filter_map(Option::as_deref)
        .collect();
    tidy(pool, &unused).await;
    saved
}

/// Writes the columns of `bot` and answers the generation named before.
async fn update(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    save: &Save,
    sealed: Option<&str>,
) -> Result<Option<String>, Fault> {
    // A password stays only with the address and username it was saved for.
    sqlx::query_scalar(
        "UPDATE croffle.bot_records SET browser_proxy = $2, browser_proxy_username = $3, \
             browser_proxy_generation = CASE WHEN $5 THEN browser_proxy_generation ELSE $4 END \
         WHERE id = $1 AND deleted_at IS NULL AND (NOT $5 OR browser_proxy_generation IS NULL \
             OR (browser_proxy = $2 AND browser_proxy_username = $3)) \
         RETURNING old.browser_proxy_generation",
    )
    .bind(bot)
    .bind(&save.server)
    .bind(&save.username)
    .bind(sealed)
    .bind(save.password.is_none())
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Fault::Invalid)
}

/// Deletes the sealed passwords of `generations` that no bot names, after the
/// transaction about them ended, however it ended, and files a crash left
/// behind. Best effort: nothing is deleted when the bots cannot be read.
pub async fn tidy(pool: &PgPool, generations: &[&str]) {
    let Ok(vault) = vault(pool) else {
        return;
    };
    let named: Result<Vec<String>, sqlx::Error> = sqlx::query_scalar(
        "SELECT browser_proxy_generation FROM croffle.bot_records \
         WHERE browser_proxy_generation IS NOT NULL",
    )
    .fetch_all(pool)
    .await;
    if let Ok(named) = named {
        let named = HashSet::from_iter(named);
        for generation in generations {
            if !named.contains(*generation) {
                vault.delete(generation);
            }
        }
        vault.sweep(&named);
    }
}

fn vault(pool: &PgPool) -> Result<Vault, Fault> {
    Vault::for_pool(pool, DIR, DOMAIN)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn an_address_has_one_form_and_always_its_port() {
        for (input, canonical) in [
            // `Url` would drop these two ports.
            ("http://proxy.example.com:80", "http://proxy.example.com:80"),
            (
                "https://proxy.example.com:443",
                "https://proxy.example.com:443",
            ),
            (
                "socks5://proxy.example.com:1080",
                "socks5://proxy.example.com:1080",
            ),
            (
                "HTTP://Proxy.EXAMPLE.com:08080",
                "http://proxy.example.com:8080",
            ),
            (
                "socks5://PROXY_1.example.com:1",
                "socks5://proxy_1.example.com:1",
            ),
            (
                "http://bücher.example:65535",
                "http://xn--bcher-kva.example:65535",
            ),
            (
                "socks5://bücher.example:1080",
                "socks5://xn--bcher-kva.example:1080",
            ),
            // A private network is allowed.
            ("http://192.168.0.9:3128", "http://192.168.0.9:3128"),
            ("socks5://0xc0a80009:3128", "socks5://192.168.0.9:3128"),
            ("http://[2001:DB8:0::1]:3128", "http://[2001:db8::1]:3128"),
        ] {
            assert_eq!(address(input).as_deref(), Ok(canonical), "{input}");
        }
        let longest = format!("http://{}:8080", "a.".repeat(144));
        assert_eq!(longest.len(), MAX_SERVER);
        assert!(address(&longest).is_ok());
    }

    #[test]
    fn refuses_what_is_no_plain_address_of_another_computer() {
        let long = format!("http://{}:80800", "a.".repeat(144));
        for input in [
            "",
            "proxy.example.com:8080",
            "ftp://proxy.example.com:21",
            "socks4://proxy.example.com:1080",
            "socks5h://proxy.example.com:1080",
            "direct://",
            "http://",
            "http://:8080",
            "http://.:8080",
            "http://proxy.example.com",
            "http://proxy.example.com:",
            "http://proxy.example.com:0",
            "http://proxy.example.com:65536",
            "http://proxy.example.com:+80",
            "http://[2001:db8::1]",
            "http://2001:db8::1:80",
            "http://proxy.example.com:80/",
            "http://proxy.example.com/a:80",
            "http://proxy.example.com?a:80",
            "http://proxy.example.com#a:80",
            "http://user@proxy.example.com:80",
            "http://user:pass@proxy.example.com:80",
            "socks5://user:pass@proxy.example.com:1080",
            // More than one value in an argument of the browser.
            "socks5://a,b:1",
            "socks5://a;b:1",
            "socks5://a%2Cdirect:1",
            "http://a,b:1",
            "http://a=b:1",
            "http://a*b:1",
            "socks5://a b:1",
            "socks5://a\nb:1",
            "socks5://a\tb:1",
            " http://proxy.example.com:80",
            "http://proxy.example.com:80\n",
            "http://proxy.example.com:80,direct://",
            // This computer, however it is written.
            "http://localhost:80",
            "http://LOCALHOST.:80",
            "socks5://a.localhost:1080",
            "http://ｌｏｃａｌｈｏｓｔ:80",
            "http://127.0.0.1:80",
            "socks5://127.1:1080",
            "socks5://0x7f000001:1080",
            "socks5://2130706433:1080",
            "http://127.0.0.1.:80",
            "http://0.0.0.0:80",
            "http://169.254.169.254:80",
            "http://[::1]:80",
            "socks5://[::1]:1080",
            "http://[::]:80",
            "http://[fe80::1]:80",
            "http://[::ffff:127.0.0.1]:80",
            "http://[::ffff:169.254.1.1]:80",
            "http://[::ffff:0.0.0.0]:80",
            &long,
        ] {
            assert_eq!(address(input), Err(Fault::Invalid), "{input:?}");
        }
    }

    fn checked(save: Value) -> Result<Save, Fault> {
        serde_json::from_value::<Save>(save)
            .map_err(|_| Fault::Invalid)?
            .checked()
    }

    #[test]
    fn sign_in_data_fits_its_proxy() {
        const HTTP: &str = "http://proxy.example.com:8080";
        const SOCKS: &str = "socks5://proxy.example.com:1080";
        let (name, word) = ("u".repeat(MAX_USERNAME), "p".repeat(MAX_PASSWORD));
        for save in [
            json!({ "server": "", "username": "" }),
            json!({ "server": "", "username": "", "password": "" }),
            json!({ "server": HTTP, "username": "" }),
            json!({ "server": HTTP, "username": "이름", "password": "비밀: @/번호" }),
            json!({ "server": HTTP, "username": name, "password": word }),
            json!({ "server": SOCKS, "username": "" }),
            json!({ "server": SOCKS, "username": "", "password": "" }),
        ] {
            assert!(checked(save.clone()).is_ok(), "{save}");
        }
        for save in [
            json!({ "username": "" }),
            json!({ "server": HTTP }),
            json!({ "server": HTTP, "username": "", "bypass": "" }),
            json!({ "server": HTTP, "username": "u", "password": null }),
            json!({ "server": "", "username": "u" }),
            json!({ "server": "", "username": "", "password": "p" }),
            json!({ "server": HTTP, "username": "", "password": "p" }),
            json!({ "server": HTTP, "username": "a:b" }),
            json!({ "server": HTTP, "username": "a\nb" }),
            json!({ "server": HTTP, "username": "u".repeat(MAX_USERNAME + 1) }),
            json!({ "server": HTTP, "username": "u", "password": "a\nb" }),
            json!({ "server": HTTP, "username": "u", "password": "p".repeat(MAX_PASSWORD + 1) }),
            json!({ "server": SOCKS, "username": "u" }),
            json!({ "server": SOCKS, "username": "u", "password": "p" }),
        ] {
            assert!(checked(save.clone()).is_err(), "{save}");
        }
    }
}
