//! Edit an existing 1Password item. Only the one-shot worker handles the full
//! template. Never pass an assignment, template path or replacement in argv.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use serde::de::{Error as _, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use zeroize::{Zeroize, Zeroizing};

use super::browse::{self, Object, present};
use super::{Config, MAX_OUTPUT, MAX_VALUE, command, component};

#[derive(Serialize, Deserialize)]
#[serde(try_from = "Object<Changes>")]
pub struct Edit {
    pub vault: String,
    pub item: String,
    pub version: u64,
    pub no_passkey: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub website: Option<String>,
    pub values: BTreeMap<String, String>,
}

impl Drop for Edit {
    fn drop(&mut self) {
        self.vault.zeroize();
        self.item.zeroize();
        self.title.zeroize();
        self.website.zeroize();
        for (mut id, mut value) in std::mem::take(&mut self.values) {
            id.zeroize();
            value.zeroize();
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Changes {
    vault: String,
    item: String,
    version: u64,
    no_passkey: bool,
    #[serde(default, deserialize_with = "present")]
    title: Option<String>,
    #[serde(default, deserialize_with = "present")]
    website: Option<String>,
    #[serde(deserialize_with = "replacements")]
    values: BTreeMap<String, String>,
}

fn replacements<'de, D: Deserializer<'de>>(input: D) -> Result<BTreeMap<String, String>, D::Error> {
    struct Fields;
    impl<'de> Visitor<'de> for Fields {
        type Value = BTreeMap<String, String>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("distinct field replacements")
        }

        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut values = BTreeMap::new();
            while let Some(id) = map.next_key::<String>()? {
                if values.len() == 16 || values.contains_key(&id) {
                    return Err(M::Error::custom("invalid replacement"));
                }
                values.insert(id, map.next_value()?);
            }
            Ok(values)
        }
    }
    input.deserialize_map(Fields)
}

impl TryFrom<Object<Changes>> for Edit {
    type Error = &'static str;

