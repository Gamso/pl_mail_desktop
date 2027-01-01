use serde_json::{Value, json};

use crate::i18n::{Lang, fill, tr};
use crate::scopes::Extensions;

pub(crate) const MAIL_USING: [&str; 2] = ["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail"];
const MAIL_CAP: &str = "urn:ietf:params:jmap:mail";

/// How many accounts one request asks about. Each takes two calls, and RFC 8620 suggests servers
/// accept at least 16 calls in a request.
const ACCOUNTS_PER_REQUEST: usize = 8;

/// Why a request to the API failed.
pub(crate) enum CallError {
    /// The server cannot be reached or refuses the app password: asking about another account
    /// would fail the same way.
    Everywhere(String),
    /// The server answered this request with an error: another account may still be fine.
    ThisRequest(String),
}

impl From<String> for CallError {
    fn from(text: String) -> Self {
        CallError::Everywhere(text)
    }
}

impl From<CallError> for String {
    fn from(error: CallError) -> Self {
        match error {
            CallError::Everywhere(text) | CallError::ThisRequest(text) => text,
        }
    }
}

pub struct Client {
    http: reqwest::Client,
    base: String,
    token: String,
    lang: Lang,
    /// The `sessionState` of the last answer: it moves when the accounts change.
    session_state: std::sync::Mutex<Option<String>>,
    /// What the last session read says about notifications.
    extensions: std::sync::Mutex<Extensions>,
}

pub struct Session {
    pub api_url: String,
    pub mail_accounts: Vec<MailAccount>,
    /// Where the server pushes its changes, as a template (RFC 8620 §7.3), when it does.
    pub event_source_url: Option<String>,
}

/// One connected mail account, as the session lists it.
pub struct MailAccount {
    pub id: String,
    /// What the account is called: its address.
    pub name: String,
}

pub struct NewMail {
    /// The JMAP Email id, which is also the number in pl_mail's `/mail/message/{id}` address.
    pub id: String,
    pub account_id: String,
    pub account_name: String,
    pub from: String,
    pub subject: String,
}

/// Where one account stands: the Email state we last saw, its Inbox id and its unread count.
#[derive(Debug)]
pub struct AccountCursor {
    pub account_id: String,
    pub account_name: String,
    pub state: Option<String>,
    pub inbox_id: Option<String>,
    /// Unread messages in the Inbox at the last successful check.
    pub unread: u64,
}

impl AccountCursor {
    pub fn new(account: MailAccount) -> Self {
        Self {
            account_id: account.id,
            account_name: account.name,
            state: None,
            inbox_id: None,
            unread: 0,
        }
    }
}

/// Lines up the accounts a fresh session lists with the cursors we already had: an account we
/// knew keeps its Email state, so mail that arrived while the server could not be reached is
/// still reported; a new account starts from now; an account that is gone is dropped.
pub fn merge_cursors(
    mut old: Vec<AccountCursor>,
    accounts: Vec<MailAccount>,
) -> Vec<AccountCursor> {
    accounts
        .into_iter()
        .map(
            |account| match old.iter().position(|c| c.account_id == account.id) {
                Some(i) => {
                    let mut cur = old.swap_remove(i);
                    cur.account_name = account.name;
                    cur
                }
                None => AccountCursor::new(account),
            },
        )
        .collect()
}

/// Why a request got no answer. reqwest's own message only says that it was not sent; the reason
/// is further down its chain of sources.
#[derive(Debug, PartialEq)]
pub enum Cause {
    /// The server answers, but its certificate is out of date.
    CertificateExpired,
    /// The certificate is self-signed, or signed by an authority Windows does not know.
    CertificateUntrusted,
    /// The certificate was made for another address.
    CertificateWrongName,
    /// Any other reason to refuse the certificate.
    Certificate(String),
    /// The address does not exist, or there is no network to ask.
    UnknownHost,
    Timeout,
    Refused,
    Other(String),
}

