use super::*;
use crate::mcp::oauth::store::{Stored, Vault};

const ORIGIN: &str = "https://example.com:8443";

fn field(id: &str, kind: &str) -> Field {
    Field {
        id: id.into(),
        label: id.into(),
        kind: kind.into(),
    }
}

fn item() -> Item {
    Item {
        id: "a".repeat(32),
        name: "Test login".into(),
        origin: ORIGIN.into(),
        fields: vec![field("user", "text"), field("pass", "password")],
        bots: Some(vec![3]),
        approval: "ask".into(),
        desktop: false,
        commands: false,
        expires_at: Some(100),
        provider: None,
    }
}

fn login() -> Values {
    Values(BTreeMap::from([
        ("user".into(), "test-user".into()),
        ("pass".into(), "test-private-value".into()),
    ]))
}

#[test]
fn only_canonical_web_origins_can_be_granted() {
    for origin in [ORIGIN, "http://example.com", "http://192.168.0.10:8080"] {
        assert!(validate_origin(origin).is_ok());
    }
    for origin in [
        "",
        "example.com",
        "ftp://example.com",
        "http://example.com:80",
        "http://example.com/",
        "https://EXAMPLE.com",
        "https://example.com:443",
        "https://example.com/",
        "https://example.com?x",
        "https://example.com#fragment",
        "https://user@example.com",
        "https://evil.example.com\\@example.com",
    ] {
        assert_eq!(validate_origin(origin), Err(Fault::Invalid));
    }
    // The same host over HTTP is another site, both ways.
    let http = "http://example.com:8443";
    assert!(access::granted(item(), None, 3, http, 99).is_none());
    let mut plain = item();
    plain.origin = http.into();
    assert!(access::granted(plain.clone(), None, 3, ORIGIN, 99).is_none());
    assert!(access::granted(plain, None, 3, http, 99).is_some());
    let mut storage = item();
    storage.origin.clear();
    for bots in [Some(vec![3]), None] {
        storage.bots = bots;
        assert_eq!(validate_item(&storage), Err(Fault::Invalid));
    }
    storage.bots = Some(vec![]);
    assert!(validate_item(&storage).is_ok());
    assert!(access::granted(storage, None, 3, "", 1).is_none());
}

#[test]
fn grant_is_the_intersection_and_expires_at_the_boundary() {
    assert!(access::granted(item(), None, 3, ORIGIN, 99).is_some());
    assert!(access::granted(item(), None, 3, ORIGIN, 100).is_none());
    assert!(access::granted(item(), None, 3, "https://example.com", 99).is_none());
    assert!(access::granted(item(), None, 4, ORIGIN, 99).is_none());
    for kind in ["bw", "bws"] {
        let (entry, mut provider) = linked_item(kind);
        assert!(access::granted(entry.clone(), None, 3, ORIGIN, 99).is_none());
        assert!(access::granted(entry.clone(), Some(&provider), 3, ORIGIN, 99).is_none());
        assert!(access::granted(entry.clone(), Some(&provider), 4, ORIGIN, 99).is_none());
        provider.bots = Some(vec![3, 4]);
        let grant = access::granted(entry.clone(), Some(&provider), 3, ORIGIN, 99).expect("both");
        assert!(!permitted(&grant, &grant.fields, true));
        provider.id = "c".repeat(32);
        assert!(access::granted(entry, Some(&provider), 3, ORIGIN, 99).is_none());
    }
}

fn linked_item(kind: &str) -> (Item, Provider) {
    let provider = Provider {
        id: "b".repeat(32),
        name: "Work".into(),
        kind: kind.into(),
        node: None,
        bots: Some(vec![4]),
        fields: vec![],
    };
    let mut entry = item();
    entry.provider = Some(provider.id.clone());
    (entry, provider)
}

