use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use serde_json::json;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

use crate::i18n::Lang;
use crate::jmap::{AccountCursor, Cause, Client, MailAccount, merge_cursors, probe};

type Answer = fn(&str, &str, &str, &str) -> (u16, String);

/// A throwaway HTTP server: `answer(method, path, body, origin)` gives (status, JSON body).
pub(crate) async fn serve(answer: Answer) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let origin = base.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let origin = origin.clone();
            tokio::spawn(async move {
                let mut raw = Vec::new();
                let mut chunk = [0u8; 4096];
                let (head_end, length) = loop {
                    let n = socket.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    raw.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&raw).to_string();
                    if let Some(pos) = text.find("\r\n\r\n") {
                        let length = text
                            .lines()
                            .find_map(|l| {
                                l.to_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse().unwrap_or(0))
                            })
                            .unwrap_or(0usize);
                        break (pos + 4, length);
                    }
                };
                while raw.len() < head_end + length {
                    let n = socket.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&chunk[..n]);
                }
                let text = String::from_utf8_lossy(&raw).to_string();
                let mut first = text.lines().next().unwrap_or("").split_whitespace();
                let (method, path) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
                let body = &text[head_end.min(text.len())..];
                let (status, payload) = answer(method, path, body, &origin);
                let reply = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                    payload.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
            });
        }
    });
    base
}

fn healthy(method: &str, path: &str, body: &str, origin: &str) -> (u16, String) {
    if method == "GET" {
        let session = json!({
            "apiUrl": format!("{origin}/jmap/api"),
            "eventSourceUrl": format!("{origin}/jmap/eventsource?types={{types}}&closeafter={{closeafter}}&ping={{ping}}"),
            "accounts": {
                "7": { "name": "me@example.com", "accountCapabilities": { "urn:ietf:params:jmap:mail": {} } },
                "9": { "accountCapabilities": { "urn:ietf:params:jmap:calendars": {} } }
            }
        });
        return (200, session.to_string());
    }
    assert!(path.ends_with("/jmap/api"));
    let call = |name: &str| body.contains(&format!("\"{name}\""));
    let response = if call("Email/changes") {
        let mut answers = vec![
            json!(["Email/changes", { "newState": "s2", "created": ["a", "b", "c"], "hasMoreChanges": false }, "c0"]),
        ];
        // The unread count travels in the same request.
        if call("Mailbox/get") {
            answers.push(
                json!(["Mailbox/get", { "list": [{ "id": "inbox1", "unreadEmails": 4 }] }, "u0"]),
            );
        }
        json!(answers)
    } else if call("Email/get") && body.contains("\"ids\":[]") {
        json!([
            ["Email/get", { "state": "s1", "list": [] }, "e"],
            ["Mailbox/get", { "list": [{ "id": "inbox1", "role": "inbox", "unreadEmails": 3 }, { "id": "box2", "role": null }] }, "m"]
        ])
    } else if call("Email/get") {
        json!([["Email/get", { "list": [
            { "id": "a", "from": [{ "name": "Alice", "email": "alice@example.com" }], "subject": "Hello",
              "preview": "First line", "keywords": {}, "mailboxIds": { "inbox1": true } },
            { "id": "b", "from": [{ "email": "bob@example.com" }], "subject": "Already read",
              "preview": "", "keywords": { "$seen": true }, "mailboxIds": { "inbox1": true } },
            { "id": "c", "from": [{ "email": "carol@example.com" }], "subject": "Filed away",
              "preview": "", "keywords": {}, "mailboxIds": { "box2": true } }
        ] }, "g"]])
    } else if call("Mailbox/get") {
        json!([["Mailbox/get", { "list": [{ "id": "inbox1", "unreadEmails": 4 }] }, "u0"]])
    } else {
        json!([])
    };
    (200, json!({ "methodResponses": response }).to_string())
}

pub(crate) fn client(base: &str) -> Client {
    Client::new(base, "plmail_token", false, Lang::En).unwrap()
}

fn cursor() -> AccountCursor {
    AccountCursor::new(MailAccount {
        id: "7".into(),
        name: "me@example.com".into(),
    })
}

/// A cursor that already went through its first check.
pub(crate) fn known_cursor() -> AccountCursor {
    AccountCursor {
        state: Some("s1".into()),
        inbox_id: Some("inbox1".into()),
        unread: 2,
        ..cursor()
    }
}

