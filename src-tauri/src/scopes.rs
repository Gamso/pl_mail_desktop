//! Which new mail is worth a notification, as chosen in pl_mail (*Settings → Notifications*).
//!
//! The choices are pl_mail's own JMAP extension (`urn:plmail:params:jmap:notifications`): a list of
//! switches that are on, each named after an inbox tab or a label. A client is given the list and
//! applies it itself, with the rule the server uses for browsers (its `NotifyScopes` class). On a
//! server without the extension, all the mail of the Inbox counts.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use crate::jmap::{CallError, Client, GET_CHUNK, MAIL_USING};

const NOTIFICATIONS: &str = "urn:plmail:params:jmap:notifications";
const INBOX_TABS: &str = "urn:plmail:params:jmap:inboxtabs";
const APPEARANCE: &str = "urn:plmail:params:jmap:appearance";
const ACCOUNT: &str = "urn:plmail:params:jmap:account";
const PRIMARY: &str = "category:primary";
/// The tabs pl_mail comes with. Any other tab is one of the user's own.
const BUILT_IN_TABS: [&str; 5] = ["primary", "social", "promotions", "updates", "forums"];

/// What the session says about notifications.
#[derive(Clone, Default)]
pub struct Extensions {
    /// The capabilities a request about the choices has to name; empty when the server has none
    /// to give. Naming one the server does not know gets the whole request refused.
    using: Vec<&'static str>,
    /// The accounts hidden in pl_mail: their mail keeps coming in, quietly.
    hidden: HashSet<String>,
}

impl Extensions {
    pub fn read(session: &Value) -> Self {
        let known = |cap: &&str| session["capabilities"].get(*cap).is_some();
        if !known(&NOTIFICATIONS) {
            return Self::default();
        }
        let extra = [NOTIFICATIONS, INBOX_TABS, APPEARANCE];
        Self {
            using: MAIL_USING
                .into_iter()
                .chain(extra.into_iter().filter(known))
                .collect(),
            hidden: session["accounts"]
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(_, a)| a["accountCapabilities"][ACCOUNT]["hidden"] == true)
                .map(|(id, _)| id.clone())
                .collect(),
        }
    }
}

/// The user's choices and what is needed to apply them to a few messages.
struct Choices {
    on: HashSet<String>,
    /// Is the Inbox split into tabs?
    tabs: bool,
    /// The tab of each conversation.
    tab_of: HashMap<String, String>,
    /// The role and the label id of each mailbox.
    mailboxes: HashMap<String, (Option<String>, String)>,
}

impl Choices {
    /// Reads the answers to the request `worth_notifying` makes. `None` when the choices are
    /// missing from it.
    fn read(answers: &[Value]) -> Option<Self> {
        let list = |name: &str| {
            answers
                .iter()
                .filter(|a| a[0] == name)
                .filter_map(|a| a[1]["list"].as_array())
                .flatten()
                .collect::<Vec<_>>()
        };
        let text = |v: &Value| v.as_str().map(String::from);
        let settings = list("NotificationSettings/get");
        let on = settings.first()?["scopes"].as_array()?;
        Some(Self {
            on: on.iter().filter_map(text).collect(),
            // pl_mail's own default, also for a server that does not tell.
            tabs: !list("Appearance/get")
                .iter()
                .any(|a| a["inboxTabs"] == false),
            tab_of: list("Thread/get")
                .into_iter()
                .filter_map(|t| Some((text(&t["id"])?, text(&t["inboxTab"])?)))
                .collect(),
            mailboxes: list("Mailbox/get")
                .into_iter()
                .filter_map(|m| {
                    let label = text(&m["labelId"]).unwrap_or_default();
                    Some((text(&m["id"])?, (text(&m["role"]), label)))
                })
                .collect(),
        })
    }

