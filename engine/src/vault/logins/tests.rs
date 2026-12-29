use super::*;

const VAULT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaa";
const ITEM: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbb";

fn listing(entries: Vec<Choice>) -> Listing {
    Listing {
        entries,
        partial: false,
    }
}

fn field(id: &str, kind: &str) -> Field {
    Field {
        id: id.into(),
        kind: kind.into(),
        label: "Bot label".into(),
    }
}

#[test]
fn aliases_keep_form_ids_and_kinds_but_not_bot_labels() {
    for (id, kind) in [
        ("login", "text"),
        ("UserName", "text"),
        ("user", "text"),
        ("email", "text"),
        ("email", "email"),
    ] {
        let requested = [
            field(id, kind),
            field("pass", "password"),
            field("code", "otp"),
        ];
        let fields = mapped(&requested).expect("supported Login");
        for (source, target) in fields.iter().zip(&requested) {
            assert_eq!(source.id, target.id);
            assert_eq!(source.kind, target.kind);
        }
        assert_eq!(fields[0].label, "Username");
        assert_eq!(fields[1].label, "Password");
        assert_eq!(fields[2].label, "One-time code");
    }
}

#[test]
fn no_partial_mappings_or_duplicate_roles() {
    let password = field("password", "password");
    for other in [
        field("notes", "text"),
        field("token", "api_key"),
        field("login", "concealed"),
        field("confirm", "password"),
    ] {
        assert!(mapped(&[password.clone(), other]).is_none());
    }
    assert!(mapped(&[field("login", "text"), field("email", "email")]).is_none());
    assert!(mapped(&[field("code", "otp"), field("other", "otp")]).is_none());
}

fn source(id: &str, kind: &str, label: &str) -> Choice {
    let suffix = if kind == "otp" { "?attribute=otp" } else { "" };
    Choice {
        id: id.into(),
        label: label.into(),
        kind: Some(kind.into()),
        reference: Some(format!("op://{VAULT}/{ITEM}/{id}{suffix}")),
        username: None,
        version: None,
        editable: None,
        website_editable: None,
        sites: Vec::new(),
    }
}

#[test]
fn only_top_level_standard_fields_and_one_generated_code() {
    let mut listed = listing(vec![
        source("section/username", "text", "Username"),
        source("other", "password", "Password"),
        source("password", "concealed", "Password"),
        source("code", "text", "One-time code"),
    ]);
    assert!(Role::Username.reference(&listed).is_none());
    assert!(Role::Password.reference(&listed).is_none());
    assert!(Role::Otp.reference(&listed).is_none());
    listed.entries.truncate(2);
    listed.entries.extend([
        source("username", "text", "Account"),
        source("password", "password", "Sign in"),
        source("section/totp", "otp", "Code"),
    ]);
    assert!(listed.valid_for(
        "op",
        &Browse::Fields {
            vault: VAULT.into(),
            item: ITEM.into()
        }
    ));
    assert_eq!(
        Role::Username
            .reference(&listed)
            .expect("standard username"),
        format!("op://{VAULT}/{ITEM}/username")
    );
    assert_eq!(
        Role::Password
            .reference(&listed)
            .expect("standard password"),
        format!("op://{VAULT}/{ITEM}/password")
    );
    assert_eq!(
        Role::Otp.reference(&listed).expect("generated code"),
        format!("op://{VAULT}/{ITEM}/section/totp?attribute=otp")
    );
    listed.entries.push(source("another", "otp", "Backup"));
    assert!(Role::Otp.reference(&listed).is_none());
}

#[test]
fn dashlane_maps_either_username_source_and_only_a_generated_code() {
    const ITEM_ID: &str = "ABCD1234-5678-4000-8000-123456789ABC";
    let browse = Browse::Fields {
        vault: "dashlane".into(),
        item: ITEM_ID.into(),
    };
    let source = |id: &str, label: &str, kind: &str, suffix: &str| Choice {
        id: id.into(),
        label: label.into(),
        kind: Some(kind.into()),
        reference: Some(format!("dl://{ITEM_ID}/{suffix}")),
        username: None,
        version: None,
        editable: None,
        website_editable: None,
        sites: Vec::new(),
    };
    for (label, kind, suffix) in [("Username", "text", "login"), ("Email", "email", "email")] {
        let listed = listing(vec![
            source("username", label, kind, suffix),
            source("password", "Password", "password", "password"),
            source("otp", "One-time password", "otp", "otp"),
        ]);
        assert!(listed.valid_for("dcli", &browse));
        for (role, expected) in [
            (Role::Username, suffix),
            (Role::Password, "password"),
            (Role::Otp, "otp"),
        ] {
            assert_eq!(
                role.reference(&listed).expect("supported role"),
                format!("dl://{ITEM_ID}/{expected}")
            );
        }
    }
}

#[test]
fn provider_codes_are_not_seeds_or_uris() {
    let code = field("code", "otp");
    for value in ["012345", "12345678"] {
        assert_eq!(
            Values::default().insert_resolved(&code, value.into(), &mut 0),
            Ok(())
        );
    }
    for value in ["12345", "123456789", "ABCDEF", "otpauth://totp/Example"] {
        assert_eq!(
            Values::default().insert_resolved(&code, value.into(), &mut 0),
            Err(Fault::Unavailable)
        );
    }
}

