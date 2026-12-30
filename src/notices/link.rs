//! Optional, explicit website action for an address printed in the message.
//! It is never inferred from the sender, used as an app ID or opened by a
//! click on the generic banner. Ambiguous and truncated text stays plain.
use super::Item;
use std::hash::{DefaultHasher, Hash, Hasher};

pub(super) struct Link<'a> {
    pub id: String,
    pub host: &'a str,
    pub url: &'a str,
}

fn public_host(url: &str) -> Option<&str> {
    if !url.is_ascii()
        || url.len() > 440
        || url.ends_with("...")
        || url.chars().any(|c| {
            c.is_control()
                || c.is_whitespace()
                || matches!(c, '\\' | '"' | '\'' | '<' | '>' | '\x60' | '{' | '}' | '|')
        })
    {
        return None;
    }
    let host = url
        .strip_prefix("https://")?
        .split(['/', '?', '#'])
        .next()?;
    // The full hostname must fit the button. Reject userinfo, addresses,
    // port overrides, encoded hostnames and local or ambiguous names.
    let (_, suffix) = host.rsplit_once('.')?;
    if host.len() > 36
        || suffix.len() < 2
        || !suffix.bytes().all(|c| c.is_ascii_alphabetic())
        || ["local", "internal", "localhost", "lan", "home"]
            .iter()
            .any(|v| suffix.eq_ignore_ascii_case(v))
        || host.split('.').any(|s| {
            s.is_empty()
                || s.starts_with('-')
                || s.ends_with('-')
                || s.to_ascii_lowercase().starts_with("xn--")
                || !s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
    {
        return None;
    }
    Some(host)
}

fn single<'a>(token: u64, title: &'a str, detail: &'a str) -> Option<Link<'a>> {
    let mut links = title
        .split_whitespace()
        .chain(detail.split_whitespace())
        .filter(|s| s.starts_with("https://"));
    let url = links.next()?;
    if links.any(|other| other != url) {
        return None;
    }
    let host = public_host(url)?;
    // An updated message cannot reuse a press which began on an earlier URL.
    let mut bytes = DefaultHasher::new();
    url.hash(&mut bytes);
    Some(Link {
        id: format!("notice:web:{token}:{}", bytes.finish()),
        host,
        url,
    })
}

impl Item {
    pub(super) fn website(&self) -> Option<Link<'_>> {
        if !self.win() {
            return None;
        }
        single(self.token, &self.title, &self.detail)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_single_whole_printed_https_link_has_an_explicit_action() {
        let url = "https://example.org/news?id=15#item";
        let a = single(6, "News", url).unwrap();
        assert_eq!(a.host, "example.org");
        assert_eq!(a.url, url);
        assert!(a.id.starts_with("notice:web:6:"));
        assert!(!a.id.contains("example"));
        assert_ne!(a.id, single(7, "News", url).unwrap().id);
        assert_ne!(
            a.id,
            single(6, "News", "https://example.org/news?id=14")
                .unwrap()
                .id
        );
        assert!(single(6, url, "https://other.example.org/").is_none());
    }
    #[test]
    fn never_guess_a_navigation_target_or_execute_a_custom_protocol() {
        for url in [
            "example.org",
            "http://example.org",
            "file:///C:/test.txt",
            "shell:AppsFolder",
            "https://user@example.org",
            "https://example.org@second.org/",
            "https://example.org:8080",
            "https://example.org/incom…",
            "https://example.org/part...",
            "https://example.org\\path",
            "https://localhost/",
            "https://device.local/",
            "https://127.0.0.1/test",
            "https://.org",
            "https://example..org",
            "https://host%2eexample.org",
            "https://xn--xample-9ua.org/",
            "https://example.org/\"other\"",
        ] {
            assert!(single(42, "Visit", url).is_none());
        }
    }
}