#[tokio::test]
async fn session_lists_only_mail_accounts() {
    let base = serve(healthy).await;
    let session = client(&base).session().await.unwrap();
    assert_eq!(session.mail_accounts.len(), 1);
    assert_eq!(session.mail_accounts[0].id, "7");
    // The notification names the account it is about.
    assert_eq!(session.mail_accounts[0].name, "me@example.com");
    assert!(session.api_url.ends_with("/jmap/api"));
    assert!(session.event_source_url.is_some_and(|u| {
        u.ends_with("/jmap/eventsource?types={types}&closeafter={closeafter}&ping={ping}")
    }));
}

#[tokio::test]
async fn only_unread_inbox_mail_is_reported() {
    let base = serve(healthy).await;
    let client = client(&base);
    let session = client.session().await.unwrap();
    let mut cursor = cursor();

    // The first pass only records where we stand.
    assert!(
        client
            .new_mail(&session.api_url, &mut cursor)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(cursor.state.as_deref(), Some("s1"));
    assert_eq!(cursor.inbox_id.as_deref(), Some("inbox1"));
    assert_eq!(cursor.unread, 3);

    let mails = client
        .new_mail(&session.api_url, &mut cursor)
        .await
        .unwrap();
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0].id, "a");
    assert_eq!(mails[0].account_id, "7");
    assert_eq!(mails[0].account_name, "me@example.com");
    assert_eq!(mails[0].from, "Alice");
    assert_eq!(mails[0].subject, "Hello");
    assert_eq!(cursor.state.as_deref(), Some("s2"));
    assert_eq!(cursor.unread, 4);
}

#[tokio::test]
async fn a_revoked_password_is_reported_clearly() {
    let base = serve(|_, _, _, _| (401, "{}".to_string())).await;
    let error = client(&base).session().await.err().unwrap();
    assert!(error.contains("revoked"), "{error}");
}

#[tokio::test]
async fn probe_tells_a_proxy_error_from_a_live_server() {
    let live = serve(|_, _, _, _| (200, "{}".to_string())).await;
    assert!(probe(&live, false, Lang::En).await.is_ok());
    let down = serve(|_, _, _, _| (502, "{}".to_string())).await;
    assert!(probe(&down, false, Lang::En).await.is_err());
    // Nothing listens on port 1, so the connection is refused.
    assert!(probe("http://127.0.0.1:1", false, Lang::En).await.is_err());
}

/// A server that only accepts exactly the requests the notification buttons should send.
fn actions(method: &str, _path: &str, body: &str, origin: &str) -> (u16, String) {
    if method == "GET" {
        return healthy(method, "", body, origin);
    }
    let sent = |text: &str| body.contains(text);
    let result = if sent("\"destroy\":[\"42\"]") && sent("\"accountId\":\"7\"") {
        json!({ "destroyed": ["42"] })
    } else if sent("\"destroy\":[\"gone\"]") {
        json!({ "notDestroyed": { "gone": { "type": "notFound" } } })
    } else if sent("\"keywords/$seen\":true") && sent("\"accountId\":\"7\"") && sent("\"42\"") {
        json!({ "updated": { "42": null } })
    } else if sent("\"gone\"") {
        json!({ "notUpdated": { "gone": { "type": "notFound" } } })
    } else {
        json!({
            "notUpdated": { "42": { "type": "invalidProperties", "description": "unexpected request" } },
            "notDestroyed": { "42": { "type": "forbidden" } }
        })
    };
    (
        200,
        json!({ "methodResponses": [["Email/set", result, "r"]] }).to_string(),
    )
}

#[tokio::test]
async fn mark_read_sets_the_seen_keyword_on_that_message() {
    let base = serve(actions).await;
    let client = client(&base);
    let api = client.session().await.unwrap().api_url;
    client.mark_read(&api, "7", "42").await.unwrap();
    // The same request for another account is not what the server accepts.
    assert!(client.mark_read(&api, "8", "42").await.is_err());
}

#[tokio::test]
async fn trash_destroys_that_message_which_pl_mail_turns_into_a_move_to_the_trash() {
    let base = serve(actions).await;
    let client = client(&base);
    let api = client.session().await.unwrap().api_url;
    client.trash(&api, "7", "42").await.unwrap();
    assert!(client.trash(&api, "8", "42").await.is_err());
}

#[tokio::test]
async fn a_message_that_is_already_gone_is_not_an_error() {
    let base = serve(actions).await;
    let client = client(&base);
    let api = client.session().await.unwrap().api_url;
    client.mark_read(&api, "7", "gone").await.unwrap();
    client.trash(&api, "7", "gone").await.unwrap();
}

