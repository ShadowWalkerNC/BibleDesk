//! Private fixed-loopback HMAC-SHA256 client implementing `AuthorityCheck`
//! for the verified Node/Drizzle `native-authority-transport.ts` wire (`bd-native-authority-v1`).
//!
//! Security boundaries:
//! - Explicit trusted `127.0.0.1:<port>` only (nonzero; no URL parsing, redirects, proxy, or env vars).
//! - Dedicated 32-byte HMAC key, 64-hex instance ID, and deployment ID supplied in memory only.
//! - Uses `ring::hmac` (HMAC-SHA256, constant-time verify), `ring::rand::SystemRandom`, `sha2`,
//!   `serde_json`, `zeroize`, and bounded `std::net::TcpStream` only (zero new dependencies).
//! - Verifies raw response bytes, HTTP status, and original instance/time/nonce with constant-time
//!   HMAC BEFORE parsing JSON. Never caches success, never emits raw credentials/keys in errors.
//! - HMAC protects authenticity/integrity, NOT confidentiality; process isolation, startup
//!   key/instance rotation, outbox custody, and cross-process revocation race remain separate gates.
//! - Authenticated HTTP 200 is identity only, never automatic sync consent.

use super::{
    digest, id, now, token, AuthorityCheck, AuthorityReceipt, AUDIENCE, MAX_SAFE, MAX_SESSION_TTL,
};
use crate::sync::Refusal;
use ring::hmac;
use ring::rand::{SecureRandom, SystemRandom};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

pub(crate) const AUTHORITY_PATH: &str = "/internal/v1/native-authority/check";
const ENROLL_BEGIN: &str = "/internal/v1/native-authority/enroll/begin";
const ENROLL_COMPLETE: &str = "/internal/v1/native-authority/enroll/complete";
const SESSION_CONSENT: &str = "/internal/v1/native-authority/session/consent";
const SESSION_SIGNOUT: &str = "/internal/v1/native-authority/session/signout";
const DEVICE_LIST_PATH: &str = "/internal/v1/native-authority/devices/list";
const DEVICE_REVOKE_PATH: &str = "/internal/v1/native-authority/devices/revoke";
pub(crate) const WIRE_VERSION: &str = "bd-native-authority-v1";
pub(crate) const WINDOW_SECS: u64 = 15;
pub(crate) const MAX_REQUEST_BODY_BYTES: usize = 1024;
pub(crate) const MAX_RESPONSE_HEADERS_BYTES: usize = 4096;
pub(crate) const MAX_RESPONSE_HEADERS_COUNT: usize = 24;
pub(crate) const MAX_RESPONSE_BODY_BYTES: usize = 4096;
pub(crate) const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_millis(500);
pub(crate) const DEFAULT_IO_TIMEOUT: Duration = Duration::from_millis(1000);
pub(crate) const DEFAULT_TOTAL_DEADLINE: Duration = Duration::from_millis(2000);
const MAX_TIMEOUT_CAP: Duration = Duration::from_millis(3000);
const MAX_WIRE_RESPONSE_BYTES: usize = MAX_RESPONSE_HEADERS_BYTES + 4 + MAX_RESPONSE_BODY_BYTES + 1;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ErrorBody {
    error: String,
}

/// Trusted in-memory configuration. Intentionally omits `Debug`/`Display` so raw keys
/// cannot leak through diagnostics.
pub(crate) struct LoopbackAuthorityConfig {
    port: u16,
    instance: String,
    key: Zeroizing<[u8; 32]>,
    deployment: String,
    connect_timeout: Duration,
    io_timeout: Duration,
    total_deadline: Duration,
}

impl LoopbackAuthorityConfig {
    pub(crate) fn new(
        port: u16,
        instance: String,
        key: [u8; 32],
        deployment: String,
    ) -> Result<Self, Refusal> {
        if port == 0 || !token(&instance) || !id(&deployment) || !key.iter().any(|&b| b != key[0]) {
            return Err(Refusal::Unverified);
        }
        Ok(Self {
            port,
            instance,
            key: Zeroizing::new(key),
            deployment,
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            io_timeout: DEFAULT_IO_TIMEOUT,
            total_deadline: DEFAULT_TOTAL_DEADLINE,
        })
    }

    pub(crate) fn with_timeouts(
        mut self,
        connect: Duration,
        io: Duration,
        total: Duration,
    ) -> Result<Self, Refusal> {
        if connect.is_zero()
            || io.is_zero()
            || total.is_zero()
            || connect > MAX_TIMEOUT_CAP
            || io > MAX_TIMEOUT_CAP
            || total > MAX_TIMEOUT_CAP
            || connect > total
            || io > total
        {
            return Err(Refusal::Invalid);
        }
        self.connect_timeout = connect;
        self.io_timeout = io;
        self.total_deadline = total;
        Ok(self)
    }
}

/// Trusted synchronous loopback client implementing `AuthorityCheck`.
/// Intentionally omits `Debug`/`Display` and holds no receipt or credential cache.
pub(crate) struct LoopbackAuthorityClient {
    addr: SocketAddr,
    instance: String,
    deployment: String,
    hmac_key: hmac::Key,
    rng: SystemRandom,
    connect_timeout: Duration,
    io_timeout: Duration,
    total_deadline: Duration,
    high_water: u64,
}

