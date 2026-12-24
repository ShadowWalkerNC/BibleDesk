//! Local review only. Limit expensive authentication and synchronous DB work.
use std::{collections::{BTreeMap, VecDeque},sync::{Arc, atomic::{AtomicUsize, Ordering}},time::{Duration, Instant}};
use super::{Error, R};
use axum::http::StatusCode;

const WINDOW: Duration = Duration::from_secs(60);
const AUTH_LIMIT: usize = 32;
const REGISTER_LIMIT: usize = 12;
const USER_LIMIT: usize = 8;
const MAX_PENDING: usize = 4;

#[derive(Default)]
pub struct Throttle {
    auth: VecDeque<Instant>,
    registration: VecDeque<Instant>,
    users: BTreeMap<String, VecDeque<Instant>>,
}
fn prune(q: &mut VecDeque<Instant>, now: Instant) {
    while q.front().is_some_and(|t| now.saturating_duration_since(*t) >= WINDOW) {
        q.pop_front();
    }
}
fn limited() -> Error {
    Error(StatusCode::TOO_MANY_REQUESTS, "Too many sign-in or registration attempts. Wait a minute and try again.")
}
impl Throttle {
    pub fn admit(&mut self, user: String, register: bool, now: Instant) -> R<()> {
        prune(&mut self.auth,now);
        prune(&mut self.registration,now);
        self.users.retain(|_,q| {prune(q,now); !q.is_empty()});
        if self.auth.len() >= AUTH_LIMIT ||
            (register && self.registration.len() >= REGISTER_LIMIT) ||
            self.users.get(&user).is_some_and(|q| q.len() >= USER_LIMIT) {
            return Err(limited());
        }
        self.auth.push_back(now);
        if register { self.registration.push_back(now); }
        // Global admission bounds this map to AUTH_LIMIT entries per window.
        self.users.entry(user).or_default().push_back(now);
        Ok(())
    }
}
#[derive(Default)]
pub struct Gate(AtomicUsize);
pub struct Permit(Arc<Gate>);
impl Gate {
    pub fn acquire(self: &Arc<Self>) -> R<Permit> {
        self.acquire_with_limit(MAX_PENDING)
    }
    pub fn acquire_with_limit(self: &Arc<Self>, limit: usize) -> R<Permit> {
        let mut n=self.0.load(Ordering::Acquire);
        loop {
            if n>=limit {return Err(Error(StatusCode::SERVICE_UNAVAILABLE,"Church service is busy. Try again shortly."));}
            match self.0.compare_exchange_weak(n,n+1,Ordering::AcqRel,Ordering::Acquire) {
                Ok(_) => return Ok(Permit(self.clone())),
                Err(actual) => n=actual,
            }
        }
    }
}
impl Drop for Permit {
    fn drop(&mut self) { self.0.0.fetch_sub(1,Ordering::AcqRel); }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn account_limits_then_reset_without_extending_on_rejection() {
        let mut t=Throttle::default(); let now=Instant::now();
        for _ in 0..USER_LIMIT {t.admit("alice".into(),false,now).unwrap();}
        assert_eq!(t.admit("alice".into(),false,now+Duration::from_secs(59)).unwrap_err().0,StatusCode::TOO_MANY_REQUESTS);
        t.admit("bob".into(),false,now).unwrap();
        t.admit("alice".into(),false,now+WINDOW).unwrap();
        assert_eq!(t.users.len(),1);
    }
    #[test] fn distinct_user_flood_and_registration_cap() {
        let mut t=Throttle::default(); let now=Instant::now();
        for n in 0..REGISTER_LIMIT {t.admit(format!("register{n}"),true,now).unwrap();}
        assert_eq!(t.admit("extra".into(),true,now).unwrap_err().0,StatusCode::TOO_MANY_REQUESTS);
        for n in REGISTER_LIMIT..AUTH_LIMIT {t.admit(format!("login{n}"),false,now).unwrap();}
        for n in 0..1000 {assert!(t.admit(format!("flood{n}"),false,now).is_err());}
        assert_eq!(t.users.len(),AUTH_LIMIT);
        t.admit("new".into(),true,now+WINDOW).unwrap();
        assert_eq!(t.users.len(),1);
    }
    #[test] fn gate_rejects_and_releases() {
        let gate=Arc::new(Gate::default()); let mut held=Vec::new();
        for _ in 0..MAX_PENDING {held.push(gate.acquire().unwrap());}
        assert!(matches!(gate.acquire(),Err(Error(StatusCode::SERVICE_UNAVAILABLE,_))));
        held.pop(); held.push(gate.acquire().unwrap()); drop(held);
        assert_eq!(gate.0.load(Ordering::Relaxed),0);
        let two=vec![gate.acquire_with_limit(2).unwrap(),gate.acquire_with_limit(2).unwrap()];
        assert!(gate.acquire_with_limit(2).is_err());drop(two);
        assert!(gate.acquire_with_limit(2).is_ok());
    }
}