#[test]
fn one_password_inherits_only_the_current_connection_grant() {
    let (mut entry, mut provider) = linked_item("op");
    // A pre-upgrade link asked each time and listed only bot 3.
    assert!(access::granted(entry.clone(), Some(&provider), 3, ORIGIN, 99).is_none());
    let grant = access::granted(entry.clone(), Some(&provider), 4, ORIGIN, 99).expect("inherited");
    assert_eq!(grant.bots, Some(vec![4]));
    assert!(permitted(&grant, &grant.fields, true));
    assert!(!permitted(&grant, &[field("pass", "text")], true));
    assert!(access::granted(entry.clone(), Some(&provider), 4, ORIGIN, 100).is_none());
    let other = "https://example.com";
    assert!(access::granted(entry.clone(), Some(&provider), 4, other, 99).is_none());

    provider.bots = Some(vec![]);
    assert!(access::granted(entry.clone(), Some(&provider), 4, ORIGIN, 99).is_none());
    entry.inherit_grant(&provider);
    assert!(entry.grants_nobody() && entry.approval == "ask");
    for bots in [Some(vec![5]), None] {
        provider.bots = bots;
        let mut entry = entry.clone();
        let grant = access::granted(entry.clone(), Some(&provider), 5, ORIGIN, 99);
        assert!(grant.is_some_and(|grant| grant.bots == provider.bots && grant.approval == "auto"));
        entry.origin.clear();
        entry.inherit_grant(&provider);
        assert!(entry.grants_nobody() && entry.approval == "ask");
        assert!(access::granted(entry.clone(), Some(&provider), 5, "", 99).is_none());
        entry.desktop = true;
        entry.inherit_grant(&provider);
        assert!(entry.bots == provider.bots && entry.approval == "auto");
    }
}

#[test]
fn a_grant_to_every_bot_still_ends_where_the_other_grant_does() {
    let mut entry = item();
    entry.bots = None;
    entry.approval = "auto".into();
    assert!(validate_item(&entry).is_ok());
    assert!(access::granted(entry, None, 9, ORIGIN, 99).is_some());

    let (mut entry, mut provider) = linked_item("bws");
    let granted = |entry: &Item, provider: &Provider| {
        [3, 4, 9]
            .map(|bot| access::granted(entry.clone(), Some(provider), bot, ORIGIN, 99).is_some())
    };
    entry.bots = None;
    assert_eq!(granted(&entry, &provider), [false, true, false]);
    provider.bots = None;
    assert_eq!(granted(&entry, &provider), [true; 3]);
    entry.bots = Some(vec![3]);
    assert_eq!(granted(&entry, &provider), [true, false, false]);
}

#[test]
fn sealed_metadata_names_its_bots_or_says_every_bot() {
    let (entry, provider) = linked_item("bws");
    let stored = StoredProvider::bind(provider, None);
    let mut entry = serde_json::to_value(entry).expect("item");
    let mut stored = serde_json::to_value(stored).expect("provider");
    let parsed = |entry: &serde_json::Value, stored: &serde_json::Value| {
        let entry = store::parse::<Item>(&entry.to_string())?.bots;
        let stored = store::parse::<StoredProvider>(&stored.to_string())?;
        Ok::<_, Fault>((entry, stored.provider.bots))
    };
    // As stored before a grant could be to every bot.
    assert_eq!(entry["bots"], serde_json::json!([3]));
    assert_eq!(stored["bots"], serde_json::json!([4]));
    assert_eq!(parsed(&entry, &stored), Ok((Some(vec![3]), Some(vec![4]))));
    entry["bots"] = serde_json::Value::Null;
    stored["bots"] = serde_json::Value::Null;
    assert_eq!(parsed(&entry, &stored), Ok((None, None)));
    let kept = store::parse::<StoredProvider>(&stored.to_string()).expect("provider");
    assert_eq!(serde_json::to_value(kept).expect("metadata"), stored);

    stored.as_object_mut().expect("object").remove("bots");
    assert!(store::parse::<StoredProvider>(&stored.to_string()).is_err());
    assert!(serde_json::from_value::<Provider>(stored).is_err());
}

#[test]
fn desktop_typing_is_off_for_old_items_and_needs_an_automatic_grant() {
    let mut old = serde_json::to_value(item()).expect("metadata");
    assert_eq!(old["desktop"], false);
    old.as_object_mut().expect("object").remove("desktop");
    let old: Item = store::parse(&old.to_string()).expect("metadata of before");
    assert!(!old.desktop && old == item());

    let entry = |desktop, approval: &str, bots: &[i64], origin: &str| Item {
        desktop,
        commands: false,
        approval: approval.into(),
        bots: Some(bots.to_vec()),
        origin: origin.into(),
        ..item()
    };
    for origin in [ORIGIN, ""] {
        assert!(validate_item(&entry(true, "auto", &[3], origin)).is_ok());
        for (approval, bots) in [("ask", vec![3]), ("auto", vec![]), ("ask", vec![])] {
            assert_eq!(
                validate_item(&entry(true, approval, &bots, origin)),
                Err(Fault::Invalid)
            );
        }
    }
    assert_eq!(
        validate_item(&entry(false, "auto", &[3], "")),
        Err(Fault::Invalid)
    );
    assert_eq!(
        validate_item(&entry(true, "auto", &[3], "ftp://example.com")),
        Err(Fault::Invalid)
    );
}