impl LoopbackAuthorityClient {
    pub(crate) fn new(config: LoopbackAuthorityConfig) -> Self {
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, config.port));
        let hmac_key = hmac::Key::new(hmac::HMAC_SHA256, config.key.as_ref());
        Self {
            addr,
            instance: config.instance,
            deployment: config.deployment,
            hmac_key,
            rng: SystemRandom::new(),
            connect_timeout: config.connect_timeout,
            io_timeout: config.io_timeout,
            total_deadline: config.total_deadline,
            high_water: 0,
        }
    }

    fn current_time(&mut self) -> Result<u64, Refusal> {
        let t = now()?;
        if t == 0 || t < self.high_water || t > MAX_SAFE.saturating_sub(MAX_SESSION_TTL) {
            return Err(Refusal::Unverified);
        }
        self.high_water = t;
        Ok(t)
    }

    fn fresh_nonce(&self) -> Result<String, Refusal> {
        let mut bytes = [0u8; 32];
        self.rng.fill(&mut bytes).map_err(|_| Refusal::Unverified)?;
        let hex = lower_hex(&bytes);
        if !token(&hex) {
            return Err(Refusal::Unverified);
        }
        Ok(hex)
    }

    fn exchange_raw(&self, request_bytes: &[u8]) -> Result<Zeroizing<Vec<u8>>, Refusal> {
        let deadline = Instant::now() + self.total_deadline;
        let connect_budget = remaining_timeout(deadline, self.connect_timeout)?;
        let mut stream =
            TcpStream::connect_timeout(&self.addr, connect_budget).map_err(|_| Refusal::Storage)?;

        let mut written = 0usize;
        while written < request_bytes.len() {
            let budget = remaining_timeout(deadline, self.io_timeout)?;
            stream
                .set_write_timeout(Some(budget))
                .map_err(|_| Refusal::Storage)?;
            match stream.write(&request_bytes[written..]) {
                Ok(0) => return Err(Refusal::Storage),
                Ok(n) => written += n,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return Err(Refusal::Storage),
            }
        }

        let mut buf = Zeroizing::new(Vec::with_capacity(1024));
        let mut chunk = [0u8; 1024];
        loop {
            let budget = remaining_timeout(deadline, self.io_timeout)?;
            stream
                .set_read_timeout(Some(budget))
                .map_err(|_| Refusal::Storage)?;
            match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    if buf.len() + n > MAX_WIRE_RESPONSE_BYTES {
                        return Err(Refusal::Unverified);
                    }
                    buf.extend_from_slice(&chunk[..n]);
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return Err(Refusal::Storage),
            }
        }
        Ok(buf)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ManagedDevice {
    pub(crate) session_handle: String,
    pub(crate) current: bool,
    pub(crate) issued_at: u64,
    pub(crate) expires_at: u64,
    pub(crate) consent_revision: u64,
    consent: super::ConsentSnapshot,
}
impl ManagedDevice {
    pub(crate) fn note_consent(&self) -> bool { self.consent.notes }
    pub(crate) fn bookmark_consent(&self) -> bool { self.consent.bookmarks }
    pub(crate) fn position_consent(&self) -> bool { self.consent.position }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeviceList { devices: Vec<ManagedDevice> }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Revoked { revoked: bool }

impl LoopbackAuthorityClient {
    fn signed_exchange(&mut self, path:&str, raw_body:&[u8]) -> Result<(u16, Zeroizing<Vec<u8>>, u64), Refusal> {
        if !matches!(path, AUTHORITY_PATH | DEVICE_LIST_PATH | DEVICE_REVOKE_PATH | ENROLL_BEGIN | ENROLL_COMPLETE | SESSION_CONSENT | SESSION_SIGNOUT)
           || raw_body.is_empty() || raw_body.len()>MAX_REQUEST_BODY_BYTES {
            return Err(Refusal::Unverified);
        }
        let ts = self.current_time()?;
        let ts_str = ts.to_string();
        let nonce = self.fresh_nonce()?;
        let sig = lower_hex(hmac::sign(&self.hmac_key, format!("{WIRE_VERSION}\nrequest\nPOST\n{path}\n{}\n{ts_str}\n{nonce}\n{}", self.instance, sha256_hex_bytes(raw_body)).as_bytes()).as_ref());

        let request_head = Zeroizing::new(format!(
            "POST {path} HTTP/1.1\r\n\
             Host: {}\r\n\
             Content-Type: application/json\r\n\
             Content-Length: {}\r\n\
             Connection: close\r\n\
             X-BD-Instance: {}\r\n\
             X-BD-Time: {ts_str}\r\n\
             X-BD-Nonce: {nonce}\r\n\
             X-BD-Signature: {sig}\r\n\r\n",
            self.addr,
            raw_body.len(),
            self.instance
        ));
        let mut request_bytes =
            Zeroizing::new(Vec::with_capacity(request_head.len() + raw_body.len()));
        request_bytes.extend_from_slice(request_head.as_bytes());
        request_bytes.extend_from_slice(raw_body);

        let raw_response = self.exchange_raw(&request_bytes)?;
        let frame = parse_response_frame(&raw_response)?;

        // Reject redirects before any further processing.
        if (300..=399).contains(&frame.status) {
            return Err(Refusal::Unverified);
        }
        if frame.content_type != "application/json" || frame.cache_control != "no-store" {
            return Err(Refusal::Unverified);
        }
        if let Some(conn) = frame.connection {
            if !conn.eq_ignore_ascii_case("close") {
                return Err(Refusal::Unverified);
            }
        }
        if frame.instance != self.instance || frame.time != ts_str || frame.nonce != nonce {
            return Err(Refusal::Unverified);
        }

        // Constant-time HMAC verification against raw status/identifiers/body BEFORE parsing JSON.
        let sig_bytes = decode_hex32(frame.signature)?;
        let canonical =
            response_mac_input(frame.status, &self.instance, &ts_str, &nonce, frame.body);
        hmac::verify(&self.hmac_key, canonical.as_bytes(), &sig_bytes)
            .map_err(|_| Refusal::Unverified)?;

        let finished = self.current_time()?;
        if finished.abs_diff(ts) > WINDOW_SECS {
            return Err(Refusal::Unverified);
        }

        Ok((frame.status, Zeroizing::new(frame.body.to_vec()), finished))
    }

    /// The account is supplied by the trusted authenticated controller, never arbitrary UI text.
    pub(crate) fn list_devices(&mut self, grant:&str, device_proof:&str, expected_account:&str)
        -> Result<Vec<ManagedDevice>, Refusal> {
        let request = canonical_request_body(grant, device_proof, Some(expected_account))?;
        let (status, body, finished) = self.signed_exchange(DEVICE_LIST_PATH, &request)?;
        if status != 200 { return Err(Refusal::Unverified); }
        let list:DeviceList=serde_json::from_slice(&body).map_err(|_|Refusal::Unverified)?;
        if list.devices.is_empty() || list.devices.len()>8 { return Err(Refusal::Unverified); }
        let mut handles=std::collections::HashSet::new();
        let current_digest=digest(grant);
        let mut current_count=0;
        for row in &list.devices {
            decode_hex32(&row.session_handle)?;
            if !handles.insert(row.session_handle.as_str()) || row.current!=(row.session_handle==current_digest)
                || row.issued_at>finished || row.expires_at<=finished || row.expires_at<=row.issued_at
                || row.expires_at-row.issued_at>MAX_SESSION_TTL || row.expires_at>MAX_SAFE
                || row.consent_revision>MAX_SAFE { return Err(Refusal::Unverified); }
            if row.current {current_count+=1;}
        }
        if current_count!=1 {return Err(Refusal::Unverified);}
        Ok(list.devices)
    }

