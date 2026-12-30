//! Private, synchronous IPv4 loopback adapter. No remote address, redirect,
//! automatic send or production session constructor.
use super::*;
use crate::sync::http::{Choice, Pull, Push, CONSENT, PULL, PUSH};
use serde_json::Value;
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

struct Login {
    session: VerifiedSession,
    authorization: Zeroizing<String>,
    expiry: u64,
}

pub struct LoopbackClient {
    address: SocketAddr,
    login: Option<Login>,
    grants: HashMap<Collection, Consent>,
}

impl sealed::Authority for LoopbackClient {}
impl OutboxAuthority for LoopbackClient {
    fn confirm(&self, session: &VerifiedSession, grant: &Consent) -> Result<(), Refusal> {
        if self.session()? != session
            || &grant.0.session != session
            || !self
                .grants
                .get(&grant.0.collection)
                .is_some_and(|g| Arc::ptr_eq(&g.0, &grant.0))
        {
            return Err(Refusal::ConsentRequired);
        }
        Ok(())
    }
}

impl LoopbackClient {
    // Only the private harness can attach a session, before the server takes
    // ownership of its store. No owner, device, role or tenant comes from JSON.
    #[cfg(test)]
    pub(in crate::sync) fn from_fixture(
        address: SocketAddr,
        issuer: &Store,
        authorization: &str,
    ) -> Result<Self, Refusal> {
        if address.ip() != Ipv4Addr::LOCALHOST || address.port() == 0 {
            return Err(Refusal::Invalid);
        }
        let session = issuer.authenticate(&[authorization])?;
        let expiry = issuer
            .sessions
            .get(&session.session_id)
            .ok_or(Refusal::Unverified)?
            .expiry;
        Ok(Self {
            address,
            login: Some(Login {
                session,
                expiry,
                authorization: Zeroizing::new(authorization.to_owned()),
            }),
            grants: HashMap::new(),
        })
    }

    fn active(&self) -> Result<&Login, Refusal> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| Refusal::Unverified)?
            .as_secs();
        self.login
            .as_ref()
            .filter(|l| now < l.expiry)
            .ok_or(Refusal::Unverified)
    }

    pub fn session(&self) -> Result<&VerifiedSession, Refusal> {
        Ok(&self.active()?.session)
    }

    pub fn sign_out(&mut self) {
        self.grants.clear();
        self.login = None;
    }

    pub fn opt_in(&mut self, collection: Collection) -> Result<Consent, Refusal> {
        self.grants.remove(&collection);
        let result = self.post(
            collection,
            CONSENT,
            &Choice {
                collection,
                enabled: true,
            },
        )?;
        let generation = result["generation"]
            .as_u64()
            .filter(|n| *n > 0)
            .ok_or(Refusal::Invalid)?;
        if result["enabled"] != true {
            return Err(Refusal::Invalid);
        }
        let grant = Consent(Arc::new(Binding {
            generation,
            collection,
            session: self.session()?.clone(),
        }));
        self.grants.insert(collection, grant.clone());
        Ok(grant)
    }

    pub fn revoke(&mut self, collection: Collection) -> Result<(), Refusal> {
        // Local refusal is immediate even when remote revocation is unconfirmed.
        self.grants.remove(&collection);
        let result = self.post(
            collection,
            CONSENT,
            &Choice {
                collection,
                enabled: false,
            },
        )?;
        if result["enabled"] != false {
            return Err(Refusal::Invalid);
        }
        Ok(())
    }

    pub fn pull(
        &mut self,
        reader: &Reader,
        grant: &Consent,
        target: &Target,
    ) -> Result<Option<Record>, Refusal> {
        self.confirm(self.session()?, grant)?;
        let expected = Store::key(reader, grant, target)?;
        let collection = grant.0.collection;
        let mut result = self.post(
            collection,
            PULL,
            &Pull {
                generation: grant.0.generation,
                collection,
                target: target.clone(),
            },
        )?;
        let raw = result.get_mut("record").ok_or(Refusal::Invalid)?.take();
        let row: Option<Record> = serde_json::from_value(raw).map_err(|_| Refusal::Invalid)?;
        if let Some(r) = &row {
            if r.revision == 0
                || Store::key(reader, grant, &r.target)? != expected
                || match &r.change {
                    None => collection == Collection::Position,
                    Some(change) => {
                        change.collection() != collection || change.deleted() || !change.valid()
                    }
                }
            {
                return Err(Refusal::Invalid);
            }
        }
        Ok(row)
    }

    fn post(
        &mut self,
        collection: Collection,
        path: &str,
        body: &impl Serialize,
    ) -> Result<Value, Refusal> {
        let (code, mut response) =
            exchange(self.address, &self.active()?.authorization, path, body)?;
        self.active()?;
        if response["api"] != crate::API {
            return Err(Refusal::Invalid);
        }
        match code {
            200 if response["schema"] == SCHEMA && response["result"].is_object() => {
                Ok(response["result"].take())
            }
            401 => {
                self.sign_out();
                Err(Refusal::Unverified)
            }
            403 => {
                self.grants.remove(&collection);
                Err(Refusal::ConsentRequired)
            }
            409 if response["error"] == "operation_reused" => Err(Refusal::IdReused),
            409 if response["error"] == "conflict" => Err(Refusal::Conflict {
                current_revision: response["current_revision"]
                    .as_u64()
                    .ok_or(Refusal::Invalid)?,
            }),
            503 => Err(Refusal::Storage),
            _ => Err(Refusal::Invalid),
        }
    }
}