#[test]
fn a_desktop_grant_needs_no_origin_and_never_reaches_a_website() {
    let mut entry = item();
    entry.approval = "auto".into();
    let granted = |item: &Item, bot, at| access::desktop_granted(item.clone(), None, bot, at);
    assert!(granted(&entry, 3, 99).is_none(), "off");
    entry.desktop = true;
    assert!(granted(&entry, 3, 99).is_some());
    entry.origin.clear();
    assert!(granted(&entry, 3, 99).is_some());
    assert!(granted(&entry, 4, 99).is_none(), "another bot");
    assert!(granted(&entry, 3, 100).is_none(), "expired");
    entry.approval = "ask".into();
    assert!(granted(&entry, 3, 99).is_none(), "asks each time");
    entry.approval = "auto".into();

    for origin in ["", ORIGIN] {
        assert!(access::granted(entry.clone(), None, 3, origin, 99).is_none());
        assert!(access::other_granted(entry.clone(), None, 3, origin, &entry.fields, 99).is_none());
    }

    // Only a 1Password link takes its grant from the connection.
    let (mut linked, mut provider) = linked_item("op");
    linked.origin.clear();
    let typed = |item: &Item, provider: &Provider, bot| {
        access::desktop_granted(item.clone(), Some(provider), bot, 99)
    };
    assert!(typed(&linked, &provider, 4).is_none());
    linked.desktop = true;
    let inherited = typed(&linked, &provider, 4).expect("inherited without an origin");
    assert!(inherited.approval == "auto" && inherited.bots == Some(vec![4]));
    assert!(typed(&linked, &provider, 3).is_none());
    assert!(access::granted(linked.clone(), Some(&provider), 4, "", 99).is_none());
    provider.kind = "bws".into();
    assert!(typed(&linked, &provider, 4).is_none());
}

#[test]
fn other_sites_require_an_existing_compatible_grant_at_a_different_origin() {
    let fields = [field("pass", "password")];
    let destination = "https://example.com";
    let (mut linked, mut provider) = linked_item("op");
    let offer = |item, provider: &Provider, fields: &[Field], at| {
        access::other_granted(item, Some(provider), 4, destination, fields, at)
    };
    let offered = offer(linked.clone(), &provider, &fields, 99).expect("different port");
    assert_eq!(offered.origin, ORIGIN);
    assert!(offer(linked.clone(), &provider, &fields, 100).is_none());
    assert!(offer(linked.clone(), &provider, &[field("pass", "text")], 99).is_none());
    for source in [
        "",
        destination,
        "ftp://example.com",
        "https://example.com/path",
    ] {
        linked.origin = source.into();
        assert!(offer(linked.clone(), &provider, &fields, 99).is_none());
    }
    linked.origin = ORIGIN.into();
    provider.bots = Some(vec![]);
    assert!(offer(linked, &provider, &fields, 99).is_none());
}

#[test]
fn custom_dcli_grants_never_become_live_or_resolve_as_dashlane() {
    let (mut item, mut provider) = linked_item("dcli");
    item.approval = "auto".into();
    provider.bots = Some(vec![3, 4]);
    provider.fields.push(Field {
        id: "token".into(),
        label: "Service device keys".into(),
        kind: "api_key".into(),
    });
    let metadata = serde_json::to_string(&provider).expect("legacy custom reader");
    let legacy: StoredProvider = store::parse(&metadata).expect("old metadata");
    assert!(!legacy.registered());
    assert!(access::granted(item, Some(&legacy.provider), 3, ORIGIN, 99).is_none());

    provider.name = "Renamed".into();
    provider.bots = Some(vec![3]);
    let edited = StoredProvider::bind(provider.clone(), Some(legacy));
    assert!(!edited.registered());

    let fresh = StoredProvider::bind(provider, None);
    let metadata = serde_json::to_string(&fresh).expect("new connection");
    let saved: StoredProvider = store::parse(&metadata).expect("new metadata");
    assert!(saved.registered());
    assert!(!saved.provider.allows_links());
    assert!(!saved.provider.grants_items());
    assert!(serde_json::from_str::<Provider>(&metadata).is_err());
}

#[test]
fn auto_and_requested_field_semantics_are_rechecked() {
    let mut entry = item();
    assert!(permitted(&entry, &entry.fields[1..], false));
    assert!(!permitted(&entry, &entry.fields[1..], true));
    entry.approval = "auto".into();
    assert!(permitted(&entry, &entry.fields[1..], true));
    assert!(!permitted(&entry, &[field("pass", "text")], true));
    assert!(!permitted(&entry, &[field("unknown", "password")], false));
}