    /// No automatic retry. A failed/unknown result requires explicit fresh list
    /// reconciliation, never a success claim or another silent revoke.
    pub(crate) fn revoke_device(&mut self, grant:&str, device_proof:&str, expected_account:&str,
        session_handle:&str, confirmed:bool) -> Result<(),Refusal> {
        if !confirmed || session_handle==digest(grant) { return Err(Refusal::Unverified); }
        decode_hex32(session_handle)?;
        let mut request=canonical_request_body(grant,device_proof,Some(expected_account))?;
        request.pop();
        request.extend_from_slice(format!(",\"sessionHandle\":\"{session_handle}\",\"confirmed\":true}}").as_bytes());
        let (status,body,_)=self.signed_exchange(DEVICE_REVOKE_PATH,&request)?;
        if status!=200 {return Err(Refusal::Unverified);}
        let response:Revoked=serde_json::from_slice(&body).map_err(|_|Refusal::Unverified)?;
        if !response.revoked {return Err(Refusal::Unverified);}
        Ok(())
    }
}

impl AuthorityCheck for LoopbackAuthorityClient {
    fn check(
        &mut self,
        grant: &str,
        device_proof: &str,
        expected_account: Option<&str>,
    ) -> Result<Option<AuthorityReceipt>, Refusal> {
        let raw_body = canonical_request_body(grant, device_proof, expected_account)?;
        let (status,body,finished) = self.signed_exchange(AUTHORITY_PATH,&raw_body)?;
        match status {
            403 => {
                let err: ErrorBody =
                    serde_json::from_slice(&body).map_err(|_| Refusal::Unverified)?;
                if err.error != "unverified" {
                    return Err(Refusal::Unverified);
                }
                Ok(None)
            }
            503 => {
                let err: ErrorBody =
                    serde_json::from_slice(&body).map_err(|_| Refusal::Unverified)?;
                if err.error != "unavailable" {
                    return Err(Refusal::Unverified);
                }
                Err(Refusal::Storage)
            }
            200 => {
                let receipt: AuthorityReceipt =
                    serde_json::from_slice(&body).map_err(|_| Refusal::Unverified)?;
                verify_receipt(
                    &receipt,
                    &self.deployment,
                    grant,
                    device_proof,
                    expected_account,
                    finished,
                )?;
                Ok(Some(receipt))
            }
            _ => Err(Refusal::Unverified),
        }
    }
}

fn verify_receipt(
    receipt: &AuthorityReceipt,
    deployment: &str,
    grant: &str,
    device_proof: &str,
    expected_account: Option<&str>,
    now_secs: u64,
) -> Result<(), Refusal> {
    if !id(&receipt.subject)
        || receipt.deployment != deployment
        || receipt.audience != AUDIENCE
        || expected_account.is_some_and(|expected| receipt.subject != expected)
        || receipt.device_digest != digest(device_proof)
        || receipt.session_digest != digest(grant)
        || receipt.consent_revision > MAX_SAFE
        || now_secs == 0
        || now_secs >= receipt.expires
        || receipt.expires > now_secs.saturating_add(MAX_SESSION_TTL)
        || receipt.expires > MAX_SAFE
    {
        return Err(Refusal::Unverified);
    }
    Ok(())
}

/// Exact compact ASCII JSON in canonical field order matching `native-authority-transport.ts`.
pub(crate) fn canonical_request_body(
    grant: &str,
    device_proof: &str,
    expected_account: Option<&str>,
) -> Result<Zeroizing<Vec<u8>>, Refusal> {
    if !token(grant) || !token(device_proof) || grant == device_proof {
        return Err(Refusal::Unverified);
    }
    if let Some(account) = expected_account {
        if !id(account) {
            return Err(Refusal::Unverified);
        }
    }
    let body = match expected_account {
        Some(account) => format!(
            "{{\"grant\":\"{grant}\",\"deviceProof\":\"{device_proof}\",\"expectedAccount\":\"{account}\"}}"
        ),
        None => format!("{{\"grant\":\"{grant}\",\"deviceProof\":\"{device_proof}\"}}"),
    };
    let bytes = Zeroizing::new(body.into_bytes());
    if bytes.is_empty() || bytes.len() > MAX_REQUEST_BODY_BYTES || !bytes.is_ascii() {
        return Err(Refusal::Unverified);
    }
    Ok(bytes)
}

fn sha256_hex_bytes(bytes: &[u8]) -> String {
    lower_hex(&Sha256::digest(bytes))
}

fn lower_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn decode_hex32(s: &str) -> Result<[u8; 32], Refusal> {
    if s.len() != 64 || !s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(Refusal::Unverified);
    }
    let bytes = s.as_bytes();
    let mut out = [0u8; 32];
    for i in 0..32 {
        out[i] = (hex_val(bytes[i * 2])? << 4) | hex_val(bytes[i * 2 + 1])?;
    }
    Ok(out)
}

fn hex_val(b: u8) -> Result<u8, Refusal> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        _ => Err(Refusal::Unverified),
    }
}

pub(crate) fn request_mac_input(
    instance: &str,
    ts_str: &str,
    nonce: &str,
    raw_body: &[u8],
) -> String {
    let body_sha = sha256_hex_bytes(raw_body);
    format!("{WIRE_VERSION}\nrequest\nPOST\n{AUTHORITY_PATH}\n{instance}\n{ts_str}\n{nonce}\n{body_sha}")
}

pub(crate) fn request_mac(
    hmac_key: &hmac::Key,
    instance: &str,
    ts_str: &str,
    nonce: &str,
    raw_body: &[u8],
) -> String {
    let input = request_mac_input(instance, ts_str, nonce, raw_body);
    let tag = hmac::sign(hmac_key, input.as_bytes());
    lower_hex(tag.as_ref())
}

pub(crate) fn response_mac_input(
    status: u16,
    instance: &str,
    ts_str: &str,
    nonce: &str,
    raw_body: &[u8],
) -> String {
    let body_sha = sha256_hex_bytes(raw_body);
    format!("{WIRE_VERSION}\nresponse\n{status}\n{instance}\n{ts_str}\n{nonce}\n{body_sha}")
}

fn remaining_timeout(deadline: Instant, cap: Duration) -> Result<Duration, Refusal> {
    let rem = deadline
        .checked_duration_since(Instant::now())
        .ok_or(Refusal::Storage)?;
    if rem.is_zero() {
        return Err(Refusal::Storage);
    }
    Ok(rem.min(cap))
}

struct ResponseFrame<'a> {
    status: u16,
    content_type: &'a str,
    cache_control: &'a str,
    connection: Option<&'a str>,
    instance: &'a str,
    time: &'a str,
    nonce: &'a str,
    signature: &'a str,
    body: &'a [u8],
}

fn parse_decimal_len(s: &str) -> Result<usize, Refusal> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) || (s.len() > 1 && s.starts_with('0'))
    {
        return Err(Refusal::Unverified);
    }
    let val = s.parse::<usize>().map_err(|_| Refusal::Unverified)?;
    if val > MAX_RESPONSE_BODY_BYTES {
        return Err(Refusal::Unverified);
    }
    Ok(val)
}

fn parse_response_frame(raw: &[u8]) -> Result<ResponseFrame<'_>, Refusal> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .filter(|&n| n <= MAX_RESPONSE_HEADERS_BYTES)
        .ok_or(Refusal::Unverified)?;
    let head = std::str::from_utf8(&raw[..split]).map_err(|_| Refusal::Unverified)?;
    if !head.is_ascii() {
        return Err(Refusal::Unverified);
    }
    let body = &raw[split + 4..];
    if body.len() > MAX_RESPONSE_BODY_BYTES {
        return Err(Refusal::Unverified);
    }

    let mut lines = head.split("\r\n");
    let status_line = lines.next().ok_or(Refusal::Unverified)?;
    let rest = status_line
        .strip_prefix("HTTP/1.1 ")
        .ok_or(Refusal::Unverified)?;
    let code_str = rest.split(' ').next().ok_or(Refusal::Unverified)?;
    if code_str.len() != 3 || !code_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Refusal::Unverified);
    }
    let status = code_str.parse::<u16>().map_err(|_| Refusal::Unverified)?;

    let mut count = 0usize;
    let mut content_length: Option<usize> = None;
    let mut content_type: Option<&str> = None;
    let mut cache_control: Option<&str> = None;
    let mut connection: Option<&str> = None;
    let mut instance: Option<&str> = None;
    let mut time: Option<&str> = None;
    let mut nonce: Option<&str> = None;
    let mut signature: Option<&str> = None;

    for line in lines {
        count += 1;
        if count > MAX_RESPONSE_HEADERS_COUNT {
            return Err(Refusal::Unverified);
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            return Err(Refusal::Unverified);
        }
        if line.bytes().any(|b| b < 0x20 || b == 0x7f) {
            return Err(Refusal::Unverified);
        }
        let (raw_name, raw_value) = line.split_once(':').ok_or(Refusal::Unverified)?;
        if raw_name.is_empty()
            || raw_name
                .bytes()
                .any(|b| b.is_ascii_whitespace() || b <= 0x20)
        {
            return Err(Refusal::Unverified);
        }
        let value = raw_value.trim();
        match raw_name.to_ascii_lowercase().as_str() {
            "transfer-encoding" | "location" | "set-cookie" => return Err(Refusal::Unverified),
            "content-length" => set_once(&mut content_length, parse_decimal_len(value)?)?,
            "content-type" => set_once(&mut content_type, value)?,
            "cache-control" => set_once(&mut cache_control, value)?,
            "connection" => set_once(&mut connection, value)?,
            "x-bd-instance" => set_once(&mut instance, value)?,
            "x-bd-time" => set_once(&mut time, value)?,
            "x-bd-nonce" => set_once(&mut nonce, value)?,
            "x-bd-signature" => set_once(&mut signature, value)?,
            _ => {}
        }
    }

    let expected_len = content_length.ok_or(Refusal::Unverified)?;
    if expected_len != body.len() {
        return Err(Refusal::Unverified);
    }

    Ok(ResponseFrame {
        status,
        content_type: content_type.ok_or(Refusal::Unverified)?,
        cache_control: cache_control.ok_or(Refusal::Unverified)?,
        connection,
        instance: instance.ok_or(Refusal::Unverified)?,
        time: time.ok_or(Refusal::Unverified)?,
        nonce: nonce.ok_or(Refusal::Unverified)?,
        signature: signature.ok_or(Refusal::Unverified)?,
        body,
    })
}