/// Rechecks ask by the login's own title, not by the search that found it.
fn asks_by_title(lookup: Result<Browse, Fault>, title: &str) -> bool {
    matches!(lookup, Ok(Browse::OtherLogins { origin, query: Some(query) })
        if origin == "https://example.com" && query == title)
}

fn choice(item: &str, version: u64, title: &str) -> Choice {
    Choice {
        id: format!("{VAULT}/{item}/{version}"),
        label: title.into(),
        reference: None,
        kind: None,
        username: Some("alex@example.com".into()),
        version: None,
        editable: None,
        website_editable: None,
        sites: Vec::new(),
    }
}

fn connection(kind: &str) -> catalog::Connection {
    catalog::Connection {
        id: "a".repeat(32),
        name: "Work".into(),
        kind: kind.into(),
    }
}

fn exact_login(choice: Choice, kind: &str, fields: &[Field]) -> Login {
    let mut logins = Logins::default();
    let lookup = Arc::new(Browse::Logins {
        origin: "https://example.com".into(),
    });
    logins
        .add(&choice, &connection(kind), &lookup, 7, fields, "")
        .expect("add");
    logins.entries.pop().expect("login")
}

#[test]
fn other_sites_require_consent_and_pin_the_destination_privately() {
    let fields = [field("pass", "password")];
    let mut logins = Logins::default();
    let lookup = Arc::new(Browse::OtherLogins {
        origin: "https://example.com".into(),
        query: Some("alex@".into()),
    });
    let provider = connection("op");
    let add = |logins: &mut Logins, row| {
        logins
            .add(&row, &provider, &lookup, 7, &fields, "alex@")
            .expect("add")
    };
    for index in 0..MAX_ITEMS {
        assert!(add(
            &mut logins,
            choice(&format!("{index:026}"), 3, "Example")
        ));
    }
    assert!(!logins.unnamed);
    assert!(add(
        &mut logins,
        Choice {
            username: None,
            ..choice(ITEM, 3, "Example")
        }
    ));
    assert!(logins.unnamed);
    assert!(!logins.unavailable);
    assert!(!add(&mut logins, choice(ITEM, 3, "Example")));
    assert!(logins.unavailable);
    assert_eq!(logins.entries.len(), MAX_ITEMS as usize);
    let login = &logins.entries[0];
    assert!(login.item.origin.is_empty());
    assert!(matches!(
        login.lookup(7, Selection::SoleMatch),
        Err(Fault::Forbidden)
    ));
    assert!(!login.exact());
    assert!(asks_by_title(login.lookup(7, Selection::Paired), "Example"));
    let same = "0".repeat(26);
    assert_eq!(
        login.confirm(
            listing(vec![choice(&same, 3, "Example")]),
            Selection::Paired
        ),
        Ok(())
    );
    assert_eq!(
        login.confirm(
            listing(vec![choice(&same, 4, "Example")]),
            Selection::Paired
        ),
        Err(Fault::Conflict)
    );
}

#[test]
fn trusted_lookup_requires_the_same_bot_destination_and_versioned_account() {
    let origin = "https://example.com";
    let fields = [field("pass", "password")];
    let discover = |origin: &str, row| {
        let mut logins = Logins::default();
        let lookup = Arc::new(Browse::OtherLogins {
            origin: origin.into(),
            query: Some("alex@example.com".into()),
        });
        logins
            .add(&row, &connection("op"), &lookup, 7, &fields, "")
            .expect("add");
        logins.entries.pop().expect("login")
    };
    let approved = discover(origin, choice(ITEM, 3, "Example"));
    let site = trust::Site::live(&approved, 7, origin).expect("trust");
    let trusted = Selection::Trusted(&site);
    let mut login = discover(origin, choice(ITEM, 3, "Example"));
    assert!(asks_by_title(login.lookup(7, trusted), "Example"));
    assert_eq!(
        login.confirm(
            listing(vec![choice(VAULT, 1, "Other"), choice(ITEM, 3, "Example")]),
            trusted
        ),
        Ok(())
    );
    assert!(matches!(login.lookup(8, trusted), Err(Fault::Forbidden)));
    login.item.provider = Some("b".repeat(32));
    let row = || choice(ITEM, 3, "Example");
    for changed in [
        login,
        exact_login(row(), "op", &fields),
        discover("https://example.com:8443", row()),
        discover(origin, choice(VAULT, 3, "Example")),
        discover(origin, choice(ITEM, 4, "Example")),
        discover(origin, choice(ITEM, 3, "Renamed")),
        discover(
            origin,
            Choice {
                username: None,
                ..row()
            },
        ),
    ] {
        assert!(matches!(changed.lookup(7, trusted), Err(Fault::Forbidden)));
    }
}

#[test]
fn missing_username_never_substitutes_the_one_password_connection_name() {
    for (kind, expected) in [("op", "Example"), ("dcli", "Example · Work")] {
        let login = exact_login(
            Choice {
                username: None,
                ..choice(ITEM, 3, "Example")
            },
            kind,
            &[],
        );
        assert_eq!(login.item.name, expected);
    }
}