#[tokio::test]
async fn a_refusal_from_the_server_is_reported() {
    let base = serve(actions).await;
    let client = client(&base);
    let api = client.session().await.unwrap().api_url;
    let error = client.trash(&api, "9", "42").await.unwrap_err();
    assert!(error.contains("forbidden"), "{error}");
    let error = client.mark_read(&api, "9", "42").await.unwrap_err();
    assert!(error.contains("unexpected request"), "{error}");
}

#[test]
fn a_new_session_keeps_the_state_of_the_accounts_it_knew() {
    let old = vec![
        AccountCursor {
            account_name: "old name".into(),
            ..known_cursor()
        },
        AccountCursor::new(MailAccount {
            id: "8".into(),
            name: "gone@example.com".into(),
        }),
    ];
    let accounts = vec![
        MailAccount {
            id: "9".into(),
            name: "new@example.com".into(),
        },
        MailAccount {
            id: "7".into(),
            name: "me@example.com".into(),
        },
    ];
    let merged = merge_cursors(old, accounts);
    assert_eq!(merged.len(), 2, "the account that is gone is dropped");
    assert_eq!(merged[0].account_id, "9");
    assert_eq!(merged[0].state, None, "a new account starts from now");
    assert_eq!(merged[1].account_id, "7");
    assert_eq!(merged[1].state.as_deref(), Some("s1"));
    assert_eq!(merged[1].unread, 2);
    assert_eq!(merged[1].account_name, "me@example.com");
}

#[tokio::test]
async fn a_state_that_does_not_move_ends_the_changes_loop() {
    // Claims more changes forever, without ever giving a new state.
    let base = serve(|method, path, body, origin| {
        if method == "GET" || !body.contains("Email/changes") {
            return healthy(method, path, body, origin);
        }
        let answer = json!([["Email/changes", { "created": [], "hasMoreChanges": true }, "c0"]]);
        (200, json!({ "methodResponses": answer }).to_string())
    })
    .await;
    let client = client(&base);
    let api = client.session().await.unwrap().api_url;
    let mut cursor = known_cursor();
    let mails = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        client.new_mail(&api, &mut cursor),
    )
    .await
    .expect("the loop ends")
    .unwrap();
    assert!(mails.is_empty());
    assert_eq!(cursor.state.as_deref(), Some("s1"));
}

#[tokio::test]
async fn a_failed_fetch_leaves_the_state_for_the_next_check() {
    let base = serve(|method, path, body, origin| {
        if method == "POST" && body.contains("\"Email/get\"") && !body.contains("\"ids\":[]") {
            return (500, "{}".to_string());
        }
        healthy(method, path, body, origin)
    })
    .await;
    let client = client(&base);
    let api = client.session().await.unwrap().api_url;
    let mut cursor = known_cursor();
    assert!(client.new_mail(&api, &mut cursor).await.is_err());
    assert_eq!(
        cursor.state.as_deref(),
        Some("s1"),
        "the messages are asked about again next time"
    );
}

#[tokio::test]
async fn created_messages_are_fetched_in_chunks() {
    let base = serve(|method, path, body, origin| {
        if method == "GET" {
            return healthy(method, path, body, origin);
        }
        let answer = if body.contains("Email/changes") {
            let created: Vec<String> = (0..120).map(|i| i.to_string()).collect();
            json!([["Email/changes", { "newState": "s2", "created": created, "hasMoreChanges": false }, "c0"]])
        } else {
            let request: serde_json::Value = serde_json::from_str(body).unwrap();
            let ids = request["methodCalls"][0][1]["ids"].as_array().unwrap().len();
            assert!(ids <= 50, "{ids} ids in one Email/get");
            json!([["Email/get", { "list": [] }, "g"]])
        };
        (200, json!({ "methodResponses": answer }).to_string())
    })
    .await;
    let client = client(&base);
    let api = client.session().await.unwrap().api_url;
    let mut cursor = known_cursor();
    client.new_mail(&api, &mut cursor).await.unwrap();
    assert_eq!(cursor.state.as_deref(), Some("s2"));
}

#[test]
fn an_unauthorized_error_is_recognised() {
    let error = crate::i18n::tr(Lang::Fr, "err.unauthorized");
    assert!(crate::jmap::is_unauthorized(Lang::Fr, error));
    assert!(!crate::jmap::is_unauthorized(Lang::Fr, "HTTP 500"));
}

/// The chain reqwest builds: an io::Error around the TLS error.
fn refused_certificate(error: rustls::CertificateError) -> Cause {
    let tls = rustls::Error::InvalidCertificate(error);
    Cause::of(&std::io::Error::other(std::io::Error::other(tls)))
}