impl Cause {
    pub fn of(error: &(dyn std::error::Error + 'static)) -> Self {
        use rustls::CertificateError as Bad;
        use std::io;

        let mut next = Some(error);
        let mut last = String::new();
        while let Some(e) = next {
            last = e.to_string();
            if let Some(rustls::Error::InvalidCertificate(bad)) = e.downcast_ref() {
                return match bad {
                    Bad::Expired | Bad::ExpiredContext { .. } => Cause::CertificateExpired,
                    Bad::UnknownIssuer => Cause::CertificateUntrusted,
                    Bad::NotValidForName | Bad::NotValidForNameContext { .. } => {
                        Cause::CertificateWrongName
                    }
                    other => Cause::Certificate(other.to_string()),
                };
            }
            if let Some(e) = e.downcast_ref::<reqwest::Error>()
                && e.is_timeout()
            {
                return Cause::Timeout;
            }
            // hyper keeps the type to itself; its message is all there is to go by.
            if last.starts_with("dns error") {
                return Cause::UnknownHost;
            }
            let io = e.downcast_ref::<io::Error>();
            match io.map(io::Error::kind) {
                Some(io::ErrorKind::ConnectionRefused) => return Cause::Refused,
                Some(io::ErrorKind::TimedOut) => return Cause::Timeout,
                _ => {}
            }
            // An io::Error steps over the error it wraps when asked for its source.
            next = match io.and_then(io::Error::get_ref) {
                Some(inner) => Some(inner),
                None => e.source(),
            };
        }
        Cause::Other(last)
    }

    pub fn is_certificate(&self) -> bool {
        matches!(
            self,
            Cause::CertificateExpired
                | Cause::CertificateUntrusted
                | Cause::CertificateWrongName
                | Cause::Certificate(_)
        )
    }

    /// What to tell the user.
    pub fn text(&self, lang: Lang) -> String {
        let key = match self {
            Cause::CertificateExpired => "err.cert_expired",
            Cause::CertificateUntrusted => "err.cert_untrusted",
            Cause::CertificateWrongName => "err.cert_name",
            Cause::Certificate(why) => return fill(tr(lang, "err.cert"), &[("e", why)]),
            Cause::UnknownHost => "err.dns",
            Cause::Timeout => "err.timeout",
            Cause::Refused => "err.refused",
            Cause::Other(why) => return why.clone(),
        };
        tr(lang, key).to_string()
    }
}

/// Is this error the server refusing the app password?
pub fn is_unauthorized(lang: Lang, error: &str) -> bool {
    error == tr(lang, "err.unauthorized")
}

/// `Email/get` asks for at most this many messages at once (servers cap `maxObjectsInGet`).
pub(crate) const GET_CHUNK: usize = 50;

/// The answer to the call with this id, out of a JMAP response.
fn answer<'a>(resp: &'a [Value], call_id: &str) -> Option<&'a Value> {
    resp.iter().find(|r| r[2] == call_id)
}

/// The ids of an account's two calls within its group's request.
fn call_ids(index: usize) -> (String, String) {
    (format!("c{index}"), format!("u{index}"))
}

fn changes_call(account_id: &str, since: &str, call_id: &str) -> Value {
    json!(["Email/changes", { "accountId": account_id, "sinceState": since, "maxChanges": 50 }, call_id])
}

/// What a check asks about one account: its changes, and its Inbox's unread count. Nothing for an
/// account whose state is not known yet.
fn changes_calls((index, cur): (usize, &AccountCursor)) -> Vec<Value> {
    let Some(since) = cur.state.as_deref() else {
        return vec![];
    };
    let (changes_id, unread_id) = call_ids(index);
    let mut calls = vec![changes_call(&cur.account_id, since, &changes_id)];
    if let Some(inbox) = cur.inbox_id.as_deref() {
        calls.push(json!(["Mailbox/get", {
            "accountId": cur.account_id,
            "ids": [inbox],
            "properties": ["unreadEmails"]
        }, unread_id]));
    }
    calls
}

