//! Hosted v1 is auth only. No generic path, church action, profile upload or persisted token.
use super::{json, now, transport, val, Endpoint, Result, Value};
use std::{
    io::{Read, Write},
    time::{Duration, Instant},
};

const INVALID: &str = "The hosted service returned an invalid response. Sign in again.";
const EXPIRED: &str = "Hosted session expired or unavailable. Sign in again.";
const IO_ERROR: &str = "Hosted request interrupted. Check the account before retrying.";
const LIMIT: usize = 128 * 1024;

pub(super) enum Action {
    Login { email: String, password: String },
    Signup { email: String, password: String },
    Check(String),
}

impl Action {
    pub(super) fn frame(&self, endpoint: &Endpoint) -> Result<Vec<u8>> {
        if !endpoint.hosted_mode() {
            return Err(INVALID.into());
        }
        let (method, path, auth, body) = match self {
            Self::Login { email, password } | Self::Signup { email, password } => {
                if email.trim().is_empty()
                    || email.len() > 320
                    || password.is_empty()
                    || password.len() > 1024
                {
                    return Err("Enter an email address and password.".into());
                }
                let path = if matches!(self, Self::Login { .. }) {
                    "login"
                } else {
                    "signup"
                };
                (
                    "POST",
                    path,
                    String::new(),
                    json!({"email":email.trim(),"password":password}).to_string(),
                )
            }
            Self::Check(token) => {
                claims(token, now())?;
                (
                    "GET",
                    "me",
                    format!("Authorization: Bearer {token}\r\n"),
                    String::new(),
                )
            }
        };
        Ok(format!("{method} /api/auth/{path} HTTP/1.1\r\nHost: {}\r\nOrigin: {}\r\n{auth}Accept: application/json\r\nAccept-Encoding: identity\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",endpoint.authority(),endpoint.origin(),body.len()).into_bytes())
    }
}

// Decode display/session metadata only. The hosted /me endpoint must validate
// the signature and independently return the same subject before admission.
fn claims(token: &str, clock: u64) -> Result<(String, u64)> {
    if token.len() > 8192 {
        return Err(INVALID.into());
    }
    let mut parts = token.split('.');
    let (Some(header), Some(payload), Some(signature), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(INVALID.into());
    };
    if [header, payload, signature].iter().any(|s| {
        s.is_empty()
            || s.len() % 4 == 1
            || !s
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    }) {
        return Err(INVALID.into());
    }
    let mut bytes = Vec::new();
    let (mut acc, mut bits) = (0u16, 0u8);
    for b in payload.bytes() {
        let digit = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return Err(INVALID.into()),
        };
        acc = (acc << 6) | u16::from(digit);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((acc >> bits) as u8);
        }
    }
    if acc & ((1 << bits) - 1) != 0 {
        return Err(INVALID.into());
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    let sub = val(&value, "sub");
    if sub.is_empty() || sub.len() > 256 {
        return Err(INVALID.into());
    }
    let exp = value["exp"]
        .as_u64()
        .filter(|e| *e > clock)
        .ok_or(EXPIRED)?;
    Ok((sub.to_owned(), exp))
}

fn request(endpoint: &Endpoint, action: Action) -> Result<Value> {
    let frame = action.frame(endpoint)?;
    let deadline = Instant::now() + Duration::from_secs(15);
    // The transport returns only after authenticated TLS with early data off.
    let mut stream = transport::connect(endpoint, deadline)?;
    stream
        .write_all(&frame)
        .and_then(|_| stream.flush())
        .map_err(|_| IO_ERROR)?;
    let mut wire = Vec::new();
    stream
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut wire)
        .map_err(|_| IO_ERROR)?;
    parse(&wire)
}

pub(super) fn run(endpoint: &Endpoint, action: Action) -> Result<Value> {
    if !endpoint.hosted_mode() {
        return Err(INVALID.into());
    }
    authenticate(action, |a| request(endpoint, a))
}

fn authenticate(action: Action, mut call: impl FnMut(Action) -> Result<Value>) -> Result<Value> {
    let token = match action {
        Action::Check(t) => t,
        auth => {
            let reply = call(auth)?;
            let token = val(&reply, "token");
            let (subject, _) = claims(token, now())?;
            if reply["success"] != true || val(&reply["user"], "id") != subject {
                return Err(INVALID.into());
            }
            token.to_owned()
        }
    };
    let (subject, expires) = claims(&token, now())?;
    let me = call(Action::Check(token.clone()))?;
    let email = val(&me["user"], "email");
    if me["success"] != true
        || val(&me["user"], "id") != subject
        || email.is_empty()
        || email.len() > 320
        || email.chars().any(char::is_control)
        || expires <= now()
    {
        return Err(EXPIRED.into());
    }
    Ok(json!({"token":token,"expires_at":expires,"email":email}))
}

