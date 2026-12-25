//! Conservative body-link affordance. This is not a citation verifier, URL
//! generalizer, web preview, or server API. Unsupported text stays unchanged.
use eframe::egui;

const MAX_BODY_BYTES: usize = 65_536;
const MAX_LINK_BYTES: usize = 2048;
const MAX_LINKS: usize = 8;

fn public_web_token(token: &str) -> bool {
    if token.len() > MAX_LINK_BYTES || !token.is_ascii() || token.bytes().any(|b| b.is_ascii_control()) {
        return false;
    }
    let Some(rest) = token.strip_prefix("https://").or_else(|| token.strip_prefix("http://")) else {
        return false;
    };
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, tail) = rest.split_at(host_end);
    // Explicit conservative subset: ordinary ASCII DNS hostname, no userinfo,
    // IP literals, custom port, escaped host, Unicode/IDN or local names.
    let mut labels = host.split('.').peekable();
    let mut count = 0;
    if host.len() > 253 { return false; }
    while let Some(label) = labels.next() {
        count += 1;
        if label.is_empty() || label.len() > 63 || label.starts_with('-') || label.ends_with('-')
            || label.to_ascii_lowercase().starts_with("xn--")
            || !label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return false;
        }
        if labels.peek().is_none() && (label.len() < 2 || !label.bytes().all(|b| b.is_ascii_alphabetic())
            || ["local", "localhost", "internal", "test", "invalid", "onion"].iter().any(|s|label.eq_ignore_ascii_case(s))) {
            return false;
        }
    }
    if count < 2 { return false; }
    // No ambiguous punctuation wrappers, mixed schemes, escapes or userinfo.
    // Keep only a simple explicit URI path/query/fragment, without rewriting it.
    let bytes = tail.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'%' {
            if i + 2 >= bytes.len() || !bytes[i+1].is_ascii_hexdigit() || !bytes[i+2].is_ascii_hexdigit() {return false;}
            let decoded = u8::from_str_radix(&tail[i+1..i+3],16).unwrap_or(0);
            if decoded <= 0x20 || decoded >= 0x7f || matches!(decoded,b'\\'|b'@'|b'%'|b'/'|b':'|b'<'|b'>'|b'"'|b'\'') {return false;}
            i += 3;
        } else {
            if !(b.is_ascii_alphanumeric() || b"-._~:/?#&=+!$*,;".contains(&b)) {return false;}
            i += 1;
        }
    }
    // Treat uncertain prose punctuation or an embedded second scheme as plain text.
    !tail.ends_with(['.', ',', ';', '!', '?']) && !tail.contains("://") && !tail.contains("//")
}

fn explicit_links(body: &str) -> Vec<&str> {
    let mut links = Vec::new();
    if body.len() > MAX_BODY_BYTES { return links; }
    for token in body.split_ascii_whitespace() {
        if public_web_token(token) && !links.contains(&token) {
            links.push(token);
            if links.len() == MAX_LINKS { break; }
        }
    }
    links
}

pub(super) fn panel(ui: &mut egui::Ui, body: &str, prayer: bool) {
    let links = explicit_links(body);
    if links.is_empty() { return; }
    ui.add_space(4.);
    ui.strong("External links in this text");
    ui.weak("Provided by the writer; destinations and claims are not verified by BibleDesk.");
    if prayer {
        ui.weak("Shared request: copy only if appropriate. The system clipboard is outside BibleDesk. Never share private request details without permission.");
    } else {
        ui.weak("Open only if you trust the exact destination. Your browser may disclose your visit; BibleDesk sends no article or account context.");
    }
    for (index, link) in links.into_iter().enumerate() {
        ui.push_id(("body-web-link", index), |ui| {
            ui.add(egui::Label::new(link).wrap());
            ui.horizontal_wrapped(|ui| {
                if ui.button("Copy link").clicked() { ui.ctx().copy_text(link.to_owned()); }
                if !prayer && ui.button("Open in browser").clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(link));
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn allowed_explicit_links_exact_order_and_duplicates() {
        let body = "Read https://example.org/source then http://www.example.com/a?b=2#p https://example.org/source ordinary prose";
        assert_eq!(explicit_links(body), ["https://example.org/source", "http://www.example.com/a?b=2#p"]);
        assert_eq!(explicit_links("https://example.org/path%2Dpart"),["https://example.org/path%2Dpart"]);
    }
    #[test]
    fn denied_spoofs_and_ambiguous_tokens_remain_plain() {
        for token in ["javascript:alert(1)","file:///c:/secrets","myapp://example.org", "https://", "https://user@example.org", "https://example.org@evil.com", "https://example.org:443", "http://127.0.0.1/", "http://localhost", "https://host.local", "https://xn--example.org", "https://exampłe.org", "https://example.org\\@evil.com", "https://example.org/%0aevil", "https://example.org/%zz", "https://example.org/%40evil", "https://example.org/%5cevil", "https://example.org/pathhttps://evil.com", "https://example.org//evil.com", "https://example.org/a\u{202e}evil", "[label](https://example.org)", "(https://example.org)", "https://example.org.", "https://example.org/a," ] {
            assert!(explicit_links(token).is_empty(), "unsafe/ambiguous token was accepted: {token}");
        }
        assert!(explicit_links("https://example.org\u{00a0}https://evil.com").is_empty());
    }
    #[test]
    fn bounded_link_preview_never_truncates_a_url() {
        let oversized=format!("https://example.org/{}", "a".repeat(MAX_LINK_BYTES));
        assert!(explicit_links(&oversized).is_empty());
        let many=(0..12).map(|i|format!("https://example.org/{i}")).collect::<Vec<_>>().join(" ");
        assert_eq!(explicit_links(&many).len(),MAX_LINKS);
        assert!(explicit_links(&format!("https://example.org/ {}", "x".repeat(MAX_BODY_BYTES))).is_empty());
    }
    #[test]
    fn render_no_external_effect_and_private_copy_only() {
        for prayer in [false,true] {
            let ctx=egui::Context::default();
            let body="Ordinary text with https://example.org/source and file:///secrets";
            let mut frame=ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.label(body);
                panel(ui,body,prayer);
            });
            // Headless test has no painter; intentionally discard font texture updates.
            frame.textures_delta.clear();
            assert!(!frame.platform_output.commands.iter().any(|c|matches!(c,egui::OutputCommand::OpenUrl(_) | egui::OutputCommand::CopyText(_))));
            let rendered=format!("{:?}",frame.shapes);
            assert!(rendered.contains(body) && rendered.contains("Copy link") && rendered.contains("https://example.org/source"));
            assert_eq!(rendered.contains("Open in browser"),!prayer);
        }
    }
}
