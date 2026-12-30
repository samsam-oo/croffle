use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};
use serde_json::{Value, json};

use super::*;
use crate::ai::tools::asking::schema::Quick;
use crate::notifications::Language;
use crate::notifications::content::{Alert, Question};

const FCM: &str = "https://fcm.googleapis.com/fcm/send/example";
const SAFARI: &str = "https://web.push.apple.com/example";
const CONTACT: &str = "mailto:push+alerts@example.com";
const NOW: u64 = 1_800_000_000;

fn subscription(endpoint: &str) -> Subscription {
    // Public example subscription from RFC 8291, section 5.
    serde_json::from_value(json!({
        "endpoint": endpoint,
        "keys": {
            "p256dh": "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
            "auth": "BTBZMqHH6r4Tts7J_aSIgg"
        }
    }))
    .expect("subscription")
}

#[test]
fn exact_subscription_objects_only() {
    for raw in [
        r#"["x",{"p256dh":"y","auth":"z"}]"#,
        r#"{"endpoint":"x","keys":["y","z"]}"#,
        r#"{"endpoint":"x","keys":{"p256dh":"y","auth":"z","extra":0}}"#,
        r#"{"endpoint":"x","keys":{"p256dh":"y","auth":"z"},"extra":0}"#,
        r#"{"endpoint":"x","endpoint":"y","keys":{"p256dh":"y","auth":"z"}}"#,
        r#"{"endpoint":"x","keys":{"p256dh":"y","auth":"z","auth":"x"}}"#,
    ] {
        assert!(serde_json::from_str::<Subscription>(raw).is_err());
    }
}

#[test]
fn only_known_https_push_services_at_registration_and_delivery() {
    let sender = Sender::from_seed(&[1; 32], Some(CONTACT.into())).expect("sender");
    for endpoint in [
        FCM,
        SAFARI,
        "https://jmt17.google.com/fcm/send/example-token:sender_1",
        "https://updates.push.services.mozilla.com/wpush/v2/example",
        "https://wns2-example.notify.windows.com/w/?token=example",
    ] {
        sender.validate(&subscription(endpoint)).expect("allowed");
    }
    for endpoint in [
        "http://fcm.googleapis.com/fcm/send/example",
        "https://fcm.googleapis.com:8443/push",
        "https://jmt17.google.com/fcm/send/",
        "https://jmt17.google.com/fcm/send",
        "https://jmt17.google.com/fcm/other/example",
        "https://jmt17.google.com/fcm/send/example/extra",
        "https://jmt17.google.com/fcm/send/example%2Fextra",
        "https://jmt17.google.com/fcm/send/example?query",
        "https://other.jmt17.google.com/fcm/send/example",
        "https://jmt17.google.com.example.com/fcm/send/example",
        "https://jmt18.google.com/fcm/send/example",
        "https://fcm.googleapis.com/",
        "https://user@fcm.googleapis.com/push",
        "https://@fcm.googleapis.com/push",
        "https://web.push.apple.com/push#fragment",
        "https://updates.push.services.mozilla.com.example.com/push",
        "https://notnotify.windows.com/push",
        "https://example.notify.windows.com.example.com/w/",
        "https://example.com/push",
        "https://127.0.0.1/push",
        "https://[::1]/push",
        "https://localhost/push",
    ] {
        let sub = subscription(endpoint);
        assert_eq!(sender.validate(&sub), Err(Fault::Invalid));
        assert!(matches!(
            sender.request(&sub, b"{}", NOW),
            Err(Fault::Invalid)
        ));
    }
}

#[test]
fn invalid_or_misencoded_keys_never_get_a_push() {
    let sender = Sender::from_seed(&[2; 32], None).expect("sender");
    let mut off_curve = [0; 65];
    off_curve[0] = 4;
    for point in [
        URL_SAFE_NO_PAD.encode(off_curve),
        URL_SAFE_NO_PAD.encode([2; 65]),
        URL_SAFE_NO_PAD.encode([4; 64]),
        URL_SAFE_NO_PAD.encode([4; 66]),
    ] {
        let mut sub = subscription(FCM);
        sub.0.keys.p256dh = point;
        assert_eq!(sub.validate(), Err(Fault::Invalid));
        assert!(matches!(
            sender.request(&sub, b"{}", NOW),
            Err(Fault::Invalid)
        ));
    }
    for auth in [
        URL_SAFE_NO_PAD.encode([0; 16]),
        URL_SAFE_NO_PAD.encode([1; 15]),
        URL_SAFE_NO_PAD.encode([1; 17]),
        "BTBZMqHH6r4Tts7J_aSIgg==".into(),
        "BTBZMqHH6r4Tts7J/aSIgg".into(),
    ] {
        let mut sub = subscription(FCM);
        sub.0.keys.auth = auth;
        assert_eq!(sub.validate(), Err(Fault::Invalid));
        assert!(matches!(
            sender.request(&sub, b"{}", NOW),
            Err(Fault::Invalid)
        ));
    }
}

fn claims(request: &Request, public_key: &str) -> Value {
    let authorization = &request.headers()[header::AUTHORIZATION];
    assert!(authorization.is_sensitive());
    let (jwt, encoded_key) = authorization
        .to_str()
        .expect("header")
        .strip_prefix("vapid t=")
        .expect("VAPID")
        .split_once(", k=")
        .expect("public key");
    assert_eq!(encoded_key, public_key);
    let point = URL_SAFE_NO_PAD.decode(encoded_key).expect("P-256");
    assert_eq!(point.len(), 65);
    assert_eq!(point[0], 4);
    let (message, signature) = jwt.rsplit_once('.').expect("signed JWT");
    let signature = URL_SAFE_NO_PAD.decode(signature).expect("signature");
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, point)
        .verify(message.as_bytes(), &signature)
        .expect("ES256 signature under the subscription key");
    let decode = |part: &str| {
        serde_json::from_slice::<Value>(&URL_SAFE_NO_PAD.decode(part).expect("base64url"))
            .expect("JWT JSON")
    };
    let (header, payload) = message.split_once('.').expect("claims");
    assert_eq!(decode(header), json!({"alg":"ES256", "typ":"JWT"}));
    decode(payload)
}

