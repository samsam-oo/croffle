use super::super::Field;
use super::*;

const SITE: &str = "https://signin.example.com";

fn input(role: Role, name: Option<&str>) -> Input {
    Input {
        role,
        target: "@fill:1".into(),
        name: name.map(Into::into),
    }
}

fn page(origin: &str, roles: &[Role]) -> Page {
    Page {
        text: format!("url: {origin}"),
        site: Some(origin.into()),
        origin: Some(origin.into()),
        inputs: roles.iter().map(|role| input(*role, None)).collect(),
        submit: true,
    }
}

/// The page at `site` with these inputs in a frame of `origin`.
fn framed(site: &str, origin: &str, roles: &[Role]) -> Page {
    Page {
        site: Some(site.into()),
        ..page(origin, roles)
    }
}

fn after(entered: &[Role]) -> Progress {
    let site = (!entered.is_empty()).then(|| SITE.to_owned());
    Progress {
        site: site.clone(),
        origin: site,
        entered: entered.to_vec(),
    }
}

fn next(entered: &[Role], shown: &[Role]) -> Result<Vec<Role>, Stop> {
    let page = page(SITE, shown);
    let step = after(entered).next(&page)?;
    Ok(step.into_iter().map(|input| input.role).collect())
}

#[test]
fn a_step_fills_only_what_is_clear_and_new() {
    use Role::{Otp, Password, Username};
    for (entered, shown, step) in [
        (&[][..], &[Username][..], Ok(&[Username][..])),
        (&[], &[Username, Password], Ok(&[Username, Password])),
        (&[], &[Password], Ok(&[Password])),
        (&[], &[Otp], Ok(&[Otp])),
        (&[], &[], Err(Stop::NoFields)),
        (&[], &[Username, Password, Password], Err(Stop::NoFields)),
        (&[], &[Password, Otp], Err(Stop::NoFields)),
        // The username often stays beside the next step.
        (&[Username], &[Username, Password], Ok(&[Password])),
        (&[Username, Password], &[Password, Otp], Ok(&[Otp])),
        (&[Username], &[Password, Otp], Err(Stop::NoFields)),
        (&[Username], &[Username], Err(Stop::Rejected)),
        (&[Username, Password], &[Username], Err(Stop::Rejected)),
        (&[Password, Otp], &[Otp], Err(Stop::Rejected)),
        // Not the password again, but a new one to choose.
        (&[Password], &[Password, Password], Err(Stop::NoFields)),
        (&[Password], &[], Err(Stop::Advanced)),
    ] {
        assert_eq!(
            next(entered, shown),
            step.map(<[Role]>::to_vec),
            "{entered:?} {shown:?}"
        );
    }
}

#[test]
fn another_site_or_an_unread_page_ends_the_sign_in() {
    use Role::{Password, Username};
    let progress = after(&[Username]);
    for (origin, stop) in [
        ("https://other.example.com", Some(Stop::Moved)),
        ("https://signin.example.com:8443", Some(Stop::Moved)),
        (SITE, None),
    ] {
        assert_eq!(progress.blocked(&page(origin, &[Password])), stop);
        assert_eq!(after(&[]).blocked(&page(origin, &[Password])), None);
    }
    // Also where the other site asks for nothing.
    let elsewhere = page("https://other.example.com", &[]);
    assert_eq!(progress.next(&elsewhere).err(), Some(Stop::Moved));

    let failed = Page {
        text: "error: a dialog is open".into(),
        ..Page::default()
    };
    assert_eq!(after(&[]).next(&failed).err(), Some(Stop::Unread));
    assert_eq!(progress.next(&failed).err(), Some(Stop::Unseen));
}

#[test]
fn a_frame_moves_a_sign_in_only_with_fields_of_another_origin() {
    use Role::{Password, Username};
    const AROUND: &str = "https://www.example.org";
    const OTHER: &str = "https://other.example.com";
    let progress = |entered: &[Role]| Progress {
        site: Some(AROUND.into()),
        ..after(entered)
    };
    let next = |page: &Page| {
        let step = progress(&[Username]).next(page)?;
        Ok(step.len())
    };
    assert_eq!(next(&framed(AROUND, SITE, &[Password])), Ok(1));
    for moved in [
        framed(AROUND, OTHER, &[Password]),
        framed(OTHER, SITE, &[Password]),
        // Fields of the page itself, after those of its frame.
        page(AROUND, &[Password]),
        page(OTHER, &[]),
    ] {
        assert_eq!(next(&moved), Err(Stop::Moved), "{}", moved.text);
        assert!(!progress(&[Username]).pending(&moved));
    }
    // The frame is gone, or only another one has something to say.
    let gone = Page {
        origin: None,
        ..page(AROUND, &[])
    };
    for page in [gone, framed(AROUND, OTHER, &[])] {
        assert_eq!(next(&page), Err(Stop::Advanced));
        assert!(progress(&[Username]).pending(&page));
        assert!(!progress(&[Username, Password]).pending(&page));
    }
}