// Next may send Content-Length or chunked HTTP/1.1. No redirects, arbitrary
// encodings, ambiguous framing, server-supplied error strings or cookies.
fn parse(wire: &[u8]) -> Result<Value> {
    if wire.len() > LIMIT {
        return Err(INVALID.into());
    }
    let split = wire
        .windows(4)
        .position(|s| s == b"\r\n\r\n")
        .filter(|i| *i <= 16384)
        .ok_or(INVALID)?;
    let mut headers = std::str::from_utf8(&wire[..split])
        .map_err(|_| INVALID)?
        .split("\r\n");
    let mut status = headers.next().ok_or(INVALID)?.split_whitespace();
    if status.next() != Some("HTTP/1.1") {
        return Err(INVALID.into());
    }
    match status.next() {
        Some("200" | "201") => {}
        Some("401") => {
            return Err("Sign-in failed or session expired. Check your email and password.".into())
        }
        Some("429") => return Err("Too many requests. Wait before trying again.".into()),
        Some("503") => return Err("Hosted sign-in is temporarily unavailable.".into()),
        Some("400" | "409") => {
            return Err("Check the email and password or sign in to an existing account.".into())
        }
        _ => return Err("Unexpected hosted response. No redirect or retry was attempted.".into()),
    }
    let mut length = None;
    let mut chunked = false;
    let mut json_type = false;
    for line in headers {
        let (k, v) = line.split_once(':').ok_or(INVALID)?;
        let v = v.trim();
        match k.to_ascii_lowercase().as_str() {
            "content-type" => {
                if json_type
                    || !v
                        .split(';')
                        .next()
                        .unwrap_or("")
                        .trim()
                        .eq_ignore_ascii_case("application/json")
                {
                    return Err(INVALID.into());
                }
                json_type = true;
            }
            "transfer-encoding" => {
                if chunked || !v.eq_ignore_ascii_case("chunked") {
                    return Err(INVALID.into());
                }
                chunked = true;
            }
            "content-length" => {
                if length.is_some() || !v.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(INVALID.into());
                }
                length = Some(v.parse::<usize>().map_err(|_| INVALID)?);
            }
            "content-encoding" if !v.eq_ignore_ascii_case("identity") => return Err(INVALID.into()),
            _ => {}
        }
    }
    if !json_type || chunked == length.is_some() {
        return Err(INVALID.into());
    }
    let mut body = &wire[split + 4..];
    let mut decoded = Vec::new();
    if chunked {
        loop {
            let end = body
                .windows(2)
                .position(|b| b == b"\r\n")
                .filter(|n| *n > 0 && *n <= 8)
                .ok_or(INVALID)?;
            if !body[..end].iter().all(u8::is_ascii_hexdigit) {
                return Err(INVALID.into());
            }
            let n =
                usize::from_str_radix(std::str::from_utf8(&body[..end]).map_err(|_| INVALID)?, 16)
                    .map_err(|_| INVALID)?;
            body = &body[end + 2..];
            if n > body.len() || !body[n..].starts_with(b"\r\n") {
                return Err(INVALID.into());
            }
            decoded.extend_from_slice(&body[..n]);
            body = &body[n + 2..];
            if n == 0 {
                if !body.is_empty() {
                    return Err(INVALID.into());
                }
                break;
            }
        }
        body = &decoded;
    } else if length != Some(body.len()) {
        return Err(INVALID.into());
    }
    serde_json::from_slice(body).map_err(|_| INVALID.into())
}

use super::{egui, mpsc, Church};
impl Church {
    pub(super) fn is_hosted(&self) -> bool {
        self.connected.as_ref().is_some_and(Endpoint::hosted_mode)
    }

    // Keep expiry active even when the reader leaves the connection panel.
    pub(crate) fn tick_hosted(&mut self, ctx: &egui::Context) {
        if self.is_hosted() {
            self.poll(ctx);
        }
    }