#[test]
fn the_pending_choice_is_private_and_pinned_to_the_original_login() {
    let fields = [field("pass", "password")];
    let login = exact_login(choice(ITEM, 3, "Example"), "op", &fields);
    let public = serde_json::to_string(&login.item).expect("view");
    assert!(login.item.id.starts_with("op:"));
    assert!(!public.contains(&format!("{VAULT}/{ITEM}")));
    assert_eq!(login.item.name, "Example · alex@example.com");
    assert!(!crate::vault::permitted(&login.item, &fields, true));
    assert_eq!(login.revision(8), Err(Fault::Forbidden));
    assert!(login.exact());
    for selection in [Selection::Paired, Selection::SoleMatch] {
        assert!(matches!(
            login.lookup(7, selection),
            Ok(Browse::Logins { origin }) if origin == "https://example.com"
        ));
        let confirm = |entries| login.confirm(listing(entries), selection);
        assert_eq!(confirm(vec![choice(ITEM, 3, "Example")]), Ok(()));
        assert_eq!(confirm(vec![]), Err(Fault::Conflict));
        // A login that was left out may be another match for this site.
        let mut cut = listing(vec![choice(ITEM, 3, "Example")]);
        cut.partial = true;
        assert_eq!(
            login.confirm(cut, selection).is_err(),
            matches!(selection, Selection::SoleMatch)
        );
        // A slow reader may leave the username out of either listing.
        let unnamed = |version, title| Choice {
            username: None,
            ..choice(ITEM, version, title)
        };
        assert_eq!(confirm(vec![unnamed(3, "Example")]), Ok(()));
        for other in [unnamed(4, "Example"), unnamed(3, "Renamed")] {
            assert_eq!(confirm(vec![other]), Err(Fault::Conflict));
        }
        let entries = vec![choice(ITEM, 3, "Example")];
        let found_unnamed = exact_login(unnamed(3, "Example"), "op", &fields);
        assert_eq!(found_unnamed.confirm(listing(entries), selection), Ok(()));
        for other in [
            choice(ITEM, 3, "Renamed"),
            Choice {
                username: Some("other@example.com".into()),
                ..choice(ITEM, 3, "Example")
            },
            choice(ITEM, 4, "Example"),
            choice(VAULT, 3, "Example"),
        ] {
            assert_eq!(confirm(vec![other]), Err(Fault::Conflict));
        }
        let multiple = vec![choice(VAULT, 1, "Other"), choice(ITEM, 3, "Example")];
        assert_eq!(
            confirm(multiple),
            if matches!(selection, Selection::SoleMatch) {
                Err(Fault::Conflict)
            } else {
                Ok(())
            }
        );
    }
}

#[test]
fn kept_names_fill_in_for_a_reader_without_changing_what_is_listed() {
    let fields = [field("pass", "password")];
    let logins = |rows: Vec<Choice>, unavailable| Logins {
        entries: rows
            .into_iter()
            .map(|row| exact_login(row, "op", &fields))
            .collect(),
        unavailable,
        ..Logins::default()
    };
    let mut card = logins(vec![choice(ITEM, 3, "Example")], true);
    let shown = card.entries[0].item.id.clone();
    let rows = || vec![choice(ITEM, 3, "Example"), choice(VAULT, 1, "Other")];
    card.fill(logins(rows(), false));
    assert_eq!(card.entries.len(), 2);
    assert_eq!(card.entries[0].item.id, shown);
    assert!(card.kept && card.unavailable, "the reader gave no answer");

    // The next answer to a search keeps the IDs of what it lists again.
    let mut again = logins(rows(), false);
    again.keep_ids(&card.entries);
    let ids = |logins: &Logins| -> Vec<_> {
        let entries = logins.entries.iter();
        entries.map(|login| login.item.id.clone()).collect()
    };
    assert_eq!(ids(&again), ids(&card));
    let mut newer = logins(vec![choice(ITEM, 4, "Example")], false);
    newer.keep_ids(&card.entries);
    assert_ne!(newer.entries[0].item.id, shown);
}

#[test]
fn a_login_is_an_account_only_here_and_by_its_whole_username() {
    let fields = [field("pass", "password")];
    let login = exact_login(choice(ITEM, 3, "Example"), "op", &fields);
    for same in ["alex@example.com", "Alex@Example.com"] {
        assert!(login.is_account(same));
    }
    for other in ["lex@example.com", "alex@example.co", "Example", ""] {
        assert!(!login.is_account(other));
    }
    let code = login.for_fields(&[field("code", "otp")]).expect("a code");
    assert_eq!(code.locator, login.locator);
    assert_eq!(code.item.fields[0].id, "code");
    assert!(login.for_fields(&[field("notes", "text")]).is_none());
    let elsewhere = Login {
        lookup: Arc::new(Browse::OtherLogins {
            origin: "https://example.com".into(),
            query: None,
        }),
        ..login
    };
    assert!(!elsewhere.is_account("alex@example.com"));
}