impl Client {
    pub fn new(
        base: &str,
        token: &str,
        accept_invalid_certs: bool,
        lang: Lang,
    ) -> Result<Self, String> {
        let http = reqwest::Client::builder()
            .danger_accept_invalid_certs(accept_invalid_certs)
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            http,
            base: base.trim_end_matches('/').to_string(),
            token: token.to_string(),
            lang,
            session_state: std::sync::Mutex::default(),
            extensions: std::sync::Mutex::default(),
        })
    }

    pub async fn session(&self) -> Result<Session, String> {
        let url = format!("{}/.well-known/jmap", self.base);
        let res = self
            .http
            .get(&url)
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| {
                let cause = Cause::of(&e);
                let text = cause.text(self.lang);
                if cause.is_certificate() {
                    return text;
                }
                fill(
                    tr(self.lang, "err.unreachable"),
                    &[("base", &self.base), ("e", &text)],
                )
            })?;
        match res.status().as_u16() {
            200 => {}
            401 | 403 => return Err(tr(self.lang, "err.unauthorized").to_string()),
            code => {
                return Err(fill(
                    tr(self.lang, "err.http"),
                    &[("code", &code.to_string())],
                ));
            }
        }
        let body: Value = res
            .json()
            .await
            .map_err(|_| tr(self.lang, "err.not_jmap").to_string())?;
        let api_url = body["apiUrl"]
            .as_str()
            .ok_or_else(|| tr(self.lang, "err.no_api_url").to_string())?
            .to_string();
        let mail_accounts = body["accounts"]
            .as_object()
            .map(|accounts| {
                accounts
                    .iter()
                    .filter(|(_, a)| a["accountCapabilities"].get(MAIL_CAP).is_some())
                    .map(|(id, a)| MailAccount {
                        id: id.clone(),
                        name: a["name"].as_str().unwrap_or(id).to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        *self.extensions.lock().unwrap() = Extensions::read(&body);
        Ok(Session {
            api_url,
            mail_accounts,
            event_source_url: body["eventSourceUrl"]
                .as_str()
                .filter(|u| !u.is_empty())
                .map(String::from),
        })
    }

    async fn call(&self, api_url: &str, calls: Vec<Value>) -> Result<Vec<Value>, CallError> {
        self.call_using(api_url, &MAIL_USING, calls).await
    }

    pub(crate) async fn call_using(
        &self,
        api_url: &str,
        using: &[&str],
        calls: Vec<Value>,
    ) -> Result<Vec<Value>, CallError> {
        let res = self
            .http
            .post(api_url)
            .bearer_auth(&self.token)
            .json(&json!({ "using": using, "methodCalls": calls }))
            .send()
            .await
            .map_err(|e| {
                let cause = Cause::of(&e);
                let text = cause.text(self.lang);
                if cause.is_certificate() {
                    return text;
                }
                fill(tr(self.lang, "err.unreachable_short"), &[("e", &text)])
            })?;
        if res.status().as_u16() == 401 {
            return Err(CallError::Everywhere(
                tr(self.lang, "err.unauthorized").to_string(),
            ));
        }
        if !res.status().is_success() {
            return Err(CallError::ThisRequest(fill(
                tr(self.lang, "err.jmap"),
                &[("code", &res.status().as_u16().to_string())],
            )));
        }
        let body: Value = res.json().await.map_err(|e| e.to_string())?;
        if let Some(state) = body["sessionState"].as_str() {
            *self.session_state.lock().unwrap() = Some(state.to_string());
        }
        Ok(body["methodResponses"]
            .as_array()
            .cloned()
            .unwrap_or_default())
    }

    pub(crate) fn extensions(&self) -> Extensions {
        self.extensions.lock().unwrap().clone()
    }

    /// The `sessionState` the server gave with its last answer, if any. When it is not the one
    /// seen before, the session has to be read again: an account was added or removed.
    pub fn session_state(&self) -> Option<String> {
        self.session_state.lock().unwrap().clone()
    }

    /// Checks every account and adds the new mail to `found`. An account the server cannot answer
    /// about does not keep the others from being checked; the first error is handed back.
    pub async fn check_all(
        &self,
        api_url: &str,
        cursors: &mut [AccountCursor],
        found: &mut Vec<NewMail>,
    ) -> Result<(), String> {
        let mut first_error = None;
        for group in cursors.chunks_mut(ACCOUNTS_PER_REQUEST) {
            // One request for the whole group. When the server answers it with an error, which
            // account is to blame is not known: ask about each one on its own.
            let calls: Vec<Value> = group.iter().enumerate().flat_map(changes_calls).collect();
            let answers = if calls.is_empty() || group.len() == 1 {
                None
            } else {
                match self.call(api_url, calls).await {
                    Ok(answers) => Some(answers),
                    Err(CallError::ThisRequest(_)) => None,
                    Err(e) => return Err(e.into()),
                }
            };
            for (i, cur) in group.iter_mut().enumerate() {
                match self.check_one(api_url, i, cur, answers.as_deref()).await {
                    Ok(mails) => found.extend(mails),
                    Err(CallError::ThisRequest(e)) => {
                        first_error.get_or_insert(e);
                    }
                    Err(e) => return Err(e.into()),
                }
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    /// Records the current Email state and the Inbox id without reporting anything:
    /// mail that was already there before we started is not news.
    async fn init(&self, api_url: &str, cur: &mut AccountCursor) -> Result<(), CallError> {
        let id = cur.account_id.as_str();
        let resp = self
            .call(
                api_url,
                vec![
                    json!(["Email/get", { "accountId": id, "ids": [] }, "e"]),
                    json!(["Mailbox/get", { "accountId": id, "properties": ["role", "unreadEmails"] }, "m"]),
                ],
            )
            .await?;
        let inbox = answer(&resp, "m")
            .and_then(|r| r[1]["list"].as_array())
            .and_then(|l| l.iter().find(|m| m["role"] == "inbox"));
        // Without the Inbox there is no telling what is worth a notification, nor what to count:
        // no state is kept, so the next check starts over from here.
        cur.state = inbox
            .and(answer(&resp, "e"))
            .and_then(|r| r[1]["state"].as_str())
            .map(String::from);
        cur.inbox_id = inbox.and_then(|m| m["id"].as_str()).map(String::from);
        cur.unread = inbox.and_then(|m| m["unreadEmails"].as_u64()).unwrap_or(0);
        Ok(())
    }

    /// Unread mail that landed in one account's Inbox since the last call.
    #[cfg(test)]
    pub async fn new_mail(
        &self,
        api_url: &str,
        cur: &mut AccountCursor,
    ) -> Result<Vec<NewMail>, String> {
        Ok(self.check_one(api_url, 0, cur, None).await?)
    }

    /// Unread mail worth a notification that came in since the last call. The Inbox's unread count is
    /// read in the same request and kept in the cursor; when the request fails, the cursor keeps
    /// the count and the state it had. `answers` holds what the group's request already brought
    /// back about this account, the `index`th of its group.
    async fn check_one(
        &self,
        api_url: &str,
        index: usize,
        cur: &mut AccountCursor,
        answers: Option<&[Value]>,
    ) -> Result<Vec<NewMail>, CallError> {
        let Some(mut since) = cur.state.clone() else {
            self.init(api_url, cur).await?;
            return Ok(vec![]);
        };
        let id = cur.account_id.clone();
        let (changes_id, unread_id) = call_ids(index);
        let mut created: Vec<String> = vec![];
        let mut first = true;
        loop {
            let fetched;
            let resp = match answers.filter(|_| first) {
                Some(known) => known,
                None => {
                    let calls = if first {
                        changes_calls((index, &*cur))
                    } else {
                        vec![changes_call(&id, &since, &changes_id)]
                    };
                    fetched = self.call(api_url, calls).await?;
                    &fetched
                }
            };
            if let Some(unread) = answer(resp, &unread_id)
                .filter(|r| r[0] == "Mailbox/get")
                .and_then(|r| r[1]["list"][0]["unreadEmails"].as_u64())
            {
                cur.unread = unread;
            }
            first = false;
            let Some(r) = answer(resp, &changes_id) else {
                return Ok(vec![]);
            };
            if r[0] == "error" {
                // The server cannot replay that far back; start over from now.
                self.init(api_url, cur).await?;
                return Ok(vec![]);
            }
            created.extend(
                r[1]["created"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str().map(String::from)),
            );
            // A state that does not move would ask the same question forever.
            let Some(next) = r[1]["newState"].as_str().filter(|s| *s != since) else {
                break;
            };
            since = next.to_string();
            if r[1]["hasMoreChanges"] != true {
                break;
            }
        }
        if created.is_empty() {
            cur.state = Some(since);
            return Ok(vec![]);
        }

        let mut list: Vec<Value> = vec![];
        for ids in created.chunks(GET_CHUNK) {
            let resp = self
                .call(
                    api_url,
                    vec![json!(["Email/get", {
                        "accountId": id,
                        "ids": ids,
                        "properties": ["from", "subject", "keywords", "mailboxIds", "threadId"]
                    }, "g"])],
                )
                .await?;
            list.extend(
                answer(&resp, "g")
                    .and_then(|r| r[1]["list"].as_array())
                    .cloned()
                    .unwrap_or_default(),
            );
        }
        // Only now: a request that failed above leaves the state where it was, so the same
        // messages are asked about again at the next check instead of being lost.
        cur.state = Some(since);
        list.retain(|m| {
            m["keywords"].get("$seen").is_none() && m["keywords"].get("$draft").is_none()
        });
        let list = self
            .worth_notifying(api_url, &id, cur.inbox_id.as_deref(), list)
            .await;
        let (account_id, account_name) = (cur.account_id.clone(), cur.account_name.clone());
        Ok(list
            .iter()
            .map(|m| {
                let from = &m["from"][0];
                let name = from["name"].as_str().filter(|n| !n.is_empty());
                NewMail {
                    id: m["id"].as_str().unwrap_or_default().to_string(),
                    account_id: account_id.clone(),
                    account_name: account_name.clone(),
                    from: name
                        .or_else(|| from["email"].as_str())
                        .unwrap_or_else(|| tr(self.lang, "toast.unknown_sender"))
                        .to_string(),
                    subject: m["subject"]
                        .as_str()
                        .unwrap_or_else(|| tr(self.lang, "toast.no_subject"))
                        .to_string(),
                }
            })
            .collect())
    }
}

impl Client {
    /// Marks one message as read. A message that is already gone is not an error.
    pub async fn mark_read(
        &self,
        api_url: &str,
        account_id: &str,
        email_id: &str,
    ) -> Result<(), String> {
        let resp = self
            .call(
                api_url,
                vec![json!(["Email/set", {
                    "accountId": account_id,
                    "update": { email_id: { "keywords/$seen": true } }
                }, "r"])],
            )
            .await?;
        set_outcome(&resp, email_id, "updated", "notUpdated")
    }

    /// Moves one message to the Trash: in pl_mail, destroying an Email is a move to the Trash and
    /// never a deletion. A message that is already gone is not an error.
    pub async fn trash(
        &self,
        api_url: &str,
        account_id: &str,
        email_id: &str,
    ) -> Result<(), String> {
        let resp = self
            .call(
                api_url,
                vec![json!(["Email/set", { "accountId": account_id, "destroy": [email_id] }, "d"])],
            )
            .await?;
        set_outcome(&resp, email_id, "destroyed", "notDestroyed")
    }
}

/// Reads the answer to an `Email/set` about one message: done, already gone (fine), or a real error.
fn set_outcome(resp: &[Value], id: &str, done: &str, failed: &str) -> Result<(), String> {
    let Some(r) = resp.first() else {
        return Err("Empty answer from the server.".to_string());
    };
    if r[0] == "error" {
        return Err(r[1]["type"].as_str().unwrap_or("error").to_string());
    }
    let done = match &r[1][done] {
        Value::Object(map) => map.contains_key(id),
        Value::Array(list) => list.iter().any(|v| v.as_str() == Some(id)),
        _ => false,
    };
    if done {
        return Ok(());
    }
    let failure = &r[1][failed][id];
    match failure["type"].as_str() {
        Some("notFound") => Ok(()),
        Some(kind) => Err(match failure["description"].as_str() {
            Some(why) => format!("{kind}: {why}"),
            None => kind.to_string(),
        }),
        None => Err("The server did not confirm the change.".to_string()),
    }
}

/// Is anything answering at this address? Any HTTP reply counts, except the
/// gateway errors a reverse proxy gives when the app behind it is down.
pub async fn probe(base: &str, accept_invalid_certs: bool, lang: Lang) -> Result<(), String> {
    let http = reqwest::Client::builder()
        .danger_accept_invalid_certs(accept_invalid_certs)
        .timeout(std::time::Duration::from_secs(8))
        .build()
        .map_err(|e| e.to_string())?;
    match http.get(base).send().await {
        Ok(r) if (502..=504).contains(&r.status().as_u16()) => Err(fill(
            tr(lang, "err.app_down"),
            &[("code", &r.status().as_u16().to_string())],
        )),
        Ok(_) => Ok(()),
        Err(e) => Err(Cause::of(&e).text(lang)),
    }
}
