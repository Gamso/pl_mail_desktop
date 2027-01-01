use tauri::Url;

use crate::mailto::{compose_path, from_args};

/// What the server receives: its `mailto` and `to` parameters, decoded once as it does.
fn sent(link: &str) -> (String, String) {
    let path = compose_path(link).unwrap();
    let url = Url::parse(&format!("http://localhost{path}")).unwrap();
    assert_eq!(url.path(), "/compose/new");
    let get = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
            .unwrap_or_default()
    };
    (get("mailto"), get("to"))
}

#[test]
fn a_plain_address_becomes_the_recipient() {
    let (link, to) = sent("mailto:alice@example.com");
    assert_eq!(link, "mailto:alice%40example%2Ecom");
    // For a server that does not read `mailto` yet.
    assert_eq!(to, "alice@example.com");
}

#[test]
fn the_scheme_is_case_insensitive() {
    assert!(compose_path("MAILTO:alice@example.com").is_some());
    assert!(compose_path("MailTo:alice@example.com").is_some());
}

#[test]
fn the_subject_and_the_body_go_along() {
    let (link, _) = sent("mailto:alice@example.com?Subject=Hello%20there&body=Line%201%0ALine%202");
    assert_eq!(
        link,
        "mailto:alice%40example%2Ecom?subject=Hello%20there&body=Line%201%0ALine%202"
    );
}

#[test]
fn a_plus_sign_stays_a_plus_sign() {
    let (link, to) = sent("mailto:me+a@example.com?cc=bob+news@example.com&subject=C++");
    assert_eq!(
        link,
        "mailto:me%2Ba%40example%2Ecom?cc=bob%2Bnews%40example%2Ecom&subject=C%2B%2B"
    );
    assert_eq!(to, "me+a@example.com");
}

#[test]
fn an_encoded_address_is_decoded() {
    assert_eq!(sent("mailto:bob%40example.com").1, "bob@example.com");
}

#[test]
fn every_recipient_is_kept_in_its_field() {
    let (link, to) = sent("mailto:a@b.com,c@d.com?cc=e@f.com&bcc=g@h.com&to=i@j.com");
    assert_eq!(
        link,
        "mailto:a%40b%2Ecom,c%40d%2Ecom,i%40j%2Ecom?cc=e%40f%2Ecom&bcc=g%40h%2Ecom"
    );
    assert_eq!(to, "a@b.com");
}

#[test]
fn a_link_without_a_valid_address_still_opens_an_empty_composer() {
    assert_eq!(
        compose_path("mailto:not-an-address").as_deref(),
        Some("/compose/new")
    );
    assert_eq!(compose_path("mailto:").as_deref(), Some("/compose/new"));
}

#[test]
fn nothing_but_known_fields_and_addresses_gets_through() {
    let (link, _) = sent("mailto:a@example.com?subject=x&attach=C:/secret&from=evil@example.com");
    assert_eq!(link, "mailto:a%40example%2Ecom?subject=x");
    let path = compose_path("mailto:%3Cscript%3E@example.com").unwrap();
    assert!(!path.contains("script"), "{path}");
    // An encoded separator stays inside its field.
    let (link, _) = sent("mailto:a@example.com?subject=x%26bcc%3Devil@example.com");
    assert!(!link.contains("&bcc="), "{link}");
}

#[test]
fn a_long_body_is_cut_to_an_address_servers_accept() {
    let path = compose_path(&format!("mailto:a@example.com?body={}", "é".repeat(5000))).unwrap();
    assert!(path.len() <= 7000, "{}", path.len());
    assert!(path.len() > 3000, "{}", path.len());
}

#[test]
fn other_schemes_and_junk_are_ignored() {
    assert!(compose_path("https://example.com").is_none());
    assert!(compose_path("--minimized").is_none());
    assert!(compose_path("").is_none());
}

#[test]
fn the_link_is_found_among_launch_arguments() {
    let args = vec![
        "plmail.exe".to_string(),
        "mailto:alice@example.com".to_string(),
    ];
    assert_eq!(from_args(&args), compose_path("mailto:alice@example.com"));
    assert!(from_args(&["plmail.exe".to_string()]).is_none());
}