#[test]
fn schema_and_values_reject_ambiguous_or_unlisted_fields() {
    for bad in [
        field("1bad", "text"),
        field("a.b", "text"),
        field("bad", "hidden"),
        field(&"a".repeat(49), "text"),
    ] {
        assert_eq!(validate_fields(&[bad]), Err(Fault::Invalid));
    }
    assert_eq!(
        validate_fields(&[field("a", "text"), field("a", "password")]),
        Err(Fault::Invalid)
    );
    let mut bad = field("a", "text");
    bad.label = "Bearer abcdefgh12345678".into();
    assert_eq!(validate_fields(&[bad]), Err(Fault::Invalid));
    assert!(serde_json::from_str::<Values>(r#"{"a":"one","a":"two"}"#).is_err());
    let mut wrong = login();
    wrong.0.remove("pass");
    wrong.0.insert("other".into(), "test".into());
    assert_eq!(wrong.check(&item().fields, MAX_TOTAL), Err(Fault::Invalid));
    let fields = [field("a", "text")];
    let oversized = Values(BTreeMap::from([("a".into(), "\n".repeat(MAX_TOTAL))]));
    assert_eq!(oversized.check(&fields, MAX_TOTAL), Err(Fault::Invalid));
}

#[test]
fn omitted_values_cannot_be_retargeted_or_reinterpreted() {
    let previous = item();
    let mut changed = previous.clone();
    changed.fields.remove(0);
    let mut retained = Values::default();
    retained
        .retain_unchanged(&changed, &previous, login())
        .expect("unchanged password");
    assert!(retained.0.len() == 1 && retained.0.contains_key("pass"));
    let changes: [fn(&mut Item); 5] = [
        |item: &mut Item| item.origin = "https://other.example.com".into(),
        |item: &mut Item| item.provider = Some("b".repeat(32)),
        |item: &mut Item| item.fields[0].kind = "text".into(),
        |item: &mut Item| item.fields[0].label = "Username".into(),
        |item: &mut Item| item.fields[0].id = "other".into(),
    ];
    for alter in changes {
        let mut next = changed.clone();
        alter(&mut next);
        assert_eq!(
            Values::default().retain_unchanged(&next, &previous, login()),
            Err(Fault::Invalid)
        );
    }
}

#[test]
fn an_edit_must_explicitly_name_its_bots_expiry_and_provider() {
    for key in ["bots", "expires_at", "provider"] {
        let mut data = serde_json::to_value(item()).expect("metadata");
        data.as_object_mut().expect("object").remove(key);
        assert!(serde_json::from_value::<Item>(data).is_err());
    }
    let mut entry = item();
    entry.approval = "auto".into();
    entry.bots = Some(vec![]);
    assert_eq!(validate_item(&entry), Err(Fault::Invalid));
}

#[test]
fn provider_edits_cannot_be_smuggled_into_browse_requests() {
    use serde_json::json;

    let edit = json!({
        "vault": "a".repeat(26), "item": "b".repeat(26), "version": 1,
        "no_passkey": true, "title": "New title", "values": {}
    });
    let mut request = json!({
        "op": "browse_provider", "epoch": 1, "id": "c".repeat(32),
        "browse": {"action": "vaults", "edit": edit}
    });
    assert!(serde_json::from_value::<Op>(request.clone()).is_err());
    request["browse"] = json!({"action": "vaults"});
    request["edit"] = edit;
    assert!(serde_json::from_value::<Op>(request.clone()).is_err());
    request["op"] = json!("edit_provider_item");
    assert!(serde_json::from_value::<Op>(request).is_err());
}

#[tokio::test]
async fn member_readers_cannot_borrow_another_workspaces_authority() {
    use crate::accounts::{Accounts, Registry};
    use crate::nodes::Hub;
    use std::sync::Arc;

    let pool = || PgPool::connect_lazy("postgres://localhost/workspace").expect("lazy pool");
    let primary = pool();
    let member = primary.workspace(&"a".repeat(32));
    let other = primary.workspace(&"b".repeat(32));
    let registry = Arc::new(Registry::default());
    let bind = |pool: &PgPool, id| Accounts::new(pool.clone(), primary.clone(), &registry, id);
    let _primary = bind(&primary, None);
    let _member = bind(&member, Some("a".repeat(32)));
    let _other = bind(&other, Some("b".repeat(32)));
    let original = Hub::default();
    let nodes = Hub::member(&member);
    let owner = providers::Readers::new(&primary, &original).expect("original workspace");
    let local = providers::Readers::new(&member, &nodes).expect("member workspace");
    let cloned = member.clone();
    providers::Readers::new(&cloned, &nodes).expect("same authenticated workspace clone");
    assert!(owner.allows_engine("bws"));
    for kind in ["bws", "bw", "keychain", "vault", "custom"] {
        assert!(!local.allows_engine(kind));
    }
    assert!(providers::Readers::new(&primary, &nodes).is_err());
    assert!(providers::Readers::new(&member, &original).is_err());
    assert!(providers::Readers::new(&other, &nodes).is_err());
    assert!(providers::Readers::new(&pool(), &original).is_err());
}

#[test]
fn provider_changes_cannot_move_credentials_or_silently_reactivate_access() {
    let previous = Provider {
        id: "a".repeat(32),
        name: "Login".into(),
        kind: "op".into(),
        node: Some(4),
        bots: Some(vec![3, 5]),
        fields: vec![field("token", "api_key")],
    };
    let mut next = previous.clone();
    for (from, to, expands) in [
        (Some(vec![3, 5]), Some(vec![5]), false),
        (Some(vec![3, 5]), Some(vec![5, 7]), true),
        (Some(vec![3, 5]), None, true),
        (Some(vec![]), None, true),
        (None, None, false),
        (None, Some(vec![3, 5]), false),
        (None, Some(vec![]), false),
    ] {
        let mut previous = previous.clone();
        (previous.bots, next.bots) = (from, to);
        assert_eq!(provider_expands(&previous, &next), Ok(expands));
    }
    let changes: [fn(&mut Provider); 4] = [
        |p| p.node = None,
        |p| p.node = Some(6),
        |p| p.kind = "other".into(),
        |p| p.fields[0].label = "Other key".into(),
    ];
    for change in changes {
        let mut next = previous.clone();
        change(&mut next);
        assert_eq!(provider_expands(&previous, &next), Err(Fault::Conflict));
    }
}

#[test]
fn typed_codes_are_never_saved_even_with_explicit_opt_in() {
    let fields = [field("pass", "password"), field("code", "otp")];
    let input = BTreeMap::from([
        ("pass".into(), "test-password".into()),
        ("code".into(), "123456".into()),
    ]);
    let item = input_item(3, ORIGIN, "Login", &fields, &input).expect("save password");
    assert!(item.approval == "ask" && item.bots == Some(vec![3]) && item.provider.is_none());
    let selected = values::Selected {
        fields: &item.fields,
        values: &input,
    };
    let serialized = serde_json::to_value(selected).expect("selected fields");
    assert!(serialized.get("pass").is_some() && serialized.get("code").is_none());
    let code = BTreeMap::from([("code".into(), "123456".into())]);
    assert!(input_item(3, ORIGIN, "Code", &fields[1..], &code).is_err());
}

#[test]
fn totp_uses_rfc_6238_sha1_vectors_truncated_to_six_digits() {
    // Public RFC 6238 Appendix B test secret, Base32 encoded.
    let seed = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
    for (at, expected) in [
        (59, "287082"),
        (1_111_111_109, "081804"),
        (20_000_000_000, "353130"),
    ] {
        assert!(values::totp(seed, at).is_ok_and(|code| code == expected));
    }
    assert!(values::totp("123456", 59).is_err());
    assert!(values::totp("not a valid seed!", 59).is_err());
}

#[test]
fn files_require_the_workspace_key_and_exact_authenticated_metadata() {
    let dir = tempfile::tempdir().expect("temp dir");
    let vault = |root| Vault::new(&[root; 32], dir.path().join("ai"), DIR, DOMAIN).expect("vault");
    let files = vault(1);
    let mut entry = item();
    let scope = serde_json::to_string(&entry).expect("metadata");
    let generation = "9".repeat(64);
    let account = "b".repeat(32);
    let id = store::identity(&account, "item", &entry.id);
    files
        .write(&id, &scope, &generation, &login().0)
        .expect("seal");
    let sealed = std::fs::read(dir.path().join("ai").join(DIR).join(&generation)).expect("file");
    for value in login().0.values() {
        assert!(!scope.contains(value));
        assert!(
            !sealed
                .windows(value.len())
                .any(|window| window == value.as_bytes())
        );
    }
    assert!(matches!(
        files.read::<Values>(&id, &scope, &generation),
        Ok(Stored::Found(_))
    ));
    assert_eq!(files.check(&id, &scope, &generation), Ok(()));
    for wrong in [
        store::identity(&"c".repeat(32), "item", &entry.id),
        store::identity(&account, "provider", &entry.id),
        store::identity(&account, "item", &"d".repeat(32)),
    ] {
        assert_eq!(
            files.check(&wrong, &scope, &generation),
            Err(Fault::Invalid)
        );
        assert!(matches!(
            files.read::<Values>(&wrong, &scope, &generation),
            Ok(Stored::Lost)
        ));
    }
    assert!(matches!(
        vault(2).read::<Values>(&id, &scope, &generation),
        Ok(Stored::Lost)
    ));
    entry.origin = "https://other.example.com".into();
    let altered = serde_json::to_string(&entry).expect("metadata");
    assert!(matches!(
        files.read::<Values>(&id, &altered, &generation),
        Ok(Stored::Lost)
    ));
    assert_eq!(files.check(&id, &altered, &generation), Err(Fault::Invalid));
}

#[test]
fn startup_and_use_refuse_nonprivate_or_redirected_files() {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};

    let dir = tempfile::tempdir().expect("private root");
    let home = dir.path().join("ai");
    let files = Vault::new(&[1; 32], home.clone(), DIR, DOMAIN).expect("vault");
    let generation = "e".repeat(64);
    let path = home.join(DIR).join(&generation);
    let other = dir.path().join("other");
    let id = store::identity(&"a".repeat(32), "item", &item().id);
    let scope = serde_json::to_string(&item()).expect("metadata");
    let check = || files.check(&id, &scope, &generation);
    let denied = || {
        assert_eq!(check(), Err(Fault::Invalid));
        assert!(matches!(
            files.read::<Values>(&id, &scope, &generation),
            Ok(Stored::Lost)
        ));
    };
    files
        .write(&id, &scope, &generation, &login().0)
        .expect("seal");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).expect("chmod");
    denied();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("chmod");
    fs::hard_link(&path, &other).expect("extra link");
    denied();
    fs::remove_file(&path).expect("unlink");
    assert_eq!(check(), Ok(()), "missing file disables only that entry");
    assert!(matches!(
        files.read::<Values>(&id, &scope, &generation),
        Ok(Stored::Lost)
    ));
    symlink(&other, &path).expect("symlink");
    denied();
    fs::remove_file(&path).expect("unlink symlink");
    rustix::fs::mkfifoat(rustix::fs::CWD, &path, rustix::fs::Mode::RUSR).expect("fifo");
    denied();
}

