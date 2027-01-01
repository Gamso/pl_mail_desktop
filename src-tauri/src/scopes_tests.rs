use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use serde_json::{Value, json};

use crate::jmap::AccountCursor;
use crate::jmap_tests::{client, known_cursor, serve};

/// A pl_mail session with the notification choices, whose account 7 is hidden or not.
fn session(origin: &str, hidden: bool) -> (u16, String) {
    let account = json!({
        "urn:ietf:params:jmap:mail": {},
        "urn:plmail:params:jmap:account": { "hidden": hidden }
    });
    let session = json!({
        "apiUrl": format!("{origin}/jmap/api"),
        "capabilities": {
            "urn:plmail:params:jmap:notifications": {},
            "urn:plmail:params:jmap:inboxtabs": {},
            "urn:plmail:params:jmap:appearance": {}
        },
        "accounts": { "7": { "name": "me@example.com", "accountCapabilities": account } }
    });
    (200, session.to_string())
}

/// Six new messages, named after where they are. Mailboxes: 1 the Inbox, 2 a label, 3 Sent,
/// 4 the Archive.
fn answers(body: &str, scopes: &Value, tabs: bool) -> (u16, String) {
    let request: Value = serde_json::from_str(body).unwrap();
    let mail = |id: &str, boxes: &[&str]| {
        let boxes: serde_json::Map<_, _> =
            boxes.iter().map(|b| (b.to_string(), json!(true))).collect();
        json!({ "id": id, "threadId": format!("t-{id}"), "subject": id, "keywords": {}, "mailboxIds": boxes })
    };
    let responses: Vec<Value> = request["methodCalls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|call| {
            let result = match call[0].as_str().unwrap() {
                "Email/changes" => {
                    json!({ "newState": "s2", "created": ["x"], "hasMoreChanges": false })
                }
                "Email/get" => json!({ "list": [
                    mail("primary", &["1"]),
                    mail("promotions", &["1"]),
                    mail("own tab", &["1"]),
                    mail("label", &["2"]),
                    mail("sent", &["2", "3"]),
                    mail("archive", &["4"]),
                ] }),
                "NotificationSettings/get" => {
                    assert!(request["using"].to_string().contains("notifications"));
                    assert!(
                        call[1].get("accountId").is_none(),
                        "the server refuses one here"
                    );
                    json!({ "list": [{ "id": "singleton", "scopes": scopes }] })
                }
                "Appearance/get" => json!({ "list": [{ "id": "singleton", "inboxTabs": tabs }] }),
                "Thread/get" => json!({ "list": [
                    { "id": "t-primary", "inboxTab": null },
                    { "id": "t-promotions", "inboxTab": "promotions" },
                    { "id": "t-own tab", "inboxTab": "c12" },
                ] }),
                _ => json!({ "list": [
                    { "id": "1", "role": "inbox", "labelId": "101" },
                    { "id": "2", "role": null, "labelId": "102" },
                    { "id": "3", "role": "sent", "labelId": "103" },
                    { "id": "4", "role": "archive", "labelId": "104" },
                ] }),
            };
            json!([call[0], result, call[2]])
        })
        .collect();
    (200, json!({ "methodResponses": responses }).to_string())
}

/// The subjects one check reports.
async fn reported(base: &str) -> Vec<String> {
    let client = client(base);
    let api = client.session().await.unwrap().api_url;
    let mut cursor = AccountCursor {
        inbox_id: Some("1".into()),
        ..known_cursor()
    };
    let mails = client.new_mail(&api, &mut cursor).await.unwrap();
    mails.into_iter().map(|m| m.subject).collect()
}

#[tokio::test]
async fn by_default_only_the_primary_tab_notifies() {
    let base = serve(|method, _, body, origin| match method {
        "GET" => session(origin, false),
        _ => answers(body, &json!(["category:primary"]), true),
    })
    .await;
    assert_eq!(reported(&base).await, ["primary"]);
}

#[tokio::test]
async fn each_switch_lets_its_own_mail_through() {
    let base = serve(|method, _, body, origin| match method {
        "GET" => session(origin, false),
        _ => answers(
            body,
            &json!(["category:promotions", "tab:c12", "label:102", "label:104"]),
            true,
        ),
    })
    .await;
    // Neither what the user sent, labelled or not, nor what was archived.
    assert_eq!(reported(&base).await, ["promotions", "own tab", "label"]);
}

#[tokio::test]
async fn without_tabs_the_whole_inbox_counts() {
    let base = serve(|method, _, body, origin| match method {
        "GET" => session(origin, false),
        _ => answers(body, &json!(["category:primary"]), false),
    })
    .await;
    assert_eq!(reported(&base).await, ["primary", "promotions", "own tab"]);
}

#[tokio::test]
async fn every_switch_off_means_silence() {
    let base = serve(|method, _, body, origin| match method {
        "GET" => session(origin, false),
        _ => answers(body, &json!([]), true),
    })
    .await;
    assert!(reported(&base).await.is_empty());
}

#[tokio::test]
async fn a_hidden_account_stays_quiet() {
    let base = serve(|method, _, body, origin| match method {
        "GET" => session(origin, true),
        _ => answers(body, &json!(["category:primary"]), true),
    })
    .await;
    assert!(reported(&base).await.is_empty());
}

#[tokio::test]
async fn the_whole_inbox_counts_when_the_choices_cannot_be_read() {
    static FAILED: AtomicUsize = AtomicUsize::new(0);
    let base = serve(|method, _, body, origin| match method {
        "GET" => session(origin, false),
        _ if body.contains("NotificationSettings/get") => {
            FAILED.fetch_add(1, SeqCst);
            (500, "{}".to_string())
        }
        _ => answers(body, &json!([]), true),
    })
    .await;
    assert_eq!(reported(&base).await, ["primary", "promotions", "own tab"]);
    assert_eq!(FAILED.load(SeqCst), 1);
}