#[test]
fn a_refused_certificate_is_told_from_a_server_that_is_down() {
    use rustls::CertificateError as Bad;
    assert_eq!(refused_certificate(Bad::Expired), Cause::CertificateExpired);
    assert_eq!(
        refused_certificate(Bad::UnknownIssuer),
        Cause::CertificateUntrusted
    );
    assert_eq!(
        refused_certificate(Bad::NotValidForName),
        Cause::CertificateWrongName
    );
    let other = refused_certificate(Bad::Revoked);
    assert!(other.is_certificate());
    assert!(!Cause::Refused.is_certificate());
}

#[test]
fn certificate_errors_are_recognised_by_the_settings_page() {
    // src/main.ts looks for this word to open the advanced settings and choose its advice.
    for lang in [Lang::En, Lang::De, Lang::Fr, Lang::Pi] {
        for cause in [
            Cause::CertificateExpired,
            Cause::CertificateUntrusted,
            Cause::CertificateWrongName,
            Cause::Certificate("x".into()),
        ] {
            let text = cause.text(lang).to_lowercase();
            assert!(
                text.contains("certificat") || text.contains("zertifikat"),
                "{text}"
            );
        }
    }
}

#[tokio::test]
async fn the_cause_of_a_failed_request_is_reported() {
    let unknown = probe("http://no-such-host.invalid", false, Lang::En).await;
    assert_eq!(unknown, Err(Cause::UnknownHost.text(Lang::En)));
    // A port that was just freed: nobody is listening.
    let port = TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let closed = format!("http://127.0.0.1:{port}");
    assert_eq!(
        probe(&closed, false, Lang::En).await,
        Err(Cause::Refused.text(Lang::En))
    );
    let error = client(&closed).session().await.err().unwrap();
    assert!(error.ends_with(&Cause::Refused.text(Lang::En)), "{error}");
}

/// A mail account as the session lists it.
fn mail_account() -> serde_json::Value {
    json!({ "name": "me@example.com", "accountCapabilities": { "urn:ietf:params:jmap:mail": {} } })
}

/// Answers a request about any number of accounts, whose Inbox holds `unread` messages and
/// receives message "a" between the states s1 and s2.
fn answer_all(body: &str, unread: u64) -> Vec<serde_json::Value> {
    let request: serde_json::Value = serde_json::from_str(body).unwrap();
    let calls = request["methodCalls"].as_array().unwrap();
    calls
        .iter()
        .map(|call| {
            let args = &call[1];
            let result = match call[0].as_str().unwrap() {
                "Email/changes" if args["sinceState"] == "s1" => {
                    json!({ "newState": "s2", "created": ["a"], "hasMoreChanges": false })
                }
                "Email/changes" => {
                    json!({ "newState": "s2", "created": [], "hasMoreChanges": false })
                }
                "Mailbox/get" => {
                    json!({ "list": [{ "id": "inbox1", "role": "inbox", "unreadEmails": unread }] })
                }
                _ if args["ids"] == json!([]) => json!({ "state": "s1", "list": [] }),
                _ => json!({ "list": [{
                    "id": "a", "subject": "Hello", "keywords": {}, "mailboxIds": { "inbox1": true }
                }] }),
            };
            json!([call[0], result, call[2]])
        })
        .collect()
}

/// Runs `times` checks in a row, as the poller does, and gives back what they found.
async fn check(
    client: &Client,
    cursors: &mut Vec<AccountCursor>,
    times: usize,
) -> (Vec<String>, Result<(), String>) {
    let (mut url, mut need_session, mut found) = (String::new(), true, vec![]);
    let mut last = Ok(());
    for _ in 0..times {
        last =
            crate::check_accounts(client, &mut url, cursors, &mut need_session, &mut found).await;
    }
    (found.into_iter().map(|m| m.account_id).collect(), last)
}

#[tokio::test]
async fn an_account_connected_later_is_watched() {
    static REQUESTS: AtomicUsize = AtomicUsize::new(0);
    let base = serve(|method, _path, body, origin| {
        // The second account is connected once the first check is over.
        let later = REQUESTS.load(SeqCst) >= 1;
        if method == "GET" {
            let mut accounts = json!({ "1": mail_account() });
            if later {
                accounts["2"] = mail_account();
            }
            let session = json!({ "apiUrl": format!("{origin}/jmap/api"), "accounts": accounts });
            return (200, session.to_string());
        }
        REQUESTS.fetch_add(1, SeqCst);
        let state = if later { "two accounts" } else { "one account" };
        let answer = json!({ "sessionState": state, "methodResponses": answer_all(body, 1) });
        (200, answer.to_string())
    })
    .await;
    let mut cursors = vec![];
    let (_, result) = check(&client(&base), &mut cursors, 3).await;
    assert_eq!(result, Ok(()));
    assert_eq!(cursors.len(), 2);
    assert!(cursors.iter().all(|c| c.state.is_some()));
}