#[tokio::test]
async fn a_grant_to_every_bot_covers_later_ones_but_none_that_does_not_exist() {
    use crate::accounts::{Accounts, Registry};
    use crate::nodes::Hub;
    use std::sync::Arc;

    let database = croffle_engine_core::testing::Database::create().await;
    let pool = &database.pool;
    let device = database.pair().await;
    let registry = Arc::new(Registry::default());
    let _binding = Accounts::new(pool.clone(), pool.clone(), &registry, None);
    let nodes = Hub::default();
    let create = async |name: &str| -> i64 {
        sqlx::query_scalar(
            "INSERT INTO croffle.bots (name, created_by) VALUES ($1, $2) RETURNING id",
        )
        .bind(name)
        .bind(device)
        .fetch_one(pool)
        .await
        .expect("bot")
    };
    let listed = create("Listed").await;
    let deleted = create("Deleted").await;

    let mut entry = item();
    entry.bots = None;
    entry.approval = "auto".into();
    entry.desktop = true;
    entry.expires_at = None;
    let (_, everyone) = linked_item("op");
    let mut some = everyone.clone();
    some.id = "c".repeat(32);
    some.bots = Some(vec![listed, deleted]);
    let everyone = Provider {
        bots: None,
        ..everyone
    };
    let mut revisions = Vec::new();
    for (kind, id, metadata) in [
        ("item", &entry.id, serde_json::to_string(&entry)),
        ("provider", &everyone.id, serde_json::to_string(&everyone)),
        ("provider", &some.id, serde_json::to_string(&some)),
    ] {
        sqlx::query(
            "INSERT INTO croffle.vault_entries (id, kind, metadata, generation) \
             VALUES ($1, $2, $3, $1 || $1)",
        )
        .bind(id)
        .bind(kind)
        .bind(metadata.expect("metadata"))
        .execute(pool)
        .await
        .expect("entry");
        let revision: String =
            sqlx::query_scalar("SELECT public_id FROM croffle.vault_index WHERE id = $1")
                .bind(id)
                .fetch_one(pool)
                .await
                .expect("revision");
        revisions.push(revision);
    }
    let later = create("Later").await;
    sqlx::query("UPDATE croffle.bot_records SET deleted_at = now() WHERE id = $1")
        .bind(deleted)
        .execute(pool)
        .await
        .expect("delete bot");

    let connections = &revisions[1..];
    for (bot, visible) in [
        (listed, connections),
        (later, &connections[..1]),
        (deleted, &[]),
        (later + 1, &[]),
    ] {
        let found = catalog::connections(pool, &nodes, device, 0, bot)
            .await
            .expect("connections");
        assert!(found.iter().map(|row| &row.id).eq(visible), "bot {bot}");
        for revision in connections {
            let mut tx = pool.begin().await.expect("begin");
            let found = providers::connection(&mut tx, revision, Some(bot)).await;
            let expected = if visible.contains(revision) {
                Ok(())
            } else {
                Err(Fault::Forbidden)
            };
            assert_eq!(found.map(drop), expected, "bot {bot}");
        }
        let expected = if visible.is_empty() {
            Err(Fault::Forbidden)
        } else {
            Ok(1)
        };
        let items = eligible(pool, bot, ORIGIN, 0).await;
        assert_eq!(items.map(|items| items.len()), expected, "bot {bot}");
        let items = desktop_items(pool, bot, 0).await;
        assert_eq!(items.map(|items| items.len()), expected, "bot {bot}");
    }
    database.drop().await;
}