    fn try_from(Object(changes): Object<Changes>) -> Result<Self, Self::Error> {
        let edit = Self {
            vault: changes.vault,
            item: changes.item,
            version: changes.version,
            no_passkey: changes.no_passkey,
            title: changes.title,
            website: changes.website,
            values: changes.values,
        };
        edit.valid().then_some(edit).ok_or("invalid edit")
    }
}

impl Edit {
    pub fn valid(&self) -> bool {
        self.no_passkey
            && browse::object_id(&self.vault)
            && browse::object_id(&self.item)
            && browse::version(self.version)
            && (self.title.is_some() || self.website.is_some() || !self.values.is_empty())
            && self.title.as_deref().is_none_or(browse::label)
            && self.website.as_deref().is_none_or(website)
            && self.values.len() <= 16
            && self.values.values().map(String::len).sum::<usize>() <= MAX_VALUE
            && self.values.iter().all(|(id, value)| {
                browse::field_id(id) && !value.is_empty() && !value.contains('\0')
            })
    }
}

fn website(text: &str) -> bool {
    let Some((scheme, rest)) = text.split_once("://") else {
        return false;
    };
    // The URL parser alone repairs missing authorities and discards empty userinfo.
    let authority = rest.split('/').next().unwrap_or_default();
    text.len() <= 2048
        && browse::web(scheme)
        && !authority.is_empty()
        && !authority.contains('@')
        && !text.contains(['\\', '?', '#'])
        && !text.chars().any(|c| c.is_control() || c.is_whitespace())
        && reqwest::Url::parse(text)
            .is_ok_and(|url| url.host_str().is_some_and(|host| !host.contains('*')))
}

pub(super) fn supports_website(category: &str) -> bool {
    matches!(category, "LOGIN" | "PASSWORD" | "API_CREDENTIAL")
}

pub(super) fn supported(category: &str) -> bool {
    supports_website(category)
        || matches!(
            category,
            "BANK_ACCOUNT"
                | "CREDIT_CARD"
                | "CRYPTO_WALLET"
                | "DATABASE"
                | "DRIVER_LICENSE"
                | "EMAIL_ACCOUNT"
                | "IDENTITY"
                | "MEDICAL_RECORD"
                | "MEMBERSHIP"
                | "OUTDOOR_LICENSE"
                | "PASSPORT"
                | "REWARD_PROGRAM"
                | "SECURE_NOTE"
                | "SERVER"
                | "SOCIAL_SECURITY_NUMBER"
                | "SOFTWARE_LICENSE"
                | "WIRELESS_ROUTER"
        )
}

pub(super) fn editable(kind: &str) -> bool {
    matches!(kind, "STRING" | "PHONE" | "CONCEALED" | "EMAIL" | "URL")
}

// Keep the original JSON, including unselected fields, password history, site
// policies and metadata. Scrub string values on every exit, including rejection.
struct Template(Value);

fn scrub(value: &mut Value) {
    match value {
        Value::String(s) => s.zeroize(),
        Value::Array(a) => a.iter_mut().for_each(scrub),
        Value::Object(o) => o.values_mut().for_each(scrub),
        _ => {}
    }
}

impl Drop for Template {
    fn drop(&mut self) {
        scrub(&mut self.0);
    }
}

// CLI JSON can silently omit passkeys. These signals are additional vetoes,
// never a substitute for the user's fresh no_passkey acknowledgement.
fn unsafe_content(value: &Value) -> bool {
    match value {
        Value::Array(a) => a.iter().any(unsafe_content),
        Value::Object(o) => o.iter().any(|(key, v)| {
            let flagged = key.eq_ignore_ascii_case("files")
                || key.eq_ignore_ascii_case("attachments")
                || key.eq_ignore_ascii_case("ssh_key")
                || key.eq_ignore_ascii_case("sshKey")
                || ["passkey", "pass_key", "fido2", "webauthn"]
                    .iter()
                    .any(|name| {
                        key.as_bytes()
                            .windows(name.len())
                            .any(|part| part.eq_ignore_ascii_case(name.as_bytes()))
                    });
            (flagged && !v.is_null() && v != false && !v.as_array().is_some_and(Vec::is_empty))
                || unsafe_content(v)
        }),
        _ => false,
    }
}

fn target(item: &Value, edit: &Edit) -> Option<u64> {
    let version = item["version"].as_u64()?;
    (item["id"] == edit.item
        && item["vault"]["id"] == edit.vault
        && item.get("state").is_none_or(|state| state == "ACTIVE")
        && item.get("trashed").is_none_or(|v| v == false)
        && browse::version(version))
    .then_some(version)
}

fn set_website(item: &mut Value, website: &str) -> Option<()> {
    if !supports_website(item["category"].as_str()?) {
        return None;
    }
    if item["urls"].is_null() {
        item["urls"] = json!([]);
    }
    let sites = item["urls"].as_array_mut()?;
    let mut primary = None;
    for (index, site) in sites.iter().enumerate() {
        site["href"].as_str()?;
        if let Some(flag) = site.get("primary")
            && flag.as_bool()?
            && primary.replace(index).is_some()
        {
            return None;
        }
    }
    if let Some(index) = primary {
        scrub(&mut sites[index]["href"]);
        sites[index]["href"] = Value::String(website.into());
    } else {
        sites.push(json!({"primary":true,"href":website}));
    }
    Some(())
}

fn replace_fields(fields: &mut [Value], edit: &Edit, login: bool, token: &str) -> Option<()> {
    let mut seen = HashSet::new();
    let mut count = 0;
    for field in fields {
        let kind = field["type"].as_str()?;
        let id = field["id"].as_str()?;
        if !component(id)
            || field.get("generate").is_some_and(|v| v != false)
            || field.get("value").is_some_and(|v| !v.is_string())
            || (matches!(kind, "OTP" | "TOTP") && field["value"].as_str().is_none_or(str::is_empty))
            || field
                .get("purpose")
                .is_some_and(|v| !matches!(v.as_str(), Some("USERNAME" | "PASSWORD" | "NOTES")))
            || !(editable(kind)
                || matches!(
                    kind,
                    "OTP"
                        | "TOTP"
                        | "DATE"
                        | "MONTH_YEAR"
                        | "MENU"
                        | "CREDIT_CARD_NUMBER"
                        | "CREDIT_CARD_TYPE"
                        | "ADDRESS"
                        | "GENDER"
                        | "REFERENCE"
                ))
        {
            return None;
        }
        let path = match field.get("section") {
            Some(section) => {
                let section = section["id"].as_str()?;
                component(section).then_some(())?;
                format!("{section}/{id}")
            }
            None => id.to_owned(),
        };
        let value = edit.values.get(&path);
        if !seen.insert(path) {
            return None;
        }
        let Some(value) = value else { continue };
        if !editable(kind)
            || (login
                && (id == "username" || field["purpose"] == "USERNAME")
                && (!browse::username(value) || value.contains(token)))
        {
            return None;
        }
        scrub(&mut field["value"]);
        field["value"] = Value::String(value.clone());
        count += 1;
    }
    (count == edit.values.len()).then_some(())
}

fn prepare(item: &mut Value, edit: &Edit, token: &str) -> Option<()> {
    let category = item["category"].as_str()?;
    if target(item, edit)? != edit.version
        || !supported(category)
        || !browse::label(item["title"].as_str()?)
        || unsafe_content(item)
    {
        return None;
    }
    let login = category == "LOGIN";
    let fields = item.get_mut("fields")?.as_array_mut()?;
    if fields.is_empty() {
        return None;
    }
    replace_fields(fields, edit, login, token)?;
    if let Some(title) = &edit.title {
        if title.contains(token) {
            return None;
        }
        scrub(&mut item["title"]);
        item["title"] = Value::String(title.clone());
    }
    if let Some(website) = &edit.website {
        set_website(item, website)?;
    }
    Some(())
}

fn confirm(bytes: &[u8], template: &Value, edit: &Edit) -> Option<()> {
    let saved = Template(serde_json::from_slice(bytes).ok()?);
    (target(&saved.0, edit)? > edit.version
        && saved.0["category"] == template["category"]
        && saved.0["title"] == template["title"])
        .then_some(())
}

pub(super) async fn execute(path: &Path, config: &Config, edit: &Edit) -> Option<()> {
    edit.valid().then_some(())?;
    let token = config.get("token")?;
    let run = |action| {
        let (mut cli, scratch) = command::isolated(path)?;
        command::op(&mut cli, scratch.path(), token);
        cli.args(["item", action, &edit.item, "--vault", &edit.vault]);
        if action == "get" {
            cli.arg("--reveal");
        }
        cli.arg("--format=json");
        Some((cli, scratch))
    };
    let mut template = {
        let (get, _scratch) = run("get")?;
        let bytes = command::invoke(get, &[], false, MAX_OUTPUT).await.ok()?;
        Template(serde_json::from_slice(&bytes).ok()?)
    };
    prepare(&mut template.0, edit, token)?;
    let input = Zeroizing::new(serde_json::to_vec(&template.0).ok()?);
    if input.len() > MAX_OUTPUT {
        return None;
    }
    let (save, _scratch) = run("edit")?;
    let bytes = command::invoke(save, &input, false, MAX_OUTPUT)
        .await
        .ok()?;
    confirm(&bytes, &template.0, edit)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VAULT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaa";
    const ITEM: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbb";
    const TOKEN: &str = "fixture-token";

    fn edit() -> Edit {
        Edit {
            vault: VAULT.into(),
            item: ITEM.into(),
            version: 8,
            no_passkey: true,
            title: None,
            website: None,
            values: BTreeMap::from([("password".into(), "updated\n".into())]),
        }
    }

    fn login() -> Value {
        json!({
            "id":ITEM, "vault":{"id":VAULT}, "title":"Example",
            "category":"LOGIN", "state":"ACTIVE", "version":8,
            "favorite":true, "tags":["personal"], "sections":[{"id":"backup"}],
            "urls":[
                {"href":"https://secondary.example"},
                {"href":"https://primary.example", "primary":true, "label":"Home"}
            ],
            "fields":[
                {"id":"username","type":"STRING","purpose":"USERNAME","value":"old"},
                {"id":"password","type":"CONCEALED","purpose":"PASSWORD","value":"original",
                 "password_details":{"history":["previous"]}},
                {"id":"notesPlain","type":"STRING","purpose":"NOTES"},
                {"id":"username","section":{"id":"backup"},"type":"EMAIL","value":"user"},
                {"id":"otp","type":"OTP","value":"otpauth://totp/example?secret=ABC"}
            ]
        })
    }

    #[test]
    fn request_requires_named_unambiguous_and_confirmed_replacements() {
        let good = serde_json::to_value(edit()).expect("serialize edit");
        assert!(serde_json::from_value::<Edit>(good.clone()).is_ok());
        for (key, bad) in [
            ("vault", json!("--help")),
            ("item", json!("-")),
            ("version", json!(0)),
            ("version", json!(9_007_199_254_740_992_u64)),
            ("no_passkey", json!(false)),
            ("other", json!("ignored")),
            ("title", json!(null)),
            ("title", json!(" ")),
            ("title", json!("x".repeat(513))),
            ("website", json!(null)),
            ("values", json!({})),
            ("values", json!({"password":""})),
            ("values", json!({"../field":"a"})),
            ("values", json!({"a/b/c":"x"})),
            ("values", json!({"password":"x\u{0}y"})),
            ("values", json!({"password":"x".repeat(MAX_VALUE + 1)})),
        ] {
            let mut request = good.clone();
            request[key] = bad;
            assert!(serde_json::from_value::<Edit>(request).is_err());
        }
        let mut missing = good;
        missing
            .as_object_mut()
            .expect("object")
            .remove("no_passkey");
        assert!(serde_json::from_value::<Edit>(missing).is_err());
        let duplicate = format!(
            r#"{{"vault":"{VAULT}","item":"{ITEM}","version":8,"no_passkey":true,"values":{{"a":"b","a":"c"}}}}"#
        );
        assert!(serde_json::from_str::<Edit>(&duplicate).is_err());
        let positional = json!([VAULT, ITEM, 8, true, "title", "https://example.org", {}]);
        assert!(serde_json::from_value::<Edit>(positional).is_err());
    }

    #[test]
    fn website_requires_an_explicit_scheme_without_userinfo_query_or_fragment() {
        for href in [
            "example.org",
            "ftp://example.org",
            "http:example.org",
            "http://@example.org",
            "https:example.org",
            "https:///example.org",
            "https://@example.org",
            "https://name:secret@example.org",
            "https://example.org\\@another.example.org",
            "https://example.org?key=private",
            "https://example.org/#",
            "https://exa\nmple.org",
            "https://*.example.org",
        ] {
            assert!(!website(href));
        }
        assert!(website("https://example.org:8443/login"));
        assert!(website("http://192.168.0.10:8080/login"));
    }

    #[test]
    fn only_requested_fields_and_the_primary_href_are_changed() {
        let mut request = edit();
        request.title = Some("Renamed".into());
        request.website = Some("https://new.example".into());
        request
            .values
            .insert("backup/username".into(), "new".into());
        request.values.insert("notesPlain".into(), "note".into());
        let mut item = login();
        let mut expected = item.clone();
        expected["title"] = json!("Renamed");
        expected["urls"][1]["href"] = json!("https://new.example");
        expected["fields"][1]["value"] = json!("updated\n");
        expected["fields"][2]["value"] = json!("note");
        expected["fields"][3]["value"] = json!("new");
        prepare(&mut item, &request, TOKEN).expect("prepare template");
        assert!(item == expected);

        let mut item = login();
        item.as_object_mut().expect("item object").remove("urls");
        request.values.clear();
        prepare(&mut item, &request, TOKEN).expect("prepare template");
        assert!(item["urls"] == json!([{"href":"https://new.example","primary":true}]));
        assert!(item["fields"] == login()["fields"]);
    }

    #[test]
    fn reject_wrong_stale_ambiguous_and_lossy_templates() {
        let mut request = edit();
        request.website = Some("https://new.example".into());
        for (key, bad) in [
            ("id", json!(VAULT)),
            ("vault", json!({"id":ITEM})),
            ("state", json!("ARCHIVED")),
            ("state", json!(null)),
            ("version", json!(9)),
            ("category", json!("SSH_KEY")),
            ("category", json!("DOCUMENT")),
            ("category", json!("DATABASE")),
            ("fields", json!([])),
            ("files", json!([{"id":"file"}])),
            ("passkeys", json!([{}])),
            ("hasPasskey", json!(true)),
            ("details", json!({"pass_key":{}})),
            (
                "urls",
                json!([{"primary":true,"href":"a"},{"primary":true,"href":"b"}]),
            ),
        ] {
            let mut item = login();
            item[key] = bad;
            assert!(prepare(&mut item, &request, TOKEN).is_none());
        }
        for kind in ["PASSKEY", "SSHKEY", "FILE", "UNKNOWN"] {
            let mut item = login();
            item["fields"][0]["type"] = json!(kind);
            assert!(prepare(&mut item, &request, TOKEN).is_none());
        }
        let mut item = login();
        item["fields"][0]["id"] = json!("password");
        assert!(prepare(&mut item, &request, TOKEN).is_none());
    }

    #[test]
    fn only_a_new_revision_of_the_requested_item_confirms_the_write() {
        let request = edit();
        let mut item = login();
        prepare(&mut item, &request, TOKEN).expect("prepare template");
        let confirmed =
            |reply: &Value| confirm(reply.to_string().as_bytes(), &item, &request).is_some();
        assert!(!confirmed(&item));
        let mut saved = item.clone();
        saved["version"] = json!(9);
        assert!(confirmed(&saved));
        for (key, bad) in [
            ("id", json!(VAULT)),
            ("vault", json!({"id":ITEM})),
            ("version", json!("9")),
            ("category", json!("SECURE_NOTE")),
            ("title", json!("Another item")),
            ("state", json!("ARCHIVED")),
        ] {
            let mut reply = saved.clone();
            reply[key] = bad;
            assert!(!confirmed(&reply));
        }
        assert!(confirm(b"edited", &item, &request).is_none());
    }

    #[test]
    fn reject_missing_read_only_and_unsafe_replacements() {
        for key in ["otp", "does-not-exist", "backup/password"] {
            let mut request = edit();
            request.values.insert(key.into(), "new".into());
            assert!(prepare(&mut login(), &request, TOKEN).is_none());
        }
        for kind in ["MENU", "CREDIT_CARD_NUMBER", "MONTH_YEAR", "DATE"] {
            let mut item = login();
            item["fields"][1]["type"] = json!(kind);
            assert!(prepare(&mut item, &edit(), TOKEN).is_none());
        }
        for value in ["line\nbreak", TOKEN] {
            let mut request = edit();
            request.values.insert("username".into(), value.into());
            assert!(prepare(&mut login(), &request, TOKEN).is_none());
        }
    }
}
