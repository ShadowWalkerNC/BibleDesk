//! A local, editable draft. The only destination is fixed by the product.
pub const TO: &str = "shadowwalkernc@muse.ai";
pub const TOPICS: [&str; 4] = ["Issue", "Idea", "Praise", "Question"];

pub fn message(topic: usize, summary: &str, details: &str, share: bool) -> Option<String> {
    let topic = TOPICS.get(topic)?;
    let invalid = |c: char| {
        (c.is_control() && c != '\n')
            || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    if summary.trim().is_empty()
        || summary.contains('\n')
        || summary.encode_utf16().count() > 160
        || details.encode_utf16().count() > 900
        || summary.chars().chain(details.chars()).any(invalid)
    {
        return None;
    }
    let permission = if share { "Yes" } else { "No" };
    let mut body=format!("BibleDesk feedback v1\nSource: Windows\nTopic: {topic}\nRedacted public issue: {permission}\nSummary: {}",summary.trim());
    if !details.trim().is_empty() {
        body.push_str("\n\n");
        body.push_str(details.trim());
    }
    Some(body)
}

pub fn preview(body: &str) -> String {
    format!("To: {TO}\nSubject: BibleDesk feedback\n\n{body}")
}

fn encode(value: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(char::from(b));
        } else {
            write!(&mut out, "%{b:02X}").unwrap();
        }
    }
    out
}
pub fn mailto(body: &str) -> Option<String> {
    let body = body
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n");
    let url = format!(
        "mailto:{TO}?subject=BibleDesk%20feedback&body={}",
        encode(&body)
    );
    (url.len() <= 1800).then_some(url)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_by_default_and_no_header_injection() {
        let body = message(1, " Example ", "Step one", false).unwrap();
        assert_eq!(body,"BibleDesk feedback v1\nSource: Windows\nTopic: Idea\nRedacted public issue: No\nSummary: Example\n\nStep one");
        assert!(message(0, "   ", "", false).is_none());
        assert!(message(0, "Draft\nTopic: Praise", "", true).is_none());
        assert!(message(4, "x", "", false).is_none());
        assert!(message(0, &"a".repeat(161), "", false).is_none());
        assert!(message(0, "x", &"x".repeat(901), false).is_none());
        assert!(message(0, "x", "\u{202e}", false).is_none());
    }
    #[test]
    fn recipient_and_subject_are_fixed() {
        let link = mailto("a&bcc=other@invalid\r\n#? +%é").unwrap();
        assert_eq!(link,"mailto:shadowwalkernc@muse.ai?subject=BibleDesk%20feedback&body=a%26bcc%3Dother%40invalid%0D%0A%23%3F%20%2B%25%C3%A9");
    }
    #[test]
    fn very_long_encoded_drafts_remain_copyable() {
        let body = message(0, "Issue example", &"字".repeat(350), false).unwrap();
        assert!(mailto(&body).is_none());
        assert!(body.ends_with(&"字".repeat(350)));
    }
}