fn set_once<T>(slot: &mut Option<T>, value: T) -> Result<(), Refusal> {
    if slot.is_some() {
        return Err(Refusal::Unverified);
    }
    *slot = Some(value);
    Ok(())
}

// Authored tests below are SOURCE-ONLY and NOT RUN on PC (C: < 20 GiB, no cargo build run).
#[cfg(all(test,feature="sync-http"))]
mod tests {
    use super::*;
    use crate::sync::connected::{ConnectedOperation, ConnectedResult, ORIGIN};
    use crate::sync::http::loopback::fixture;
    use crate::sync::{Change, Collection, Mutation, Store, Target};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread;

    const GOLDEN_KEY: [u8; 32] = [
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,
        25, 26, 27, 28, 29, 30, 31,
    ];
    const GOLDEN_REQ_BODY_SHA: &str =
        "4ca25726d7436dd43c2290004e82055ab16ad95ed2e0f5d8f53ca99712fb07e7";
    const GOLDEN_REQ_MAC: &str = "da26fc8fa0afde85250a1c28413aee4dcd7590048adf540a5fa4fcc2756d5030";
    const GOLDEN_RESP_BODY_SHA: &str =
        "23d8039a7e22db0a2abfa101733f707f7f467ba84af936e08863d9552de05151";
    const GOLDEN_RESP_MAC: &str =
        "28ba3148897b6cec3bd00a99c0e17a443507a2bfb64a5d63182850a238bb018e";

    fn sign_response(
        key: &[u8; 32],
        status: u16,
        instance: &str,
        ts: &str,
        nonce: &str,
        body: &[u8],
    ) -> String {
        let hk = hmac::Key::new(hmac::HMAC_SHA256, key);
        let input = response_mac_input(status, instance, ts, nonce, body);
        lower_hex(hmac::sign(&hk, input.as_bytes()).as_ref())
    }