    /// Is one of the switches this message falls under on?
    fn want(&self, message: &Value) -> bool {
        let labels: Vec<_> = mailbox_ids(message)
            .filter_map(|id| self.mailboxes.get(id))
            .map(|(role, label)| (role.as_deref(), label))
            .collect();
        // What the user wrote is never news, whatever label its conversation carries.
        if labels
            .iter()
            .any(|(role, _)| matches!(role, Some("sent" | "drafts")))
        {
            return false;
        }
        labels.iter().any(|(role, label)| match role {
            // A label switch counts in the Inbox or out of it: that is what it is for.
            None => self.on.contains(&format!("label:{label}")),
            Some("inbox") if self.tabs => self.on.contains(&self.tab_scope(message)),
            Some("inbox") => {
                self.on.contains(PRIMARY) || self.on.contains(&format!("label:{label}"))
            }
            _ => false,
        })
    }

    fn tab_scope(&self, message: &Value) -> String {
        let thread = message["threadId"].as_str().unwrap_or_default();
        match self.tab_of.get(thread) {
            None => PRIMARY.to_string(),
            Some(tab) if BUILT_IN_TABS.contains(&tab.as_str()) => format!("category:{tab}"),
            Some(tab) => format!("tab:{tab}"),
        }
    }
}

fn mailbox_ids(message: &Value) -> impl Iterator<Item = &str> {
    message["mailboxIds"]
        .as_object()
        .into_iter()
        .flat_map(|ids| ids.keys().map(String::as_str))
}

impl Client {
    /// Out of an account's new unread messages, those the user wants to hear about. The choices
    /// are read each time, so a change made in pl_mail counts from the next message on.
    pub(crate) async fn worth_notifying(
        &self,
        api_url: &str,
        account_id: &str,
        inbox: Option<&str>,
        mut messages: Vec<Value>,
    ) -> Vec<Value> {
        let extensions = self.extensions();
        if extensions.hidden.contains(account_id) {
            return vec![];
        }
        if !extensions.using.is_empty() && !messages.is_empty() {
            let answers = self
                .choices(api_url, account_id, &messages, &extensions.using)
                .await;
            match answers {
                Ok(Some(choices)) => {
                    messages.retain(|m| choices.want(m));
                    return messages;
                }
                // One notification too many beats a message nobody hears about.
                Ok(None) => log::warn!("the notification choices are missing from the answer"),
                Err(e) => log::warn!(
                    "could not read the notification choices: {}",
                    String::from(e)
                ),
            }
        }
        if let Some(inbox) = inbox {
            messages.retain(|m| m["mailboxIds"].get(inbox).is_some());
        }
        messages
    }

    async fn choices(
        &self,
        api_url: &str,
        account_id: &str,
        messages: &[Value],
        using: &[&str],
    ) -> Result<Option<Choices>, CallError> {
        let unique = |ids: HashSet<&str>| ids.into_iter().map(String::from).collect::<Vec<_>>();
        let threads = unique(
            messages
                .iter()
                .filter_map(|m| m["threadId"].as_str())
                .collect(),
        );
        let mailboxes = unique(messages.iter().flat_map(mailbox_ids).collect());
        let mut calls = vec![
            json!(["NotificationSettings/get", {}, "n"]),
            json!(["Mailbox/get", {
                "accountId": account_id,
                "ids": mailboxes,
                "properties": ["role", "labelId"]
            }, "m"]),
        ];
        if using.contains(&APPEARANCE) {
            calls.push(json!(["Appearance/get", { "properties": ["inboxTabs"] }, "a"]));
        }
        if using.contains(&INBOX_TABS) {
            calls.extend(threads.chunks(GET_CHUNK).map(|ids| {
                json!(["Thread/get", {
                    "accountId": account_id,
                    "ids": ids,
                    "properties": ["inboxTab"]
                }, "t"])
            }));
        }
        let answers = self.call_using(api_url, using, calls).await?;
        Ok(Choices::read(&answers))
    }
}