const TEST_ROOT: [u8; 32] = [13; 32];

#[derive(sqlx::FromRow, PartialEq, Eq)]
struct Sealed {
    id: String,
    kind: String,
    metadata: String,
    generation: String,
    public_id: String,
}

async fn sealed(pool: &PgPool) -> Vec<Sealed> {
    sqlx::query_as(
        "SELECT id, kind, metadata, generation, public_id FROM croffle.vault_index \
         ORDER BY id",
    )
    .fetch_all(pool)
    .await
    .expect("sealed entries")
}

async fn rotate_once(pool: &PgPool, device: i64, version: i64) {
    use std::fs;

    let home = crate::secrets::home().expect("initialized engine");
    let dir = home.join(DIR);
    let workspace = keys::Workspace::for_pool(pool).await.expect("workspace");
    let mut linked = item();
    linked.id = "b".repeat(32);
    let provider = Provider {
        id: "c".repeat(32),
        name: "Work".into(),
        kind: "op".into(),
        node: None,
        bots: Some(vec![3]),
        fields: vec![field("token", "api_key")],
    };
    linked.provider = Some(provider.id.clone());
    let entries = [
        (
            "item",
            serde_json::to_value(item()).expect("login"),
            login(),
        ),
        (
            "item",
            serde_json::to_value(linked).expect("link"),
            Values(BTreeMap::from([
                ("user".into(), "op://work/test/user".into()),
                ("pass".into(), "op://work/test/password".into()),
            ])),
        ),
        (
            "provider",
            serde_json::to_value(provider).expect("provider"),
            Values(BTreeMap::from([(
                "token".into(),
                "test-provider-value".into(),
            )])),
        ),
    ];
    if version == 1 {
        for (kind, metadata, values) in &entries {
            Writer::begin(pool, device)
                .await
                .expect("writer")
                .save(
                    kind,
                    metadata["id"].as_str().expect("id"),
                    metadata,
                    &values.0,
                    None,
                )
                .await
                .expect("save");
        }
    }

    let before = sealed(pool).await;
    assert_eq!(before.len(), entries.len());
    let (mut tx, files) = store::reader(pool, device).await.expect("reader");
    assert_eq!(files.version(), version);
    let old_key = if version == 1 {
        // The unversioned implementation must still open every v1 file.
        Vault::new(&TEST_ROOT, home.to_path_buf(), DIR, DOMAIN).expect("legacy key")
    } else {
        keys::Version::current(&mut tx)
            .await
            .expect("version")
            .vault(Some(&TEST_ROOT), home.to_path_buf())
            .expect("prior key")
    };
    for (row, (_, _, values)) in before.iter().zip(&entries) {
        let binding = store::identity(&workspace.account, &row.kind, &row.id);
        assert!(matches!(
            old_key.read::<Values>(&binding, &row.metadata, &row.generation),
            Ok(Stored::Found(actual)) if actual.0 == values.0
        ));
    }
    tx.commit().await.expect("release reader");

    // Fail at the last file, after earlier rows and the active key have
    // already been staged. Neither absence nor corruption can be skipped.
    let path = dir.join(&before[2].generation);
    let backup = fs::read(&path).expect("provider backup");
    let hidden = dir.join("removed");
    fs::rename(&path, &hidden).expect("remove file");
    for missing in [true, false] {
        if !missing {
            fs::rename(&hidden, &path).expect("put file back");
            fs::write(&path, b"damaged").expect("damage file");
        }
        assert_eq!(
            Writer::begin(pool, device)
                .await
                .expect("writer")
                .rotate()
                .await,
            Err(Fault::Unavailable)
        );
        assert!(sealed(pool).await == before);
        let (mut tx, files) = store::reader(pool, device).await.expect("after abort");
        assert_eq!(files.version(), version);
        let login_row = Entry::get(&mut tx, "item", &before[0].public_id)
            .await
            .expect("prior ID");
        assert!(login_row.open(&files).is_ok_and(|v| v.0 == entries[0].2.0));
        tx.commit().await.expect("release reader");
    }
    fs::write(path, backup).expect("restore provider");
    Writer::begin(pool, device)
        .await
        .expect("writer")
        .rotate()
        .await
        .expect("rotate");

    let after = sealed(pool).await;
    assert_eq!(after.len(), entries.len());
    let (mut tx, files) = store::reader(pool, device).await.expect("new reader");
    assert_eq!(files.version(), version + 1);
    for ((old, row), (_, _, values)) in before.iter().zip(&after).zip(&entries) {
        assert!(old.id == row.id && old.metadata == row.metadata);
        assert_ne!(old.generation, row.generation);
        assert!(!dir.join(&old.generation).exists());
        assert!(matches!(
            Entry::get(&mut tx, &old.kind, &old.public_id).await,
            Err(Fault::Conflict)
        ));
        let current = Entry::get(&mut tx, &row.kind, &row.public_id)
            .await
            .expect("new revision");
        assert!(current.open(&files).is_ok_and(|v| v.0 == values.0));
        let binding = store::identity(&workspace.account, &row.kind, &row.id);
        assert!(matches!(
            old_key.read::<Values>(&binding, &row.metadata, &row.generation),
            Ok(Stored::Lost)
        ));
    }
    tx.commit().await.expect("release reader");
}