#[tokio::test]
async fn an_account_the_server_fails_on_does_not_hide_the_others() {
    let base = serve(|method, _path, body, origin| {
        if method == "GET" {
            let accounts = json!({ "1": mail_account(), "2": mail_account() });
            let session = json!({ "apiUrl": format!("{origin}/jmap/api"), "accounts": accounts });
            return (200, session.to_string());
        }
        if body.contains(r#""accountId":"1""#) {
            return (500, "{}".to_string());
        }
        (
            200,
            json!({ "methodResponses": answer_all(body, 7) }).to_string(),
        )
    })
    .await;
    let mut cursors = vec![];
    let (found, result) = check(&client(&base), &mut cursors, 2).await;
    assert!(
        result.unwrap_err().contains("500"),
        "the error is still reported"
    );
    assert_eq!(found, ["2"]);
    assert_eq!(cursors[1].unread, 7);
}

#[tokio::test]
async fn a_server_that_refuses_the_password_is_not_asked_about_every_account() {
    static REQUESTS: AtomicUsize = AtomicUsize::new(0);
    let base = serve(|method, _path, _body, origin| {
        if method == "GET" {
            let accounts = json!({ "1": mail_account(), "2": mail_account(), "3": mail_account() });
            let session = json!({ "apiUrl": format!("{origin}/jmap/api"), "accounts": accounts });
            return (200, session.to_string());
        }
        REQUESTS.fetch_add(1, SeqCst);
        (401, "{}".to_string())
    })
    .await;
    let (_, result) = check(&client(&base), &mut vec![], 1).await;
    assert!(crate::jmap::is_unauthorized(Lang::En, &result.unwrap_err()));
    assert_eq!(REQUESTS.load(SeqCst), 1);
}

#[tokio::test]
async fn all_accounts_are_asked_about_in_one_request() {
    static REQUESTS: AtomicUsize = AtomicUsize::new(0);
    let base = serve(|_method, _path, body, _origin| {
        REQUESTS.fetch_add(1, SeqCst);
        (
            200,
            json!({ "methodResponses": answer_all(body, 2) }).to_string(),
        )
    })
    .await;
    let mut cursors: Vec<AccountCursor> = (0..10)
        .map(|i| {
            let (id, name) = (i.to_string(), String::new());
            let mut cursor = AccountCursor::new(MailAccount { id, name });
            cursor.state = Some("s2".to_string());
            cursor.inbox_id = Some("inbox1".to_string());
            cursor
        })
        .collect();
    let mut found = vec![];
    let api = format!("{base}/jmap/api");
    client(&base)
        .check_all(&api, &mut cursors, &mut found)
        .await
        .unwrap();
    assert!(found.is_empty());
    assert!(cursors.iter().all(|c| c.unread == 2));
    // Ten accounts, eight to a request.
    assert_eq!(REQUESTS.load(SeqCst), 2);
}

#[tokio::test]
async fn an_inbox_that_could_not_be_read_is_looked_up_again() {
    static LOOKUPS: AtomicUsize = AtomicUsize::new(0);
    let base = serve(|method, path, body, origin| {
        if body.contains("\"ids\":[]") && LOOKUPS.fetch_add(1, SeqCst) == 0 {
            let answer = json!([
                ["Email/get", { "state": "s1", "list": [] }, "e"],
                ["error", { "type": "serverFail" }, "m"]
            ]);
            return (200, json!({ "methodResponses": answer }).to_string());
        }
        healthy(method, path, body, origin)
    })
    .await;
    let client = client(&base);
    let api = client.session().await.unwrap().api_url;
    let mut cursor = cursor();
    for _ in 0..2 {
        assert!(client.new_mail(&api, &mut cursor).await.unwrap().is_empty());
    }
    let mails = client.new_mail(&api, &mut cursor).await.unwrap();
    let subjects: Vec<&str> = mails.iter().map(|m| m.subject.as_str()).collect();
    assert_eq!(subjects, ["Hello"], "the Inbox only, not every folder");
    assert_eq!(cursor.unread, 4);
}