#[test]
fn only_an_unclear_page_gets_another_look() {
    use Role::{Password, Username};
    for (entered, shown, pending) in [
        (&[Username][..], &[Username][..], true),
        (&[Username], &[], true),
        (&[Username], &[Password], false),
        (&[Password], &[Password], true),
        (&[Password], &[], false),
        (&[Username, Password], &[], false),
    ] {
        assert_eq!(
            after(entered).pending(&page(SITE, shown)),
            pending,
            "{entered:?} {shown:?}"
        );
    }
    assert!(!after(&[Username]).pending(&page("https://other.example.com", &[])));
}

fn item(fields: &[(&str, &str)]) -> Item {
    Item {
        id: "saved".into(),
        name: "Account".into(),
        fields: fields
            .iter()
            .map(|(id, kind)| Field {
                id: (*id).into(),
                label: "Field".into(),
                kind: (*kind).into(),
            })
            .collect(),
        origin: SITE.into(),
        approval: "ask".into(),
        bots: Some(vec![1]),
        expires_at: None,
        provider: None,
        desktop: false,
        commands: false,
    }
}

#[test]
fn fields_are_the_ones_the_sites_saved_items_have() {
    let user = input(Role::Username, Some("login"));
    let word = input(Role::Password, None);
    let step = [&user, &word];
    let usual = [("username", "text"), ("password", "password")];
    let named = item(&[("login", "text"), ("pass", "password"), ("note", "text")]);
    let email = item(&[("email", "email"), ("password", "password")]);
    let half = item(&[("api", "api_key"), ("password", "password")]);

    assert_eq!(fields(&step, &[]), usual);
    let items = [named, half];
    assert_eq!(
        fields(&step, &items),
        [("login", "text"), ("pass", "password")]
    );
    let items = [email];
    assert_eq!(
        fields(&step, &items),
        [("email", "email"), ("password", "password")]
    );
    // Items that differ, and two usernames of which none has the input's name.
    let [email] = items;
    let items = [item(&usual[..]), email];
    assert_eq!(fields(&step, &items), usual);
    let items = [item(&[
        ("user", "text"),
        ("email", "text"),
        ("password", "password"),
    ])];
    assert_eq!(fields(&step, &items), usual);
    let user = input(Role::Username, Some("email"));
    assert_eq!(fields(&[&user], &items), [("email", "text")]);
}

#[test]
fn a_card_is_titled_from_the_hosts_alone() {
    let caller = Caller {
        session: 1,
        bot: 2,
        turn: 3,
        device: 4,
        epoch: 0,
    };
    let word = input(Role::Password, None);
    let long = format!("https://{0}.{0}.example.com", "a".repeat(60));
    let port = "https://signin.example.com:8443";
    let around = "https://www.example.org";
    let on = "Sign in to signin.example.com on www.example.org";
    for (origin, site, title) in [
        (port, None, "Sign in to signin.example.com"),
        (port, Some(SITE), "Sign in to signin.example.com"),
        (port, Some(around), on),
        (port, Some(&*long), "Sign in to signin.example.com"),
        (&long, None, "Sign in"),
    ] {
        let form = form(caller, origin, site, &[&word], &[], None, true).expect("form");
        assert_eq!((form.title.as_str(), form.origin.as_str()), (title, origin));
        assert!(form.submits && !form.allow_save);
    }
    let account = Some(" alex".to_owned());
    assert!(form(caller, SITE, None, &[&word], &[], account, true).is_err());
}

#[test]
fn an_answer_is_its_status_then_the_page() {
    let shown = page(SITE, &[]);
    assert_eq!(
        Stop::Advanced.answer(Some(shown)).expect("answer"),
        "{\"status\":\"advanced\",\"next\":\"No sign-in fields are left, which does not prove \
         that you are signed in: check the page. If it asks how to verify, click the way that \
         fits and call login again.\"}\n\nurl: https://signin.example.com"
    );
    let notice = "Sign-in blocked, from Croffle: ask the user.";
    let text = Stop::NeedsUser(notice).answer(None).expect("answer");
    assert_eq!(
        serde_json::from_str::<Value>(&text).expect("JSON"),
        json!({"status":"needs_user", "next":notice})
    );
}