#[test]
fn restart_preserves_identity_but_every_record_is_fresh_and_hides_the_kind() {
    let sender = Sender::from_seed(&[3; 32], None).expect("sender");
    let restarted = Sender::from_seed(&[3; 32], Some(CONTACT.into())).expect("restart");
    let other = Sender::from_seed(&[4; 32], None).expect("other engine");
    assert_eq!(sender.public_key(), restarted.public_key());
    assert_ne!(sender.public_key(), other.public_key());
    let sub = subscription("https://region.notify.windows.com/w/?token=example");
    let request = |kind: &'static str| {
        // The longest texts must fit, with the longest metadata of each kind.
        let asking = kind == "answer_needed";
        let alert = Alert {
            kind,
            session_id: i64::MAX.to_string(),
            binding: "b".repeat(32),
            title: "𐐀".repeat(96),
            body: "𐐀".repeat(120),
            scheduled: !asking,
            approval: false,
            question: asking.then(|| Question {
                request_id: "c".repeat(32),
                mode: Quick::Boolean,
            }),
        };
        let id = "a".repeat(64);
        let language = if asking { Language::Ko } else { Language::En };
        let payload = crate::notifications::web_payload(&id, &alert, language).expect("payload");
        let decoded: Value = serde_json::from_slice(&payload).expect("Web Push JSON");
        let mut expected = json!({
            "kind":kind, "id":id, "binding":alert.binding, "session_id":alert.session_id,
            "title":alert.title, "body":alert.body
        });
        if asking {
            expected["question"] = json!({"request_id":"c".repeat(32), "mode":"boolean"});
            expected["language"] = json!("ko");
        } else {
            expected["scheduled"] = json!(true);
        }
        assert_eq!(decoded, expected);
        sender.request(&sub, &payload, NOW).expect("request")
    };
    let reply = request("reply_finished");
    let question = request("answer_needed");
    assert_eq!(reply.method(), Method::POST);
    assert_eq!(reply.url().query(), Some("token=example"));
    assert_eq!(reply.headers()["ttl"], "3600");
    assert_eq!(reply.headers()[header::CONTENT_ENCODING], "aes128gcm");
    assert_eq!(
        reply.headers()[header::CONTENT_TYPE],
        "application/octet-stream"
    );
    assert_eq!(
        claims(&reply, sender.public_key()),
        json!({
            "aud":"https://region.notify.windows.com", "exp": NOW + 7200
        })
    );
    let a = reply
        .body()
        .and_then(reqwest::Body::as_bytes)
        .expect("body");
    let b = question
        .body()
        .and_then(reqwest::Body::as_bytes)
        .expect("body");
    assert_eq!(a.len(), b.len());
    assert_ne!(&a[..16], &b[..16]);
    assert_ne!(&a[21..86], &b[21..86]);
    assert_ne!(URL_SAFE_NO_PAD.encode(&a[21..86]), sender.public_key());
    assert!(matches!(
        sender.request(&sub, &[0; crate::notifications::PADDED_BYTES], NOW),
        Err(Fault::Invalid)
    ));
}

#[test]
fn safari_needs_a_contact_and_reuses_only_its_own_jwt_for_an_hour() {
    let safari = subscription(SAFARI);
    let missing = Sender::from_seed(&[5; 32], None).expect("sender");
    assert_eq!(missing.validate(&safari), Err(Fault::Unavailable));
    assert!(matches!(
        missing.request(&safari, b"{}", NOW),
        Err(Fault::Unavailable)
    ));
    let sender = Sender::from_seed(&[5; 32], Some(CONTACT.into())).expect("sender");
    let first = sender.request(&safari, b"{}", NOW).expect("Safari");
    let other = sender.request(&subscription(FCM), b"{}", NOW).expect("FCM");
    let second = sender.request(&safari, b"{}", NOW + 3599).expect("reused");
    let refreshed = sender
        .request(&safari, b"{}", NOW + 3600)
        .expect("refreshed");
    assert_eq!(
        claims(&first, sender.public_key()),
        json!({
            "aud":"https://web.push.apple.com", "sub":CONTACT, "exp": NOW + 7200
        })
    );
    assert_eq!(
        claims(&other, sender.public_key())["aud"],
        "https://fcm.googleapis.com"
    );
    assert_eq!(
        first.headers()[header::AUTHORIZATION],
        second.headers()[header::AUTHORIZATION]
    );
    assert_eq!(claims(&refreshed, sender.public_key())["exp"], NOW + 10_800);
}

#[test]
fn only_an_explicit_public_contact_is_shared() {
    assert_eq!(subject(None), Ok(None));
    assert_eq!(subject(Some("".into())), Ok(None));
    for value in [CONTACT, "https://example.com/contact"] {
        assert_eq!(subject(Some(value.into())), Ok(Some(value.into())));
    }
    for value in [
        "operator@example.com",
        "mailto:",
        "mailto:bad@@example.com",
        "mailto:bad address@example.com",
        "mailto:a@example.com?subject=example",
        "http://example.com",
        "https://localhost",
        "https://user:password@example.com",
        "https://example.com/#secret",
    ] {
        assert_eq!(subject(Some(value.into())), Err(Fault::Invalid));
    }
}
