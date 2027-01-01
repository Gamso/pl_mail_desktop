//! `mailto:` links: turns one into the pl_mail address that opens a composer.
//!
//! pl_mail's `/compose/new` is sent to the mailbox, which opens the composer in its dock, so a
//! plain navigation is enough. It reads the whole link from `mailto`: recipients, subject and
//! body. `to` is for the servers that do not know `mailto` yet, and ignored by the others.

use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

const SUBJECT_MAX: usize = 255;
const BODY_MAX: usize = 1500;
/// Longest address we ask for: web servers commonly refuse a request line over 8 KB, and a link
/// is encoded twice on its way there.
const PATH_MAX: usize = 7000;

/// The first argument of a launch that is a `mailto:` link, if any.
pub fn from_args(args: &[String]) -> Option<String> {
    args.iter().find_map(|a| compose_path(a))
}

/// `/compose/new?mailto=…` for a `mailto:` link, or `None` when it is not a usable one.
pub fn compose_path(link: &str) -> Option<String> {
    let link = link.trim();
    // The scheme is case-insensitive: `MAILTO:` is valid.
    if !link.get(..7)?.eq_ignore_ascii_case("mailto:") {
        return None;
    }
    let (path, query) = link[7..].split_once('?').unwrap_or((&link[7..], ""));

    // Recipients sit in the path, percent-encoded and comma-separated; `?to=` adds more.
    let mut to = addresses(path);
    let (mut cc, mut bcc, mut subject, mut body) = (vec![], vec![], String::new(), String::new());
    for field in query.split('&') {
        let (name, value) = field.split_once('=').unwrap_or((field, ""));
        match decode(name).to_ascii_lowercase().as_str() {
            "to" => to.extend(addresses(value)),
            "cc" => cc.extend(addresses(value)),
            "bcc" => bcc.extend(addresses(value)),
            "subject" => subject = decode(value).chars().take(SUBJECT_MAX).collect(),
            "body" => body = decode(value).chars().take(BODY_MAX).collect(),
            _ => {}
        }
    }
    if [&to, &cc, &bcc].iter().all(|list| list.is_empty()) && subject.is_empty() && body.is_empty()
    {
        return Some("/compose/new".to_string());
    }
    loop {
        let path = build(&to, &cc, &bcc, &subject, &body);
        if path.len() <= PATH_MAX || body.is_empty() {
            return Some(path);
        }
        // Too long once encoded: a shorter body beats a composer that does not open.
        body = body.chars().take(body.chars().count() * 3 / 4).collect();
    }
}

/// The link written again from what was understood of it, and nothing else.
fn build(to: &[String], cc: &[String], bcc: &[String], subject: &str, body: &str) -> String {
    let encode = |text: &str| utf8_percent_encode(text, NON_ALPHANUMERIC).to_string();
    let list = |all: &[String]| all.iter().map(|a| encode(a)).collect::<Vec<_>>().join(",");
    let fields: Vec<String> = [
        ("cc", list(cc)),
        ("bcc", list(bcc)),
        ("subject", encode(subject)),
        ("body", encode(body)),
    ]
    .into_iter()
    .filter(|(_, value)| !value.is_empty())
    .map(|(name, value)| format!("{name}={value}"))
    .collect();
    let mut link = format!("mailto:{}", list(to));
    if !fields.is_empty() {
        link = format!("{link}?{}", fields.join("&"));
    }
    let first = to
        .first()
        .map(|a| format!("&to={}", encode(a)))
        .unwrap_or_default();
    format!("/compose/new?mailto={}{first}", encode(&link))
}

/// Percent-decoding only: in a `mailto:` link a `+` is a plus sign, not a space (RFC 6068).
fn decode(text: &str) -> String {
    percent_decode_str(text).decode_utf8_lossy().into_owned()
}

/// The usable addresses of a comma-separated list. An encoded comma belongs to an address, so the
/// list is cut before it is decoded.
fn addresses(list: &str) -> Vec<String> {
    list.split(',')
        .map(|a| decode(a).trim().to_string())
        .filter(|a| looks_like_address(a))
        .collect()
}

/// Not full validation (the server does that): just enough to keep a link from putting anything
/// but an address into the URL we build.
fn looks_like_address(text: &str) -> bool {
    let Some((local, domain)) = text.rsplit_once('@') else {
        return false;
    };
    !local.is_empty()
        && text.len() <= 254
        && domain.contains('.')
        && domain
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '.')
        && !local
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"' | '\\'))
}
