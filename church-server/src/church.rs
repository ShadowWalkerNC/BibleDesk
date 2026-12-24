//! Domain-only church membership fixture. No HTTP endpoints, disk, credentials,
//! raw tokens, authentication implementation or private study data.
use std::collections::BTreeMap;

const MAX_INVITE_TTL_SECS: u64 = 7 * 24 * 60 * 60;
#[derive(
    Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize, serde::Deserialize,
)]
pub struct ChurchId(pub u128);
#[derive(
    Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize, serde::Deserialize,
)]
pub struct AccountId(pub u128);
#[derive(Copy, Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Role {
    Owner,
    Admin,
    Publisher,
    Member,
}
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Denied {
    Unavailable,
    Invalid,
}
type Result<T> = std::result::Result<T, Denied>;

/// Adapter-only identity proof: a future trusted authenticator verifies the
/// actual session before minting this. The domain never trusts client claims.
pub struct VerifiedAccount {
    id: AccountId,
}
impl VerifiedAccount {
    pub(crate) fn account_id(&self) -> AccountId { self.id }
    #[allow(dead_code)] // No production authenticator yet.
    pub(crate) fn from_verified_session(id: AccountId) -> Result<Self> {
        if id.0 == 0 {
            return Err(Denied::Invalid);
        }
        Ok(Self { id })
    }
}
/// Separate ownership verification; a logged-in user alone does not establish
/// church authority. Only a future reviewed proof adapter can construct this.
pub struct VerifiedChurchOwner {
    account: AccountId,
    church: ChurchId,
}
impl VerifiedChurchOwner {
    #[allow(dead_code)] // No production ownership verifier yet.
    pub(crate) fn from_verified_authority(
        actor: &VerifiedAccount,
        church: ChurchId,
    ) -> Result<Self> {
        if church.0 == 0 {
            return Err(Denied::Invalid);
        }
        Ok(Self {
            account: actor.id,
            church,
        })
    }
}
/// Digest of a high-entropy raw invite, produced only by a future trusted
/// cryptographic adapter. Never derive from an untrusted client-provided hash.
/// No Debug, serialization or returned digest.
#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd, serde::Serialize, serde::Deserialize)]
pub struct InviteDigest([u8; 32]);
impl InviteDigest {
    #[allow(dead_code)]
    pub(crate) fn from_trusted_digest(bytes: [u8; 32]) -> Result<Self> {
        if bytes == [0; 32] {
            return Err(Denied::Invalid);
        }
        Ok(Self(bytes))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChurchView {
    pub id: ChurchId,
    pub name: String,
    pub role: Option<Role>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvitePreview {
    pub church: ChurchId,
    pub role: Role,
    pub expires_at: u64,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Membership {
    role: Role,
    active: bool,
}
#[derive(PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum InviteStatus {
    Pending,
    Redeemed,
    Revoked,
}
#[derive(serde::Serialize, serde::Deserialize)]
struct Invite {
    church: ChurchId,
    issuer: AccountId,
    audience: AccountId,
    role: Role,
    issued_at: u64,
    expires_at: u64,
    status: InviteStatus,
}
#[derive(serde::Serialize, serde::Deserialize)]
struct Church {
    name: String,
    published: bool,
    #[serde(with = "crate::map_pairs")]
    members: BTreeMap<AccountId, Membership>,
}
impl Church {
    fn role(&self, account: AccountId) -> Option<Role> {
        self.members
            .get(&account)
            .filter(|m| m.active)
            .map(|m| m.role)
    }
}

/// Fixture repository. All mutation methods require an exclusive mutable
/// reference. For a database this boundary must be a transaction with unique
/// digest and composite church/account constraints, not a read-then-write pair.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Directory {
    #[serde(with = "crate::map_pairs")]
    churches: BTreeMap<ChurchId, Church>,
    #[serde(with = "crate::map_pairs")]
    invites: BTreeMap<InviteDigest, Invite>,
}
impl Directory {
    pub(crate) fn church_ids(&self) -> std::collections::BTreeSet<ChurchId> {
        self.churches.keys().copied().collect()
    }
    // Backup/recovery checks historical memberships without requiring them active.
    pub(crate) fn has_church_record(&self, id: ChurchId) -> bool { self.churches.contains_key(&id) }
    pub(crate) fn has_membership_record(&self, church: ChurchId, account: AccountId) -> bool {
        self.churches.get(&church).is_some_and(|c|c.members.contains_key(&account))
    }
    pub(crate) fn valid_backup(&self, accounts: &std::collections::BTreeSet<AccountId>) -> bool {
        self.churches.iter().all(|(id,c)| id.0!=0 && !c.name.trim().is_empty()
            && c.name.chars().count()<=120 && !c.name.chars().any(char::is_control)
            && c.members.keys().all(|a|accounts.contains(a))
            && c.members.values().filter(|m|m.role==Role::Owner&&m.active).count()==1)
            && self.invites.iter().all(|(digest,i)| digest.0!=[0;32]
                && self.has_membership_record(i.church,i.issuer) && accounts.contains(&i.audience)
                && i.role!=Role::Owner && i.expires_at>i.issued_at
                && i.expires_at-i.issued_at<=MAX_INVITE_TTL_SECS)
    }
    pub(crate) fn revoke_pending_for_restore(&mut self) {
        for invite in self.invites.values_mut() {
            if invite.status==InviteStatus::Pending { invite.status=InviteStatus::Revoked; }
        }
    }
    pub fn create_church(
        &mut self,
        actor: &VerifiedAccount,
        proof: VerifiedChurchOwner,
        name: &str,
    ) -> Result<ChurchId> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 120 || name.chars().any(char::is_control) {
            return Err(Denied::Invalid);
        }
        if actor.id != proof.account || self.churches.contains_key(&proof.church) {
            return Err(Denied::Unavailable);
        }
        let mut members = BTreeMap::new();
        members.insert(
            actor.id,
            Membership {
                role: Role::Owner,
                active: true,
            },
        );
        self.churches.insert(
            proof.church,
            Church {
                name: name.to_owned(),
                published: false,
                members,
            },
        );
        Ok(proof.church)
    }
    pub fn set_published(
        &mut self,
        actor: &VerifiedAccount,
        id: ChurchId,
        published: bool,
    ) -> Result<()> {
        let church = self.churches.get_mut(&id).ok_or(Denied::Unavailable)?;
        if church.role(actor.id) != Some(Role::Owner) {
            return Err(Denied::Unavailable);
        }
        church.published = published;
        Ok(())
    }
    /// Public view is minimal. An authenticated visitor gets no private church
    /// metadata until a current membership exists; public visibility is explicit.
    pub fn view(&self, actor: Option<&VerifiedAccount>, id: ChurchId) -> Result<ChurchView> {
        let church = self.churches.get(&id).ok_or(Denied::Unavailable)?;
        let role = actor.and_then(|a| church.role(a.id));
        if role.is_none() && !church.published {
            return Err(Denied::Unavailable);
        }
        Ok(ChurchView {
            id,
            name: church.name.clone(),
            role,
        })
    }
    pub fn role(&self, actor: &VerifiedAccount, id: ChurchId) -> Result<Role> {
        self.churches
            .get(&id)
            .and_then(|c| c.role(actor.id))
            .ok_or(Denied::Unavailable)
    }
    /// Discover only current memberships of this verified account. The cursor never
    /// exposes a nonmember church, even when a caller supplies a guessed identifier.
    pub fn memberships(
        &self,
        actor: &VerifiedAccount,
        after: Option<ChurchId>,
        limit: usize,
    ) -> Result<(Vec<ChurchView>, Option<ChurchId>)> {
        if limit == 0 || limit > 100 {
            return Err(Denied::Invalid);
        }
        let lower = after.map_or(std::ops::Bound::Unbounded, std::ops::Bound::Excluded);
        let mut entries: Vec<_> = self.churches.range((lower, std::ops::Bound::Unbounded))
            .filter_map(|(id, church)| church.role(actor.id).map(|role| ChurchView {
                id: *id, name: church.name.clone(), role: Some(role),
            }))
            .take(limit + 1).collect();
        let has_more = entries.len() > limit;
        if has_more { entries.pop(); }
        let next = has_more.then(|| entries.last().expect("nonzero limit").id);
        Ok((entries, next))
    }
    pub(crate) fn has_current_membership(&self, church: ChurchId, account: AccountId) -> bool {
        self.churches.get(&church).and_then(|c| c.role(account)).is_some()
    }
    pub fn can_publish(&self, actor: &VerifiedAccount, id: ChurchId) -> bool {
        matches!(self.role(actor, id), Ok(Role::Owner | Role::Publisher))
    }
    fn allowed_invite_role(issuer: Role, role: Role) -> bool {
        match issuer {
            Role::Owner => matches!(role, Role::Admin | Role::Publisher | Role::Member),
            Role::Admin => role == Role::Member,
            _ => false,
        }
    }
    /// Caller retains raw invite in its delivery adapter, never here. Audience
    /// is a verified account ID selected by the issuer; anonymous redemption,
    /// role escalation and impersonation are impossible via the domain API.
    pub fn issue_invite(
        &mut self,
        actor: &VerifiedAccount,
        church: ChurchId,
        audience: AccountId,
        role: Role,
        digest: InviteDigest,
        now: u64,
        expires_at: u64,
    ) -> Result<()> {
        let c = self.churches.get(&church).ok_or(Denied::Unavailable)?;
        if audience.0 == 0 || expires_at <= now || expires_at - now > MAX_INVITE_TTL_SECS {
            return Err(Denied::Invalid);
        }
        let issuer = c.role(actor.id).ok_or(Denied::Unavailable)?;
        if !Self::allowed_invite_role(issuer, role)
            || c.role(audience).is_some()
            || self.invites.contains_key(&digest)
        {
            return Err(Denied::Unavailable);
        }
        self.invites.insert(
            digest,
            Invite {
                church,
                issuer: actor.id,
                audience,
                role,
                issued_at: now,
                expires_at,
                status: InviteStatus::Pending,
            },
        );
        Ok(())
    }
    /// Uniform denial for invalid, expired, wrong-audience, wrong-tenant or used
    /// invites. Caller previews the actual server-scoped role before acceptance.
    pub fn preview_invite(
        &self,
        actor: &VerifiedAccount,
        church: ChurchId,
        digest: InviteDigest,
        now: u64,
    ) -> Result<InvitePreview> {
        let i = self.invites.get(&digest).ok_or(Denied::Unavailable)?;
        let c = self.churches.get(&church).ok_or(Denied::Unavailable)?;
        if i.church != church
            || i.audience != actor.id
            || i.status != InviteStatus::Pending
            || now < i.issued_at
            || now >= i.expires_at
            || c.role(actor.id).is_some()
            || !c
                .role(i.issuer)
                .is_some_and(|r| Self::allowed_invite_role(r, i.role))
        {
            return Err(Denied::Unavailable);
        }
        Ok(InvitePreview {
            church,
            role: i.role,
            expires_at: i.expires_at,
        })
    }
    pub fn redeem_invite(
        &mut self,
        actor: &VerifiedAccount,
        church: ChurchId,
        digest: InviteDigest,
        now: u64,
        accepted: bool,
    ) -> Result<Role> {
        if !accepted {
            return Err(Denied::Unavailable);
        }
        let p = self.preview_invite(actor, church, digest, now)?;
        let i = self
            .invites
            .get_mut(&digest)
            .expect("validated under exclusive mutation");
        let c = self
            .churches
            .get_mut(&church)
            .expect("validated under exclusive mutation");
        c.members.insert(
            actor.id,
            Membership {
                role: p.role,
                active: true,
            },
        );
        i.status = InviteStatus::Redeemed;
        Ok(p.role)
    }
    pub fn decline_invite(
        &mut self,
        actor: &VerifiedAccount,
        church: ChurchId,
        digest: InviteDigest,
        now: u64,
    ) -> Result<()> {
        self.preview_invite(actor, church, digest, now)?;
        self.invites
            .get_mut(&digest)
            .expect("validated under exclusive mutation")
            .status = InviteStatus::Revoked;
        Ok(())
    }
    pub fn revoke_invite(
        &mut self,
        actor: &VerifiedAccount,
        church: ChurchId,
        digest: InviteDigest,
    ) -> Result<()> {
        let r = self.role(actor, church)?;
        let i = self.invites.get_mut(&digest).ok_or(Denied::Unavailable)?;
        if i.church != church
            || i.status != InviteStatus::Pending
            || !(r == Role::Owner || (r == Role::Admin && i.issuer == actor.id))
        {
            return Err(Denied::Unavailable);
        }
        i.status = InviteStatus::Revoked;
        Ok(())
    }
    pub fn revoke_member(
        &mut self,
        actor: &VerifiedAccount,
        church: ChurchId,
        target: AccountId,
    ) -> Result<()> {
        let c = self.churches.get_mut(&church).ok_or(Denied::Unavailable)?;
        let role = c.role(actor.id).ok_or(Denied::Unavailable)?;
        let target_role = c.role(target).ok_or(Denied::Unavailable)?;
        if target_role == Role::Owner
            || !(role == Role::Owner || (role == Role::Admin && target_role == Role::Member))
        {
            return Err(Denied::Unavailable);
        }
        c.members.get_mut(&target).expect("known active").active = false;
        // Disable pending invites both issued by and addressed to revoked
        // account. A fresh explicit invitation is needed if rejoining later.
        for invite in self.invites.values_mut() {
            if invite.church == church
                && invite.status == InviteStatus::Pending
                && (invite.issuer == target || invite.audience == target)
            {
                invite.status = InviteStatus::Revoked;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn actor(id: u128) -> VerifiedAccount {
        VerifiedAccount::from_verified_session(AccountId(id)).unwrap()
    }
    fn digest(n: u8) -> InviteDigest {
        InviteDigest::from_trusted_digest([n; 32]).unwrap()
    }
    fn fixture() -> (
        Directory,
        VerifiedAccount,
        VerifiedAccount,
        ChurchId,
        ChurchId,
    ) {
        let (o1, o2, c1, c2) = (actor(1), actor(2), ChurchId(101), ChurchId(202));
        let mut d = Directory::default();
        d.create_church(
            &o1,
            VerifiedChurchOwner::from_verified_authority(&o1, c1).unwrap(),
            "Fixture A",
        )
        .unwrap();
        d.create_church(
            &o2,
            VerifiedChurchOwner::from_verified_authority(&o2, c2).unwrap(),
            "Fixture B",
        )
        .unwrap();
        (d, o1, o2, c1, c2)
    }
    fn join(
        d: &mut Directory,
        o: &VerifiedAccount,
        a: &VerifiedAccount,
        c: ChurchId,
        role: Role,
        n: u8,
    ) {
        d.issue_invite(o, c, a.id, role, digest(n), 100, 200)
            .unwrap();
        assert_eq!(d.redeem_invite(a, c, digest(n), 101, true), Ok(role));
    }
    #[test]
    fn guest_published_only_and_verified_owner() {
        let (mut d, o1, o2, c1, c2) = fixture();
        assert_eq!(d.view(None, c1), Err(Denied::Unavailable));
        assert_eq!(d.view(Some(&o2), c1), Err(Denied::Unavailable));
        assert_eq!(
            d.create_church(
                &o2,
                VerifiedChurchOwner::from_verified_authority(&o1, ChurchId(303)).unwrap(),
                "No"
            ),
            Err(Denied::Unavailable)
        );
        assert_eq!(d.set_published(&o2, c1, true), Err(Denied::Unavailable));
        d.set_published(&o1, c1, true).unwrap();
        assert_eq!(d.view(None, c1).unwrap().role, None);
        assert_eq!(d.view(Some(&o2), c1).unwrap().role, None);
        assert_eq!(d.view(Some(&o1), c1).unwrap().role, Some(Role::Owner));
        assert_eq!(d.view(None, c2), Err(Denied::Unavailable));
        d.set_published(&o1, c1, false).unwrap();
        assert_eq!(d.view(None, c1), Err(Denied::Unavailable));
    }
    #[test]
    fn invite_scope_expiry_replay_and_decline() {
        let (mut d, o1, _o2, c1, c2) = fixture();
        let (m, other) = (actor(3), actor(4));
        assert_eq!(
            d.issue_invite(&o1, c1, m.id, Role::Owner, digest(1), 100, 200),
            Err(Denied::Unavailable)
        );
        assert_eq!(
            d.issue_invite(
                &o1,
                c1,
                m.id,
                Role::Member,
                digest(1),
                100,
                100 + MAX_INVITE_TTL_SECS + 1
            ),
            Err(Denied::Invalid)
        );
        d.issue_invite(&o1, c1, m.id, Role::Member, digest(1), 100, 200)
            .unwrap();
        assert_eq!(
            d.preview_invite(&m, c1, digest(1), 99),
            Err(Denied::Unavailable)
        );
        assert_eq!(
            d.preview_invite(&m, c1, digest(1), 200),
            Err(Denied::Unavailable)
        );
        assert_eq!(
            d.preview_invite(&other, c1, digest(1), 101),
            Err(Denied::Unavailable)
        );
        assert_eq!(
            d.redeem_invite(&m, c2, digest(1), 101, true),
            Err(Denied::Unavailable)
        );
        assert_eq!(d.role(&m, c1), Err(Denied::Unavailable));
        assert_eq!(
            d.preview_invite(&m, c1, digest(1), 101).unwrap().role,
            Role::Member
        );
        assert_eq!(
            d.redeem_invite(&m, c1, digest(1), 101, true),
            Ok(Role::Member)
        );
        assert_eq!(
            d.redeem_invite(&m, c1, digest(1), 102, true),
            Err(Denied::Unavailable)
        );
        d.issue_invite(&o1, c1, other.id, Role::Member, digest(2), 100, 200)
            .unwrap();
        assert_eq!(
            d.redeem_invite(&other, c1, digest(2), 102, false),
            Err(Denied::Unavailable)
        );
        assert!(d.preview_invite(&other, c1, digest(2), 102).is_ok());
        assert_eq!(d.decline_invite(&other, c1, digest(2), 102), Ok(()));
        assert_eq!(
            d.redeem_invite(&other, c1, digest(2), 103, true),
            Err(Denied::Unavailable)
        );
    }
    #[test]
    fn role_guards_revocation_and_tenant_independence() {
        let (mut d, o1, o2, c1, c2) = fixture();
        let (admin, member, publisher, other) = (actor(3), actor(4), actor(5), actor(6));
        join(&mut d, &o1, &admin, c1, Role::Admin, 1);
        join(&mut d, &admin, &member, c1, Role::Member, 2);
        join(&mut d, &o1, &publisher, c1, Role::Publisher, 3);
        join(&mut d, &o2, &member, c2, Role::Member, 4);
        assert!(!d.can_publish(&member, c1));
        assert!(d.can_publish(&publisher, c1));
        assert_eq!(
            d.issue_invite(&admin, c1, other.id, Role::Admin, digest(5), 100, 200),
            Err(Denied::Unavailable)
        );
        assert_eq!(
            d.issue_invite(&member, c1, other.id, Role::Member, digest(5), 100, 200),
            Err(Denied::Unavailable)
        );
        assert_eq!(d.revoke_member(&admin, c1, o1.id), Err(Denied::Unavailable));
        assert_eq!(
            d.revoke_member(&admin, c1, publisher.id),
            Err(Denied::Unavailable)
        );
        assert_eq!(
            d.revoke_member(&o2, c1, member.id),
            Err(Denied::Unavailable)
        );
        d.issue_invite(&admin, c1, other.id, Role::Member, digest(5), 100, 200)
            .unwrap();
        d.revoke_member(&o1, c1, admin.id).unwrap();
        assert_eq!(
            d.redeem_invite(&other, c1, digest(5), 101, true),
            Err(Denied::Unavailable)
        );
        assert_eq!(d.role(&admin, c1), Err(Denied::Unavailable));
        d.revoke_member(&o1, c1, member.id).unwrap();
        assert_eq!(d.role(&member, c1), Err(Denied::Unavailable));
        assert_eq!(d.role(&member, c2), Ok(Role::Member));
        d.revoke_member(&o1, c1, publisher.id).unwrap();
        assert!(!d.can_publish(&publisher, c1));
        // Old digest cannot be reused even after revocation.
        assert_eq!(
            d.issue_invite(&o1, c1, member.id, Role::Member, digest(2), 100, 200),
            Err(Denied::Unavailable)
        );
        join(&mut d, &o1, &member, c1, Role::Member, 6);
    }
    #[test]
    fn pending_invite_revocation() {
        let (mut d, o1, o2, c1, c2) = fixture();
        let m = actor(3);
        d.issue_invite(&o1, c1, m.id, Role::Member, digest(1), 100, 200)
            .unwrap();
        assert_eq!(
            d.revoke_invite(&o2, c2, digest(1)),
            Err(Denied::Unavailable)
        );
        assert_eq!(d.revoke_invite(&m, c1, digest(1)), Err(Denied::Unavailable));
        d.revoke_invite(&o1, c1, digest(1)).unwrap();
        assert_eq!(
            d.redeem_invite(&m, c1, digest(1), 101, true),
            Err(Denied::Unavailable)
        );
    }
    #[test]
    fn concurrent_redemption_serializes_one_winner_in_fixture() {
        use std::sync::{Arc, Barrier, Mutex};
        use std::thread;
        let (mut d, o1, _o2, c1, _c2) = fixture();
        d.issue_invite(&o1, c1, AccountId(3), Role::Member, digest(1), 100, 200)
            .unwrap();
        let d = Arc::new(Mutex::new(d));
        let b = Arc::new(Barrier::new(2));
        let handles: Vec<_> = (0..2)
            .map(|_| {
                let (d, b) = (Arc::clone(&d), Arc::clone(&b));
                thread::spawn(move || {
                    b.wait();
                    d.lock()
                        .unwrap()
                        .redeem_invite(&actor(3), c1, digest(1), 101, true)
                })
            })
            .collect();
        let wins = handles
            .into_iter()
            .map(|t| t.join().unwrap())
            .filter(|r| *r == Ok(Role::Member))
            .count();
        assert_eq!(wins, 1);
        assert_eq!(d.lock().unwrap().role(&actor(3), c1), Ok(Role::Member));
    }
}