    fn begin_hosted(&mut self, ctx: &egui::Context, action: Action) {
        if !self.is_hosted() || self.dirty() || self.is_demo() {
            return;
        }
        let Some(endpoint) = self.connected.clone() else {
            return;
        };
        match &action {
            Action::Check(token) if token.is_empty() || token != &self.token => return,
            Action::Login { .. } | Action::Signup { .. } if !self.token.is_empty() => return,
            _ => {}
        }
        let (tx, rx) = mpsc::channel();
        let wake = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(run(&endpoint, action));
            wake.request_repaint();
        });
        self.pending = Some(("hosted_auth".into(), rx));
        self.notice.clear();
    }

    pub(super) fn accept_hosted(
        &mut self,
        action: &str,
        reply: Result<Value>,
        ctx: &egui::Context,
    ) {
        self.clear_auth();
        self.user.clear();
        if !self.is_hosted() || action != "hosted_auth" {
            self.say(EXPIRED, true);
            return;
        }
        let v = match reply {
            Ok(value) => value,
            Err(message) => {
                self.say(message, true);
                return;
            }
        };
        let token = val(&v, "token");
        let Ok((_, expiry)) = claims(token, now()) else {
            self.say(EXPIRED, true);
            return;
        };
        self.token = token.into();
        self.user = val(&v, "email").into();
        self.expiry = expiry;
        ctx.request_repaint_after(Duration::from_secs(expiry.saturating_sub(now()).min(60)));
        self.say(
            "Hosted account verified. Your local data stays on this device.",
            false,
        );
    }

    pub(super) fn hosted_choice(&mut self, ui: &mut egui::Ui) {
        Self::section(ui, "Hosted BibleDesk account");
        ui.label("Optional HTTPS sign-in. Only enter a server you trust. Local notes, imports and prayer journals stay on this device.");
        ui.label("Hosted server address");
        Self::field(
            ui,
            &mut self.hosted_url,
            "https://bibledesk.up.railway.app",
            267,
            false,
        );
        if ui.button("Use BibleDesk hosted address").clicked() {
            self.hosted_url = "https://bibledesk.up.railway.app".into();
            self.say("Hosted address filled. Select hosted HTTPS to continue.",false);
        }
        if ui
            .add_enabled(
                !self.hosted_url.is_empty(),
                egui::Button::new("Select hosted HTTPS"),
            )
            .clicked()
        {
            self.select_endpoint(Endpoint::hosted(&self.hosted_url));
        }
    }

    pub(super) fn hosted_panel(&mut self, ui: &mut egui::Ui) {
        Self::section(ui, "Hosted BibleDesk account");
        let Some(endpoint) = &self.connected else {
            return;
        };
        ui.strong(endpoint.origin());
        ui.label("Account access only. Local data stays private. Churches, groups, publishing and shared prayers require a local or private church service.");
        let ctx = ui.ctx().clone();
        if self.token.is_empty() {
            ui.label("Check the server address above before entering your credentials.");
            ui.label("Email");
            Self::field(ui, &mut self.user, "Hosted email", 320, false);
            ui.label("Password");
            Self::field(ui, &mut self.password, "Hosted password", 128, true);
            let ready = self.user.trim().contains('@') && !self.password.is_empty();
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(ready, egui::Button::new("Sign in"))
                    .clicked()
                {
                    let password = std::mem::take(&mut self.password);
                    self.begin_hosted(
                        &ctx,
                        Action::Login {
                            email: self.user.clone(),
                            password,
                        },
                    );
                } else if ui
                    .add_enabled(
                        ready && self.password.chars().count() >= 8,
                        egui::Button::new("Create hosted account"),
                    )
                    .clicked()
                {
                    let password = std::mem::take(&mut self.password);
                    self.begin_hosted(
                        &ctx,
                        Action::Signup {
                            email: self.user.clone(),
                            password,
                        },
                    );
                }
            });
        } else {
            ui.label(format!("Signed in as {}", self.user));
            if ui.button("Check session").clicked() {
                self.begin_hosted(&ctx, Action::Check(self.token.clone()));
            }
            ui.weak("Disconnect clears the session on this device only.");
        }
        if ui.button("Disconnect hosted account").clicked() && self.disconnect_endpoint() {
            self.say("Hosted session cleared from this device.", false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: &str = "e30.eyJzdWIiOiJmYWtlLWEiLCJleHAiOjQxMDI0NDQ4MDB9.YWE";
    const B: &str = "e30.eyJzdWIiOiJmYWtlLWIiLCJleHAiOjQxMDI0NDQ4MDB9.YmI";
    fn login() -> Action {
        Action::Login {
            email: "a@example.invalid".into(),
            password: "fictional only".into(),
        }
    }
    fn me(id: &str) -> Value {
        json!({"success":true,"user":{"id":id,"email":"a@example.invalid"}})
    }
    fn selected() -> Church {
        let mut c = Church::default();
        assert!(c.select_endpoint(Endpoint::hosted("https://reader.example")));
        c
    }
    #[test]
    fn hosted_routes_have_narrow_bodies_and_no_church_scope() {
        let endpoint = Endpoint::hosted("https://reader.example:8443").unwrap();
        for (action, route) in [
            (login(), "login"),
            (
                Action::Signup {
                    email: "a@example.invalid".into(),
                    password: "fictional only".into(),
                },
                "signup",
            ),
        ] {
            let wire = String::from_utf8(action.frame(&endpoint).unwrap()).unwrap();
            let (head, body) = wire.split_once("\r\n\r\n").unwrap();
            assert!(head.starts_with(&format!("POST /api/auth/{route} HTTP/1.1\r\nHost: reader.example:8443\r\nOrigin: https://reader.example:8443\r\n")));
            assert!(!head.contains("Authorization"));
            assert_eq!(
                serde_json::from_str::<Value>(body).unwrap(),
                json!({"email":"a@example.invalid","password":"fictional only"})
            );
        }
        let wire = String::from_utf8(Action::Check(A.into()).frame(&endpoint).unwrap()).unwrap();
        assert!(wire.starts_with("GET /api/auth/me HTTP/1.1\r\n"));
        assert!(wire.ends_with("\r\n\r\n"));
        assert_eq!(wire.matches("Authorization:").count(), 1);
        assert!(wire.contains(&format!("Authorization: Bearer {A}\r\n")));
        assert!(!wire.contains("email"));
        for action in [
            "my_churches",
            "shared_prayers",
            "feed",
            "login",
            "draft",
            "logout",
        ] {
            assert!(super::super::request_frame(&endpoint, "", &json!({"action":action})).is_err());
        }
        let local = Endpoint::local("45678").unwrap();
        assert!(login().frame(&local).is_err());
        assert!(Action::Check(A.into()).frame(&local).is_err());
        assert!(super::super::request_frame(&local, A, &json!({"action":"church"})).is_err());
        assert!(super::super::request_frame(&local, "", &json!({"action":"login"})).is_ok());
    }
    #[test]
    fn hosted_requires_server_confirmation_and_matching_subject() {
        let mut calls = 0;
        let reply = authenticate(login(), |action| {
            calls += 1;
            match action {
                Action::Login { .. } => {
                    Ok(json!({"success":true,"user":{"id":"fake-a"},"token":A}))
                }
                Action::Check(t) if t == A => Ok(me("fake-a")),
                _ => panic!("unexpected route"),
            }
        })
        .unwrap();
        assert_eq!(calls, 2);
        assert_eq!(reply["expires_at"], 4102444800u64);
        assert!(authenticate(Action::Check(B.into()), |_| Ok(me("fake-a"))).is_err());
        assert!(authenticate(login(), |_| Ok(
            json!({"success":true,"user":{"id":"fake-b"},"token":A})
        ))
        .is_err());
        assert!(authenticate(Action::Check(A.into()), |_| Err("401".into())).is_err());
    }
    #[test]
    fn hosted_malformed_expired_or_header_unsafe_bearers_stop_before_send() {
        for token in [
            "",
            "e30.e30.YWE",
            "e30.eyJzdWIiOiJmYWtlLWEiLCJleHAiOjF9.YWE",
            "bad.auth\r\nInjected:x.y",
            "e30.AA.zz.extra",
        ] {
            assert!(authenticate(Action::Check(token.into()), |_| panic!(
                "invalid session sent"
            ))
            .is_err());
        }
        assert!(claims(A, 4102444800).is_err());
        assert!(claims(A, 4102444799).is_ok());
    }
    #[test]
    fn hosted_wire_framing() {
        for status in [200, 201] {
            let wire=format!("HTTP/1.1 {status} OK\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: 2\r\n\r\n{{}}");
            assert_eq!(parse(wire.as_bytes()).unwrap(), json!({}));
        }
        let chunked =
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n";
        assert_eq!(
            parse(format!("{chunked}\r\n1\r\n{{\r\n1\r\n}}\r\n0\r\n\r\n").as_bytes()).unwrap(),
            json!({})
        );
        for tail in [
            "\r\n2\r\n{}",
            "Content-Length: 2\r\n\r\n2\r\n{}\r\n0\r\n\r\n",
            "\r\n2\r\n{}\r\n0\r\n\r\nextra",
        ] {
            assert!(parse(format!("{chunked}{tail}").as_bytes()).is_err());
        }
        assert!(parse(&vec![0; LIMIT + 1]).is_err());
    }
    #[test]
    fn hosted_errors_clear_auth_and_do_not_retry_or_echo_private_data() {
        let ctx = egui::Context::default();
        for code in [301, 302, 307, 308, 401, 429, 503] {
            let mut c = selected();
            c.token = A.into();
            c.expiry = 4102444800;
            c.user = "mock".into();
            let result=parse(format!("HTTP/1.1 {code} Error\r\nLocation: https://unrelated.example\r\n\r\nprivate fixture").as_bytes());
            assert!(result.is_err());
            c.accept_hosted("hosted_auth", result, &ctx);
            assert!(
                c.token.is_empty()
                    && c.user.is_empty()
                    && c.expiry == 0
                    && c.pending.is_none()
                    && c.is_hosted()
            );
            assert!(!c.notice.contains("private fixture"));
        }
    }
    #[test]
    fn hosted_switch_dirty_pending_scope_and_local_signout() {
        let mut c = selected();
        let ctx = egui::Context::default();
        let result = authenticate(Action::Check(A.into()), |_| Ok(me("fake-a")));
        c.accept_hosted("hosted_auth", result, &ctx);
        assert!(c.token == A && c.expiry == 4102444800);
        assert!(!c.select_endpoint(Endpoint::hosted("https://other.example")));
        c.begin_hosted(&ctx, Action::Check(B.into()));
        c.begin_hosted(&ctx, login());
        c.send(&ctx, "feed", json!({"action":"feed"}));
        assert!(c.pending.is_none());
        c.draft_dirty = true;
        assert!(!c.disconnect_endpoint());
        c.draft_dirty = false;
        c.role = "fictional role".into();
        c.church = "fictional scope".into();
        assert!(c.disconnect_endpoint());
        assert!(
            c.token.is_empty()
                && c.connected.is_none()
                && c.church.is_empty()
                && c.role.is_empty()
                && c.user.is_empty()
                && c.pending.is_none()
        );
        assert!(c.select_endpoint(Endpoint::local("34567")));
        assert!(!c.is_hosted());
    }
    #[test]
    fn hosted_expiry_drops_pending_reply_even_with_panel_hidden() {
        let mut c = selected();
        let (tx, rx) = mpsc::channel();
        c.pending = Some(("hosted_auth".into(), rx));
        c.token = A.into();
        c.expiry = 1;
        assert!(!c.disconnect_endpoint());
        c.tick_hosted(&egui::Context::default());
        assert!(c.token.is_empty() && c.pending.is_none() && c.expiry == 0);
        assert!(tx.send(Ok(json!({"token":A}))).is_err());
    }
    #[test]
    fn hosted_panel_is_opt_in_and_shows_no_private_church_actions() {
        fn labels(c: &mut Church) -> String {
            let ctx = egui::Context::default();
            let frame = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(960., 1150.),
                    )),
                    ..Default::default()
                },
                |ui| c.panel(ui),
            );
            let text = frame
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(" ");
            frame.drop_without_applying_deltas();
            text
        }
        let mut c = Church::default();
        c.open();
        let initial = labels(&mut c);
        assert!(initial.contains("Select hosted HTTPS") && initial.contains("Use local service"));
        assert!(c.connected.is_none() && c.pending.is_none() && c.hosted_url.is_empty());
        assert!(c.select_endpoint(Endpoint::hosted("https://reader.example")));
        c.password = "fake masked input".into();
        let sign_in = labels(&mut c);
        assert!(
            sign_in.contains("https://reader.example")
                && sign_in.contains("Email")
                && sign_in.contains("Create hosted account")
        );
        assert!(!sign_in.contains("Username") && !sign_in.contains("fake masked input"));
        c.accept_hosted(
            "hosted_auth",
            authenticate(Action::Check(A.into()), |_| Ok(me("fake-a"))),
            &egui::Context::default(),
        );
        let active = labels(&mut c);
        assert!(
            active.contains("Signed in as a@example.invalid")
                && active.contains("Check session")
                && active.contains("Disconnect hosted account")
        );
        assert!(!active.contains(A) && !active.contains("My churches") && c.pending.is_none());
    }
}