impl PendingReview<'_> {
    pub fn submit_loopback(self, client: &mut LoopbackClient) -> Result<Ack, Refusal> {
        self.0.check(client, client.session()?)?;
        let grant = &self.0.queue.grant.0;
        let request = Push {
            generation: grant.generation,
            mutation: self.mutation().clone(),
        };
        let mut result = client.post(grant.collection, PUSH, &request)?;
        let ack: Ack =
            serde_json::from_value(result["ack"].take()).map_err(|_| Refusal::Invalid)?;
        if Some(ack.revision) != request.mutation.base_revision.checked_add(1)
            || ack.deleted != request.mutation.change.deleted()
        {
            return Err(Refusal::Invalid);
        }
        self.0.queue.pending.pop_front();
        self.finish(request.mutation, ack)
    }
}

// Same bounded, single-response framing as the native church client.
// Only the fixture's numeric loopback socket can receive the synthetic bearer.
fn exchange(
    addr: SocketAddr,
    auth: &str,
    path: &str,
    data: &impl Serialize,
) -> Result<(u16, Value), Refusal> {
    if !crate::sync::http::PATHS.contains(&path) {return Err(Refusal::Invalid);}
    exchange_frame(addr,auth,path,data,131072)
}

// Fixed private church route only, no arbitrary path or widening of personal
// sync's existing allowlist. Existing schedule snapshots are bounded to 1 MiB.
#[cfg(feature="church-pilot")]
pub(in crate::sync) fn exchange_church_sermons(addr:SocketAddr,auth:&str,data:&impl Serialize)->Result<(u16,Value),Refusal>{
    exchange_frame(addr,auth,crate::sync::pilot::SERMONS,data,1024*1024+16384)
}
fn exchange_frame(addr:SocketAddr,auth:&str,path:&str,data:&impl Serialize,max_response:usize)->Result<(u16,Value),Refusal>{
    if addr.ip()!=Ipv4Addr::LOCALHOST||addr.port()==0||
        auth.strip_prefix("Bearer ").is_none_or(|s|s.len()!=64||!s.bytes().all(|c|c.is_ascii_hexdigit())){
        return Err(Refusal::Invalid);
    }
    let payload = Zeroizing::new(serde_json::to_vec(data).map_err(|_| Refusal::Invalid)?);
    if payload.len() > 65536 {
        return Err(Refusal::Invalid);
    }
    let headers=Zeroizing::new(format!("POST {path} HTTP/1.1\r\nHost: {addr}\r\nOrigin: http://{addr}\r\nAuthorization: {auth}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",payload.len()));
    let timeout = Duration::from_secs(5);
    let mut stream = TcpStream::connect_timeout(&addr, timeout).map_err(|_| Refusal::Storage)?;
    let mut buf = Zeroizing::new(Vec::new());
    stream
        .set_read_timeout(Some(timeout))
        .and_then(|_| stream.set_write_timeout(Some(timeout)))
        .and_then(|_| stream.write_all(headers.as_bytes()))
        .and_then(|_| stream.write_all(&payload))
        .and_then(|_| stream.take((max_response+1) as u64).read_to_end(&mut buf))
        .map_err(|_| Refusal::Storage)?;
    if buf.len() > max_response {
        return Err(Refusal::Invalid);
    }
    let split = buf
        .windows(4)
        .position(|b| b == b"\r\n\r\n")
        .filter(|n| *n <= 16384)
        .ok_or(Refusal::Invalid)?;
    let mut lines = std::str::from_utf8(&buf[..split])
        .map_err(|_| Refusal::Invalid)?
        .split("\r\n");
    let code = lines
        .next()
        .and_then(|l| l.strip_prefix("HTTP/1.1 "))
        .and_then(|s| s.split_whitespace().next())
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or(Refusal::Invalid)?;
    let mut length = None;
    let mut json = false;
    for line in lines {
        let (key, v) = line.split_once(':').ok_or(Refusal::Invalid)?;
        match key.to_ascii_lowercase().as_str() {
            "transfer-encoding" => return Err(Refusal::Invalid),
            "content-length" => {
                if length.is_some() || !v.trim().bytes().all(|b| b.is_ascii_digit()) {
                    return Err(Refusal::Invalid);
                }
                length = Some(v.trim().parse::<usize>().map_err(|_| Refusal::Invalid)?);
            }
            "content-type" => {
                if json || !v.trim().eq_ignore_ascii_case("application/json") {
                    return Err(Refusal::Invalid);
                }
                json = true;
            }
            _ => {}
        }
    }
    let body = &buf[split + 4..];
    if !json || length != Some(body.len()) {
        return Err(Refusal::Invalid);
    }
    Ok((
        code,
        serde_json::from_slice(body).map_err(|_| Refusal::Invalid)?,
    ))
}