    fn read_http_request(stream: &mut TcpStream) -> (String, Vec<u8>) {
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut raw = Vec::new();
        let mut buf = [0u8; 1024];
        let split = loop {
            let n = stream.read(&mut buf).unwrap();
            assert!(n > 0);
            raw.extend_from_slice(&buf[..n]);
            if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                break pos;
            }
        };
        let head = String::from_utf8(raw[..split].to_vec()).unwrap();
        let len = head
            .split("\r\n")
            .find_map(|l| l.strip_prefix("Content-Length: "))
            .unwrap()
            .parse::<usize>()
            .unwrap();
        while raw.len() < split + 4 + len {
            let n = stream.read(&mut buf).unwrap();
            assert!(n > 0);
            raw.extend_from_slice(&buf[..n]);
        }
        (head, raw[split + 4..split + 4 + len].to_vec())
    }

    fn header_val<'a>(head: &'a str, name: &str) -> &'a str {
        head.split("\r\n")
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.eq_ignore_ascii_case(name).then(|| v.trim())
            })
            .unwrap()
    }

    fn signed_http(
        key: &[u8; 32],
        status: u16,
        reason: &str,
        instance: &str,
        ts: &str,
        nonce: &str,
        body: &str,
    ) -> Vec<u8> {
        let sig = sign_response(key, status, instance, ts, nonce, body.as_bytes());
        format!(
            "HTTP/1.1 {status} {reason}\r\n\
             Content-Type: application/json\r\n\
             Content-Length: {}\r\n\
             Cache-Control: no-store\r\n\
             Connection: close\r\n\
             X-BD-Instance: {instance}\r\n\
             X-BD-Time: {ts}\r\n\
             X-BD-Nonce: {nonce}\r\n\
             X-BD-Signature: {sig}\r\n\r\n{body}",
            body.len()
        )
        .into_bytes()
    }

    fn spawn_one_shot<F>(handler: F) -> (u16, thread::JoinHandle<(String, Vec<u8>)>)
    where
        F: FnOnce(&mut TcpStream, &str, &[u8]) + Send + 'static,
    {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let (head, body) = read_http_request(&mut stream);
            handler(&mut stream, &head, &body);
            (head, body)
        });
        (port, handle)
    }

    #[test]
    fn golden_request_and_response_vectors_match_node_wire_byte_exact() {
        let instance = "01".repeat(32);
        let nonce = "02".repeat(32);
        let grant = "03".repeat(32);
        let proof = "04".repeat(32);
        let ts = "1800000000";

        let req_body = canonical_request_body(&grant, &proof, Some("fictional_A")).unwrap();
        assert_eq!(sha256_hex_bytes(&req_body), GOLDEN_REQ_BODY_SHA);
        let hk = hmac::Key::new(hmac::HMAC_SHA256, &GOLDEN_KEY);
        assert_eq!(
            request_mac(&hk, &instance, ts, &nonce, &req_body),
            GOLDEN_REQ_MAC
        );

        let resp_body = format!(
            "{{\"subject\":\"fictional_A\",\"deployment\":\"transport-fixture\",\"audience\":\"{AUDIENCE}\",\
              \"deviceDigest\":\"419a701fd185ed1ad0f6409698fbf426e1bee041fe167531a68493b2778f8718\",\
              \"sessionDigest\":\"83a538df07046f4430303faf09e9c6933306b5e7f4157b5c0cdc35d16f0f9033\",\
              \"expires\":1800003600,\"consentRevision\":0,\"consent\":{{\"notes\":false,\"bookmarks\":false,\"position\":false}}}}"
        );
        assert_eq!(sha256_hex_bytes(resp_body.as_bytes()), GOLDEN_RESP_BODY_SHA);
        let resp_mac = sign_response(
            &GOLDEN_KEY,
            200,
            &instance,
            ts,
            &nonce,
            resp_body.as_bytes(),
        );
        assert_eq!(resp_mac, GOLDEN_RESP_MAC);
        hmac::verify(
            &hk,
            response_mac_input(200, &instance, ts, &nonce, resp_body.as_bytes()).as_bytes(),
            &decode_hex32(&resp_mac).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn config_and_input_validation_and_fresh_per_check_nonce() {
        let good_inst = "12".repeat(32);
        let good_dep = "fictional-deployment".to_string();
        assert!(
            LoopbackAuthorityConfig::new(0, good_inst.clone(), GOLDEN_KEY, good_dep.clone())
                .is_err()
        );
        assert!(
            LoopbackAuthorityConfig::new(8080, "aa".repeat(32), GOLDEN_KEY, good_dep.clone())
                .is_err()
        );
        assert!(
            LoopbackAuthorityConfig::new(8080, good_inst.clone(), [7u8; 32], good_dep.clone())
                .is_err()
        );
        assert!(LoopbackAuthorityConfig::new(
            8080,
            good_inst.clone(),
            GOLDEN_KEY,
            "bad space".into()
        )
        .is_err());

        let g = "ab".repeat(32);
        let p = "cd".repeat(32);
        assert!(canonical_request_body(&g, &g, None).is_err());
        assert!(canonical_request_body(&"0".repeat(64), &p, None).is_err());
        assert!(canonical_request_body(&g, &p, Some("bad/account")).is_err());

        let cfg = LoopbackAuthorityConfig::new(8080, good_inst, GOLDEN_KEY, good_dep).unwrap();
        let client = LoopbackAuthorityClient::new(cfg);
        let n1 = client.fresh_nonce().unwrap();
        let n2 = client.fresh_nonce().unwrap();
        assert_ne!(n1, n2);
        assert!(token(&n1) && token(&n2));
    }

    #[test]
    fn adversarial_loopback_framing_mac_redirect_slow_drip_and_status_refusals() {
        let instance = "ab".repeat(32);
        let grant = "cd".repeat(32);
        let proof = "ef".repeat(32);
        let dep = "fixture-dep".to_string();
        let make_receipt = |exp: u64, subject: &str, d: &str, g: &str, p: &str| {
            format!(
                "{{\"subject\":\"{subject}\",\"deployment\":\"{d}\",\"audience\":\"{AUDIENCE}\",\
                  \"deviceDigest\":\"{}\",\"sessionDigest\":\"{}\",\"expires\":{exp},\
                  \"consentRevision\":1,\"consent\":{{\"notes\":true,\"bookmarks\":false,\"position\":false}}}}",
                digest(p),
                digest(g)
            )
        };

        // 1. Valid request/response + exact wire header checks (no expectedAccount)
        let inst_c = instance.clone();
        let dep_c = dep.clone();
        let grant_c = grant.clone();
        let proof_c = proof.clone();
        let (port, handle) = spawn_one_shot(move |s, head, body| {
            assert!(head.starts_with(&format!("POST {AUTHORITY_PATH} HTTP/1.1\r\n")));
            assert_eq!(
                body,
                format!("{{\"grant\":\"{grant_c}\",\"deviceProof\":\"{proof_c}\"}}").as_bytes()
            );
            let ts = header_val(head, "x-bd-time");
            let nonce = header_val(head, "x-bd-nonce");
            let resp = make_receipt(now().unwrap() + 60, "acct_1", &dep_c, &grant_c, &proof_c);
            s.write_all(&signed_http(
                &GOLDEN_KEY,
                200,
                "OK",
                &inst_c,
                ts,
                nonce,
                &resp,
            ))
            .unwrap();
        });
        let mut client = LoopbackAuthorityClient::new(
            LoopbackAuthorityConfig::new(port, instance.clone(), GOLDEN_KEY, dep.clone()).unwrap(),
        );
        let ok = client.check(&grant, &proof, None).unwrap().unwrap();
        assert_eq!(ok.subject, "acct_1");
        let (head, _) = handle.join().unwrap();
        assert!(head.contains(&format!("Host: 127.0.0.1:{port}\r\n")));
        assert!(!head.to_ascii_lowercase().contains("authorization:"));
        assert!(!head.to_ascii_lowercase().contains("cookie:"));

        // 2. Forged signature / tampered body / tampered status / mismatched nonce/time/instance
        let cases: Vec<(&str, Box<dyn Fn(&str, &str, &str) -> Vec<u8> + Send>)> = vec![
            (
                "unsigned_401",
                Box::new(|_, _, _| {
                    let b = "{\"error\":\"unverified\"}";
                    format!("HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{b}", b.len()).into_bytes()
                }),
            ),
            (
                "forged_mac",
                Box::new(|i, ts, n| {
                    let b = "{\"error\":\"unverified\"}";
                    format!("HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\nX-BD-Instance: {i}\r\nX-BD-Time: {ts}\r\nX-BD-Nonce: {n}\r\nX-BD-Signature: {}\r\n\r\n{b}", b.len(), "0".repeat(64)).into_bytes()
                }),
            ),
            (
                "tampered_status",
                Box::new(|i, ts, n| {
                    let b = "{\"error\":\"unverified\"}";
                    let sig = sign_response(&GOLDEN_KEY, 403, i, ts, n, b.as_bytes());
                    format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\nX-BD-Instance: {i}\r\nX-BD-Time: {ts}\r\nX-BD-Nonce: {n}\r\nX-BD-Signature: {sig}\r\n\r\n{b}", b.len()).into_bytes()
                }),
            ),
            (
                "mismatched_nonce",
                Box::new(|i, ts, _| {
                    signed_http(
                        &GOLDEN_KEY,
                        403,
                        "Forbidden",
                        i,
                        ts,
                        &"99".repeat(32),
                        "{\"error\":\"unverified\"}",
                    )
                }),
            ),
            (
                "duplicate_header",
                Box::new(|i, ts, n| {
                    let b = "{\"error\":\"unverified\"}";
                    let sig = sign_response(&GOLDEN_KEY, 403, i, ts, n, b.as_bytes());
                    format!("HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-BD-Instance: {i}\r\nX-BD-Instance: {i}\r\nX-BD-Time: {ts}\r\nX-BD-Nonce: {n}\r\nX-BD-Signature: {sig}\r\n\r\n{b}", b.len()).into_bytes()
                }),
            ),
            (
                "chunked",
                Box::new(|_, _, _| {
                    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Type: application/json\r\nCache-Control: no-store\r\n\r\n0\r\n\r\n".to_vec()
                }),
            ),
            (
                "redirect_302",
                Box::new(|_, _, _| {
                    b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: 0\r\n\r\n".to_vec()
                }),
            ),
            (
                "oversized_body",
                Box::new(|_, _, _| {
                    let b = "x".repeat(MAX_RESPONSE_BODY_BYTES + 1);
                    format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\r\n{b}", b.len()).into_bytes()
                }),
            ),
            (
                "unknown_json_field",
                Box::new(move |i, ts, n| {
                    let b = format!(
                    "{{\"subject\":\"a\",\"deployment\":\"fixture-dep\",\"audience\":\"{AUDIENCE}\",\
                      \"deviceDigest\":\"{}\",\"sessionDigest\":\"{}\",\"expires\":{},\"consentRevision\":0,\
                      \"consent\":{{\"notes\":false,\"bookmarks\":false,\"position\":false}},\"extra\":true}}",
                    digest(&"ef".repeat(32)),
                    digest(&"cd".repeat(32)),
                    now().unwrap() + 60
                );
                    signed_http(&GOLDEN_KEY, 200, "OK", i, ts, n, &b)
                }),
            ),
        ];

        for (label, builder) in cases {
            let inst_case = instance.clone();
            let (p, h) = spawn_one_shot(move |s, head, _| {
                let ts = header_val(head, "x-bd-time");
                let nonce = header_val(head, "x-bd-nonce");
                let _ = s.write_all(&builder(&inst_case, ts, nonce));
            });
            let mut c = LoopbackAuthorityClient::new(
                LoopbackAuthorityConfig::new(p, instance.clone(), GOLDEN_KEY, dep.clone()).unwrap(),
            );
            assert_eq!(
                c.check(&grant, &proof, None).err().expect("expected refusal"),
                Refusal::Unverified,
                "{label}"
            );
            let _ = h.join();
        }

        // 3. Signed 403 -> Ok(None); Signed 503 -> Err(Refusal::Storage)
        let inst403 = instance.clone();
        let (p403, h403) = spawn_one_shot(move |s, head, _| {
            let ts = header_val(head, "x-bd-time");
            let nonce = header_val(head, "x-bd-nonce");
            s.write_all(&signed_http(
                &GOLDEN_KEY,
                403,
                "Forbidden",
                &inst403,
                ts,
                nonce,
                "{\"error\":\"unverified\"}",
            ))
            .unwrap();
        });
        let mut c403 = LoopbackAuthorityClient::new(
            LoopbackAuthorityConfig::new(p403, instance.clone(), GOLDEN_KEY, dep.clone()).unwrap(),
        );
        assert!(c403.check(&grant, &proof, None).unwrap().is_none());
        let _ = h403.join();

        let inst503 = instance.clone();
        let (p503, h503) = spawn_one_shot(move |s, head, _| {
            let ts = header_val(head, "x-bd-time");
            let nonce = header_val(head, "x-bd-nonce");
            s.write_all(&signed_http(
                &GOLDEN_KEY,
                503,
                "Service Unavailable",
                &inst503,
                ts,
                nonce,
                "{\"error\":\"unavailable\"}",
            ))
            .unwrap();
        });
        let mut c503 = LoopbackAuthorityClient::new(
            LoopbackAuthorityConfig::new(p503, instance.clone(), GOLDEN_KEY, dep.clone()).unwrap(),
        );
        assert_eq!(
            c503.check(&grant, &proof, None).err().expect("expected refusal"),
            Refusal::Storage
        );
        let _ = h503.join();

        // 4. Slow-drip server fails total deadline cleanly
        let (pslow, hslow) = spawn_one_shot(move |s, _, _| {
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\n");
            for _ in 0..8 {
                thread::sleep(Duration::from_millis(80));
                if s.write_all(b"X-Pad: a\r\n").is_err() {
                    break;
                }
            }
        });
        let cfg_slow = LoopbackAuthorityConfig::new(pslow, instance, GOLDEN_KEY, dep)
            .unwrap()
            .with_timeouts(
                Duration::from_millis(150),
                Duration::from_millis(200),
                Duration::from_millis(250),
            )
            .unwrap();
        let mut cslow = LoopbackAuthorityClient::new(cfg_slow);
        assert_eq!(
            cslow.check(&grant, &proof, None).err().expect("expected refusal"),
            Refusal::Storage
        );
        let _ = hslow.join();
    }

    #[test]
    fn per_operation_connected_store_with_synthetic_loopback_authority() {
        let root = std::env::temp_dir().join(format!(
            "bibledesk-auth-transport-{}-{}",
            std::process::id(),
            now().unwrap()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir(&root).unwrap();

        let reader = fixture();
        let mut db = Store::create_local(&root, "fixture-dep").unwrap();
        db.enable_connected(ORIGIN, AUDIENCE, "fixture-dep")
            .unwrap();

        let instance = "34".repeat(32);
        let grant = "56".repeat(32);
        let proof = "78".repeat(32);

        #[derive(Clone)]
        enum Reply {
            Allow { notes: bool, rev: u64 },
            Denied403,
            Busy503,
        }
        let state = Arc::new(Mutex::new((
            Reply::Allow {
                notes: true,
                rev: 1,
            },
            0usize,
        )));
        let st_srv = state.clone();
        let inst_srv = instance.clone();
        let grant_srv = grant.clone();
        let proof_srv = proof.clone();

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let srv = thread::spawn(move || {
            // Serve exactly 6 sequential checks.
            for _ in 0..6 {
                let (mut stream, _) = listener.accept().unwrap();
                let (head, body) = read_http_request(&mut stream);
                let ts = header_val(&head, "x-bd-time");
                let nonce = header_val(&head, "x-bd-nonce");
                let reply = {
                    let mut g = st_srv.lock().unwrap();
                    g.1 += 1;
                    g.0.clone()
                };
                let parsed: serde_json::Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(parsed["grant"], grant_srv);
                assert_eq!(parsed["deviceProof"], proof_srv);
                let resp = match reply {
                    Reply::Allow { notes, rev } => {
                        let b = format!(
                            "{{\"subject\":\"fictional_A\",\"deployment\":\"fixture-dep\",\"audience\":\"{AUDIENCE}\",\
                              \"deviceDigest\":\"{}\",\"sessionDigest\":\"{}\",\"expires\":{},\
                              \"consentRevision\":{rev},\"consent\":{{\"notes\":{notes},\"bookmarks\":false,\"position\":false}}}}",
                            digest(&proof_srv),
                            digest(&grant_srv),
                            now().unwrap() + 60
                        );
                        signed_http(&GOLDEN_KEY, 200, "OK", &inst_srv, ts, nonce, &b)
                    }
                    Reply::Denied403 => signed_http(
                        &GOLDEN_KEY,
                        403,
                        "Forbidden",
                        &inst_srv,
                        ts,
                        nonce,
                        "{\"error\":\"unverified\"}",
                    ),
                    Reply::Busy503 => signed_http(
                        &GOLDEN_KEY,
                        503,
                        "Service Unavailable",
                        &inst_srv,
                        ts,
                        nonce,
                        "{\"error\":\"unavailable\"}",
                    ),
                };
                stream.write_all(&resp).unwrap();
            }
        });

        let mut client = LoopbackAuthorityClient::new(
            LoopbackAuthorityConfig::new(port, instance, GOLDEN_KEY, "fixture-dep".into()).unwrap(),
        );
        // 1. Binding
        let binding = db.connected_binding(&mut client, &grant, &proof).unwrap();
        let target = Target {
            edition: "QA".into(),
            pack_sha256: reader.chapter("QA", "Workshop", 1).unwrap().pack_sha256,
            book: "Workshop".into(),
            chapter: 1,
            verse: 1,
        };
        let mutation = Mutation {
            operation_id: format!("{:032x}", 1),
            base_revision: 0,
            target: target.clone(),
            change: Change::SaveNote {
                text: "Fictional loopback note".into(),
            },
        };
        let push = || ConnectedOperation::Push {
            binding: binding.clone(),
            mutation: mutation.clone(),
        };
        let pull = || ConnectedOperation::Pull {
            binding: binding.clone(),
            collection: Collection::Notes,
            target: target.clone(),
        };

        // 2. Push allowed
        match db
            .connected_request(&reader, &mut client, &grant, &proof, push())
            .unwrap()
        {
            ConnectedResult::Push(ack) => assert_eq!(ack.revision, 1),
            _ => panic!("expected push"),
        }
        // 3. Consent disabled -> ConsentRequired
        state.lock().unwrap().0 = Reply::Allow {
            notes: false,
            rev: 1,
        };
        assert_eq!(
            db.connected_request(&reader, &mut client, &grant, &proof, pull())
                .err(),
            Some(Refusal::ConsentRequired)
        );
        // 4. Revision bumped -> ConsentRequired
        state.lock().unwrap().0 = Reply::Allow {
            notes: true,
            rev: 2,
        };
        assert_eq!(
            db.connected_request(&reader, &mut client, &grant, &proof, pull())
                .err(),
            Some(Refusal::ConsentRequired)
        );
        // 5. Revoked (signed 403) -> Unverified
        state.lock().unwrap().0 = Reply::Denied403;
        assert_eq!(
            db.connected_request(&reader, &mut client, &grant, &proof, pull())
                .err(),
            Some(Refusal::Unverified)
        );
        // 6. Unavailable (signed 503) -> Storage
        state.lock().unwrap().0 = Reply::Busy503;
        assert_eq!(
            db.connected_request(&reader, &mut client, &grant, &proof, pull())
                .err(),
            Some(Refusal::Storage)
        );

        srv.join().unwrap();
        assert_eq!(state.lock().unwrap().1, 6);
        assert!(db.sessions.is_empty() && db.grants.is_empty());
        drop(db);
        std::fs::remove_dir_all(root).unwrap();
    }
}

// Invoked only by the separate synthetic Node/PGlite private joined harness.
#[cfg(test)]
#[test]
#[ignore = "requires the separate synthetic Node/PGlite joined fixture"]
fn actual_joined_device_management() {
    fn var(key:&str)->String {std::env::var(key).expect("synthetic joined fixture required")}
    assert_eq!(std::env::var("BD_DEVICE_JOINED_QA").as_deref(), Ok("1"), "synthetic joined fixture required");
    let port=var("BD_DEVICE_QA_PORT").parse().unwrap();
    let key=decode_hex32(&var("BD_DEVICE_QA_KEY")).unwrap();
    let mut client=LoopbackAuthorityClient::new(LoopbackAuthorityConfig::new(
        port,var("BD_DEVICE_QA_INSTANCE"),key,"transport-fixture".into()).ok().unwrap());
    let grant=var("BD_DEVICE_QA_GRANT");let proof=var("BD_DEVICE_QA_PROOF");let account=var("BD_DEVICE_QA_ACCOUNT");
    let target=var("BD_DEVICE_QA_TARGET_GRANT");let target_proof=var("BD_DEVICE_QA_TARGET_PROOF");
    let list=client.list_devices(&grant,&proof,&account).ok().expect("verified two-device list");
    assert_eq!(list.len(),2);
    let remote=list.iter().find(|d|!d.current).unwrap();
    assert_eq!(remote.session_handle,digest(&target));
    assert!(!remote.note_consent()&&!remote.bookmark_consent()&&!remote.position_consent());
    assert!(client.list_devices(&grant,&proof,"fictional_wrong").is_err());
    assert!(client.revoke_device(&grant,&proof,&account,&remote.session_handle,false).is_err());
    assert!(client.revoke_device(&grant,&proof,&account,&digest(&grant),true).is_err());
    assert!(client.check(&target,&target_proof,Some(&account)).ok().flatten().is_some());
    assert!(client.revoke_device(&grant,&proof,&account,&remote.session_handle,true).is_ok());
    assert!(client.check(&target,&target_proof,Some(&account)).ok().flatten().is_none());
    assert!(client.revoke_device(&grant,&proof,&account,&remote.session_handle,true).is_err());
    let after=client.list_devices(&grant,&proof,&account).ok().expect("verified refreshed list");
    assert_eq!(after.len(),1);assert!(after[0].current);
}

/// Opaque one-use trusted host enrollment. It owns a single authority client
/// and newly generated proof; neither may be edited or persisted by UI.
pub(crate) struct PendingEnrollment {
    client: LoopbackAuthorityClient,
    proof: Zeroizing<String>,
    challenge: Zeroizing<String>,
    expires: u64,
}
/// The reviewed enrollment result moves into the sole authenticated owner.
pub(crate) struct EnrolledSession {
    client: LoopbackAuthorityClient,
    credentials: super::outbox::ConnectedCredentials,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EnrollmentChallenge {challenge:String,expires:u64,purpose:String}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EnrollmentGrant {grant:String,expires:u64,audience:String}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConsentOutcome {consent:super::ConsentSnapshot,revision:u64}
#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct SignOutOutcome {signed_out:bool}
impl LoopbackAuthorityClient {
    /// Trusted host only, never a public endpoint or an automatic retry.
    pub(crate) fn begin_enrollment(mut self,email:&str,password:Zeroizing<String>)->Result<PendingEnrollment,Refusal>{
        if email.trim().is_empty()||email.encode_utf16().count()>320||email.chars().any(char::is_control)||password.is_empty()||password.encode_utf16().count()>128{return Err(Refusal::Invalid);}
        #[derive(serde::Serialize)] #[serde(rename_all="camelCase")]
        struct Begin<'a>{email:&'a str,password:&'a str,device_proof:&'a str}
        let proof=Zeroizing::new(self.fresh_nonce()?);
        let raw=Zeroizing::new(serde_json::to_vec(&Begin{email,password:&password,device_proof:&proof}).map_err(|_|Refusal::Invalid)?);
        drop(password);
        let (status,body,now)=self.signed_exchange(ENROLL_BEGIN,&raw)?;
        if status!=200{return Err(Refusal::Unverified);}
        let v:EnrollmentChallenge=serde_json::from_slice(&body).map_err(|_|Refusal::Unverified)?;
        let challenge=Zeroizing::new(v.challenge);
        if !token(&challenge)||v.purpose!="enroll-personal-device"||v.expires<=now||v.expires>now+120{return Err(Refusal::Unverified);}
        Ok(PendingEnrollment{client:self,proof,challenge,expires:v.expires})
    }
    pub(crate) fn change_consent(&mut self,creds:&super::outbox::ConnectedCredentials,subject:&str,collection:crate::sync::Collection,enabled:bool)->Result<(),Refusal>{
        let collection=match collection{crate::sync::Collection::Notes=>"notes",crate::sync::Collection::Bookmarks=>"bookmarks",crate::sync::Collection::Position=>"position"};
        let mut raw=canonical_request_body(creds.grant(),creds.device_proof(),Some(subject))?;
        raw.pop();raw.extend_from_slice(format!(",\"collection\":\"{collection}\",\"enabled\":{enabled}}}").as_bytes());
        let (status,body,_)=self.signed_exchange(SESSION_CONSENT,&raw)?;
        if status!=200{return Err(Refusal::Unverified);}
        let v:ConsentOutcome=serde_json::from_slice(&body).map_err(|_|Refusal::Unverified)?;
        let actual=match collection{"notes"=>v.consent.notes,"bookmarks"=>v.consent.bookmarks,_=>v.consent.position};
        if v.revision==0||v.revision>MAX_SAFE||actual!=enabled{return Err(Refusal::Unverified);}
        Ok(())
    }
    pub(crate) fn remote_sign_out(&mut self,creds:&super::outbox::ConnectedCredentials,subject:&str)->Result<(),Refusal>{
        let raw=canonical_request_body(creds.grant(),creds.device_proof(),Some(subject))?;
        let (status,body,_)=self.signed_exchange(SESSION_SIGNOUT,&raw)?;
        if status!=200{return Err(Refusal::Unverified);}
        let v:SignOutOutcome=serde_json::from_slice(&body).map_err(|_|Refusal::Unverified)?;
        if !v.signed_out{return Err(Refusal::Unverified);}
        Ok(())
    }
}
impl PendingEnrollment {
    pub(crate) fn complete(mut self,confirmed:bool)->Result<EnrolledSession,Refusal>{
        if !confirmed||self.client.current_time()?>=self.expires{return Err(Refusal::Unverified);}
        #[derive(serde::Serialize)] #[serde(rename_all="camelCase")]
        struct Complete<'a>{challenge:&'a str,device_proof:&'a str,consent:bool}
        let raw=Zeroizing::new(serde_json::to_vec(&Complete{challenge:&self.challenge,device_proof:&self.proof,consent:true}).map_err(|_|Refusal::Invalid)?);
        let (status,body,now)=self.client.signed_exchange(ENROLL_COMPLETE,&raw)?;
        if status!=200{return Err(Refusal::Unverified);}
        let v:EnrollmentGrant=serde_json::from_slice(&body).map_err(|_|Refusal::Unverified)?;
        let mut grant=Zeroizing::new(v.grant);
        if !token(&grant)||*grant==*self.proof||v.audience!=AUDIENCE||v.expires<=now||v.expires>now+MAX_SESSION_TTL{return Err(Refusal::Unverified);}
        let credentials=super::outbox::ConnectedCredentials::new(std::mem::take(&mut *grant),std::mem::take(&mut *self.proof))?;
        // Every newly enrolled device begins with consent denied for every collection.
        let receipt=self.client.check(credentials.grant(),credentials.device_proof(),None)?.ok_or(Refusal::Unverified)?;
        if receipt.expires!=v.expires||receipt.consent_revision!=0||receipt.consent.notes||receipt.consent.bookmarks||receipt.consent.position{return Err(Refusal::Unverified);}
        Ok(EnrolledSession{client:self.client,credentials})
    }
}
impl EnrolledSession {
    pub(crate) fn into_owner(self,owner:&mut super::unified_owner::TrustedSessionOwner,reader:crate::Reader,store:crate::sync::Store,queue_dir:std::path::PathBuf,protection:super::unified_owner::TrustedProtection)->Result<(),Refusal>{
        owner.attach(self.client,self.credentials,reader,store,queue_dir,protection)
    }
}

#[cfg(all(test,feature="sync-http"))]
mod enrollment_host_tests {
    use super::*;
    #[test]
    #[ignore="requires private real Node/PGlite authority fixture"]
    fn real_enrollment_to_single_owner_consent_and_signout(){
        use crate::sync::{Collection,Store,connected::{ORIGIN,AUDIENCE,unified_owner::{TrustedSessionOwner,TrustedProtection,OwnerStatus,LifecycleReply}}};
        use crate::sync::http::loopback::fixture;
        fn var(k:&str)->String{std::env::var(k).expect("synthetic fixture required")}
        assert_eq!(var("BD_ENROLL_QA"),"1");
        let key=decode_hex32(&var("BD_DEVICE_QA_KEY")).unwrap();
        let config=||LoopbackAuthorityConfig::new(var("BD_DEVICE_QA_PORT").parse().unwrap(),var("BD_DEVICE_QA_INSTANCE"),key,"transport-fixture".into()).unwrap();
        let begin=||LoopbackAuthorityClient::new(config()).begin_enrollment("transport-reader@example.invalid",Zeroizing::new("fictional transport password".into()));
        assert!(LoopbackAuthorityClient::new(config()).begin_enrollment("transport-reader@example.invalid",Zeroizing::new("wrong fixture password".into())).is_err());
        assert!(begin().unwrap().complete(false).is_err());
        let pending=begin().unwrap();
        // serde_json map order is canonical only for the fixed documented key order.
        let replay=Zeroizing::new(format!("{{\"challenge\":\"{}\",\"deviceProof\":\"{}\",\"consent\":true}}",&*pending.challenge,&*pending.proof));
        let enrolled=pending.complete(true).unwrap();
        let mut raw_client=LoopbackAuthorityClient::new(config());
        assert_eq!(raw_client.signed_exchange(ENROLL_COMPLETE,replay.as_bytes()).unwrap().0,403);
        let root=std::env::temp_dir().join(format!("bd-enroll-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&root).unwrap();
        let mut store=Store::create_local(&root,"transport-fixture").unwrap();
        store.enable_connected(ORIGIN,AUDIENCE,"transport-fixture").unwrap();
        let mut owner=TrustedSessionOwner::default();
        enrolled.into_owner(&mut owner,fixture(),store,root.clone(),TrustedProtection::Synthetic(Zeroizing::new([11u8;32]))).unwrap();
        let until=||std::time::Instant::now()+Duration::from_secs(8);
        let deadline=until();while owner.poll()==OwnerStatus::Verifying{assert!(std::time::Instant::now()<deadline);std::thread::sleep(Duration::from_millis(5));}
        assert_eq!(owner.status(),OwnerStatus::Ready);
        assert!(!owner.set_collection_consent(Collection::Notes,true,false));
        assert!(owner.set_collection_consent(Collection::Notes,true,true));
        assert!(!owner.sign_out_remote(true));
        let deadline=until();loop{owner.poll();if let Some(r)=owner.take_lifecycle_reply(){assert_eq!(r,LifecycleReply::ConsentChanged);break;}assert!(std::time::Instant::now()<deadline);std::thread::sleep(Duration::from_millis(5));}
        assert!(!owner.sign_out_remote(false));assert!(owner.sign_out_remote(true));
        let deadline=until();loop{owner.poll();if let Some(r)=owner.take_lifecycle_reply(){assert_eq!(r,LifecycleReply::RemoteSignedOut);break;}assert!(std::time::Instant::now()<deadline);std::thread::sleep(Duration::from_millis(5));}
        assert_eq!(owner.status(),OwnerStatus::Held);assert!(!owner.refresh_devices());
        let deadline=until();while owner.is_draining(){assert!(std::time::Instant::now()<deadline);std::thread::sleep(Duration::from_millis(5));}
        drop(owner);std::fs::remove_dir_all(root).unwrap();
        assert!(begin().is_ok());assert!(begin().is_ok());assert!(begin().is_ok());
        assert!(begin().is_err()); // seventh expensive attempt denied before scrypt.
    }
}

#[cfg(all(test,feature="private-desktop-host"))]
pub(super) fn decode_hex32_for_host_test(s:&str)->Result<[u8;32],Refusal>{decode_hex32(s)}