/// Run twice against the same disposable database and home but fresh
/// process-wide engine keys. The second startup must ignore rollback
/// orphans and open the first rotation's committed generations.
#[tokio::test]
async fn rotation_recovers_after_rollback_and_restart() {
    use std::sync::Arc;
    use std::time::Duration;

    use crate::{accounts, db, home, secrets};

    const CHILD: &str = "CROFFLE_TEST_ROTATION";
    if let Ok(args) = std::env::var(CHILD) {
        let (database, device, version): (String, i64, i64) =
            serde_json::from_str(&args).expect("child parameters");
        let options: sqlx::postgres::PgConnectOptions = std::env::var("DATABASE_URL")
            .expect("isolated cluster")
            .parse()
            .expect("options");
        let pool = db::connect(options.database(&database))
            .await
            .expect("test pool");
        secrets::initialize(&pool).await.expect("startup");
        let registry = Arc::new(accounts::Registry::default());
        let _binding = accounts::Accounts::new(pool.clone(), pool.clone(), &registry, None);
        rotate_once(&pool, device, version).await;
        return;
    }

    let database = croffle_engine_core::testing::Database::create().await;
    let device = database.pair().await;
    let options = database.pool.connect_options();
    let name = options.get_database().expect("isolated database");
    let area = tempfile::tempdir().expect("test directory");
    let (_, module) = module_path!().split_once("::").expect("crate prefix");
    let test = format!("{module}::rotation_recovers_after_rollback_and_restart");
    for version in [1, 2] {
        let mut command =
            tokio::process::Command::new(std::env::current_exe().expect("test binary"));
        command
            .args([test.as_str(), "--exact", "--nocapture", "--test-threads=1"])
            .env(
                CHILD,
                serde_json::to_string(&(name, device, version)).expect("child parameters"),
            )
            .env(home::HOME, area.path().join("ai"))
            .env(secrets::KEY_VAR, hex::encode(TEST_ROOT))
            .kill_on_drop(true);
        let output = tokio::time::timeout(Duration::from_secs(30), command.output())
            .await
            .expect("child timeout")
            .expect("child process");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success() && stdout.contains("test result: ok. 1 passed"),
            "rotation child failed:\n{stdout}\n{stderr}"
        );
    }
    database.drop().await;
}
