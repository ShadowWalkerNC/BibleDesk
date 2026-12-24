use crate::church::{AccountId, ChurchId, Directory, Role, VerifiedAccount};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Debug, Serialize, Deserialize)]
pub struct GroupId(pub u128);
#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Debug, Serialize, Deserialize)]
pub struct PrayerId(pub u128);
#[derive(Clone, Copy, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub enum Scope {
    Church,
    Group(GroupId),
}
#[derive(Clone, Copy, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub enum PrayerStatus {
    Active,
    Answered,
}

#[derive(Debug)]
pub enum CommunityError {
    Unavailable,
    Invalid,
    Conflict,
}
type Result<T> = std::result::Result<T, CommunityError>;
use CommunityError::{Conflict, Invalid, Unavailable};

#[derive(Serialize, Deserialize)]
struct Group {
    name: String,
    members: BTreeSet<AccountId>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Prayer {
    pub id: PrayerId,
    author: AccountId,
    pub scope: Scope,
    pub title: String,
    pub body: String,
    pub country: Option<String>,
    pub status: PrayerStatus,
    pub archived: bool,
    pub revision: u64,
}
impl Prayer {
    pub fn is_author(&self, actor: &VerifiedAccount) -> bool {
        self.author == actor.account_id()
    }
}
pub struct GroupView {
    pub id: GroupId,
    pub name: String,
    pub is_member: bool,
    pub can_manage: bool,
}
#[derive(Default, Serialize, Deserialize)]
pub struct Community {
    #[serde(with = "crate::map_pairs")]
    groups: BTreeMap<(ChurchId, GroupId), Group>,
    #[serde(with = "crate::map_pairs")]
    prayers: BTreeMap<(ChurchId, PrayerId), Prayer>,
}
fn member(dir: &Directory, actor: &VerifiedAccount, church: ChurchId) -> Result<Role> {
    dir.role(actor, church).map_err(|_| Unavailable)
}
fn manager(dir: &Directory, actor: &VerifiedAccount, church: ChurchId) -> Result<()> {
    if matches!(member(dir, actor, church)?, Role::Owner | Role::Admin) {
        Ok(())
    } else {
        Err(Unavailable)
    }
}
fn name(s: &str, max: usize) -> Result<String> {
    let s = s.trim();
    if s.is_empty() || s.chars().count() > max || s.chars().any(char::is_control) {
        return Err(Invalid);
    }
    Ok(s.to_owned())
}
fn body(s: &str) -> Result<String> {
    let s = s.trim();
    if s.is_empty()
        || s.len() > 4096
        || s.chars()
            .any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t')
    {
        return Err(Invalid);
    }
    Ok(s.to_owned())
}
fn country(s: Option<&str>) -> Result<Option<String>> {
    let Some(s) = s.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    // Country code format only; no inferred location, coordinates, map or verification.
    if s.len() != 2 || !s.bytes().all(|b| b.is_ascii_alphabetic()) {
        return Err(Invalid);
    }
    Ok(Some(s.to_ascii_uppercase()))
}
impl Community {
    pub(crate) fn is_empty(&self)->bool { self.groups.is_empty() && self.prayers.is_empty() }
    pub(crate) fn split(self)->BTreeMap<ChurchId,Self>{
        let mut out:BTreeMap<ChurchId,Self>=BTreeMap::new();
        for ((church,id),group) in self.groups {out.entry(church).or_default().groups.insert((church,id),group);}
        for ((church,id),prayer) in self.prayers {out.entry(church).or_default().prayers.insert((church,id),prayer);}
        out
    }
    pub(crate) fn valid_all_partitions(&self,dir:&Directory)->bool {
        self.valid_backup(dir) && self.groups.iter().all(|((church,_),group)|
            group.members.iter().all(|a|dir.has_current_membership(*church,*a)))
    }
    pub(crate) fn valid_partition(&self,church:ChurchId,dir:&Directory)->bool {
        dir.has_church_record(church)
            && self.groups.keys().all(|(c,_)|*c==church)
            && self.prayers.keys().all(|(c,_)|*c==church)
            && self.groups.values().all(|g|g.members.iter().all(|a|dir.has_current_membership(church,*a)))
            && self.valid_backup(dir)
    }
    pub(crate) fn join_partition(&mut self,church:ChurchId,other:Self,dir:&Directory)->bool{
        if !other.valid_partition(church,dir)
            || other.groups.keys().any(|k|self.groups.contains_key(k))
            || other.prayers.keys().any(|k|self.prayers.contains_key(k)){return false;}
        self.groups.extend(other.groups);
        self.prayers.extend(other.prayers);
        true
    }
    pub(crate) fn valid_backup(&self,dir:&Directory)->bool {
        self.groups.iter().all(|((church,id),g)| id.0!=0 && dir.has_church_record(*church)
            && name(&g.name,100).is_ok() && g.members.len()<=500
            && g.members.iter().all(|a|dir.has_membership_record(*church,*a)))
            && self.prayers.iter().all(|((church,id),p)| id.0!=0 && p.id==*id
                && p.revision>0 && dir.has_membership_record(*church,p.author)
                && name(&p.title,120).is_ok() && body(&p.body).is_ok()
                && country(p.country.as_deref()).is_ok()
                && match p.scope { Scope::Church=>true,Scope::Group(g)=>self.groups.contains_key(&(*church,g)) })
    }
    pub fn create_group(
        &mut self,
        dir: &Directory,
        actor: &VerifiedAccount,
        church: ChurchId,
        id: GroupId,
        title: &str,
    ) -> Result<()> {
        manager(dir, actor, church)?;
        let title = name(title, 100)?;
        if id.0 == 0 {
            return Err(Invalid);
        }
        if self.groups.contains_key(&(church, id)) {
            return Err(Conflict);
        }
        // ponytail: local-review group cap prevents unbounded UI/list growth.
        if self.groups.keys().filter(|(c, _)| *c == church).count() >= 100 {
            return Err(Conflict);
        }
        let mut members = BTreeSet::new();
        members.insert(actor.account_id());
        self.groups.insert(
            (church, id),
            Group {
                name: title,
                members,
            },
        );
        Ok(())
    }
    pub fn groups(
        &self,
        dir: &Directory,
        actor: &VerifiedAccount,
        church: ChurchId,
    ) -> Result<Vec<GroupView>> {
        let can_manage = matches!(member(dir, actor, church)?, Role::Owner | Role::Admin);
        Ok(self
            .groups
            .range((church, GroupId(0))..=(church, GroupId(u128::MAX)))
            .filter_map(|((_, id), g)| {
                let is_member = g.members.contains(&actor.account_id());
                (is_member || can_manage).then(|| GroupView {
                    id: *id,
                    name: g.name.clone(),
                    is_member,
                    can_manage,
                })
            })
            .collect())
    }
    pub fn roster(
        &self,
        dir: &Directory,
        actor: &VerifiedAccount,
        church: ChurchId,
        group: GroupId,
    ) -> Result<Vec<AccountId>> {
        manager(dir, actor, church)?;
        let g = self.groups.get(&(church, group)).ok_or(Unavailable)?;
        Ok(g.members
            .iter()
            .copied()
            .filter(|id| dir.has_current_membership(church, *id))
            .collect())
    }
    pub fn set_group_member(
        &mut self,
        dir: &Directory,
        actor: &VerifiedAccount,
        church: ChurchId,
        group: GroupId,
        target: AccountId,
        add: bool,
    ) -> Result<()> {
        manager(dir, actor, church)?;
        let g = self.groups.get_mut(&(church, group)).ok_or(Unavailable)?;
        if !dir.has_current_membership(church, target) {
            return Err(Unavailable);
        }
        if add {
            if g.members.len() >= 500 && !g.members.contains(&target) {
                return Err(Conflict);
            }
            g.members.insert(target);
        } else {
            g.members.remove(&target);
        }
        Ok(())
    }
    pub fn revoke_church_member(&mut self, church: ChurchId, target: AccountId) {
        for ((id, _), g) in &mut self.groups {
            if *id == church {
                g.members.remove(&target);
            }
        }
    }
    fn may_view(
        &self,
        dir: &Directory,
        actor: &VerifiedAccount,
        church: ChurchId,
        scope: Scope,
    ) -> Result<()> {
        member(dir, actor, church)?;
        match scope {
            Scope::Church => Ok(()),
            Scope::Group(group) => {
                if self
                    .groups
                    .get(&(church, group))
                    .is_some_and(|g| g.members.contains(&actor.account_id()))
                {
                    Ok(())
                } else {
                    Err(Unavailable)
                }
            }
        }
    }
    pub fn create_prayer(
        &mut self,
        dir: &Directory,
        actor: &VerifiedAccount,
        church: ChurchId,
        id: PrayerId,
        scope: Scope,
        consent: bool,
        title: &str,
        text: &str,
        code: Option<&str>,
    ) -> Result<u64> {
        self.may_view(dir, actor, church, scope)?;
        if !consent || id.0 == 0 {
            return Err(Invalid);
        }
        if self.prayers.contains_key(&(church, id)) {
            return Err(Conflict);
        }
        let (title, body, country) = (name(title, 120)?, body(text)?, country(code)?);
        self.prayers.insert(
            (church, id),
            Prayer {
                id,
                author: actor.account_id(),
                scope,
                title,
                body,
                country,
                status: PrayerStatus::Active,
                archived: false,
                revision: 1,
            },
        );
        Ok(1)
    }
    pub fn prayer(
        &self,
        dir: &Directory,
        actor: &VerifiedAccount,
        church: ChurchId,
        id: PrayerId,
    ) -> Result<Prayer> {
        let p = self.prayers.get(&(church, id)).ok_or(Unavailable)?;
        self.may_view(dir, actor, church, p.scope)?;
        if p.archived && !p.is_author(actor) {
            return Err(Unavailable);
        }
        Ok(p.clone())
    }
    pub fn prayers(
        &self,
        dir: &Directory,
        actor: &VerifiedAccount,
        church: ChurchId,
        after: Option<PrayerId>,
        include_archived: bool,
    ) -> Result<(Vec<Prayer>, Option<PrayerId>)> {
        member(dir, actor, church)?;
        let lower = after.map_or(std::ops::Bound::Included((church, PrayerId(0))), |p| {
            std::ops::Bound::Excluded((church, p))
        });
        let upper = std::ops::Bound::Included((church, PrayerId(u128::MAX)));
        let mut entries: Vec<_> = self
            .prayers
            .range((lower, upper))
            .filter_map(|(_, p)| {
                if self.may_view(dir, actor, church, p.scope).is_err()
                    || p.archived && (!include_archived || !p.is_author(actor))
                {
                    None
                } else {
                    Some(p.clone())
                }
            })
            .take(101)
            .collect();
        let more = entries.len() > 100;
        if more {
            entries.pop();
        }
        let next = more.then(|| entries.last().expect("nonempty page").id);
        Ok((entries, next))
    }
    fn author_prayer(
        &mut self,
        dir: &Directory,
        actor: &VerifiedAccount,
        church: ChurchId,
        id: PrayerId,
        revision: u64,
    ) -> Result<&mut Prayer> {
        let p = self.prayer(dir, actor, church, id)?;
        if !p.is_author(actor) {
            return Err(Unavailable);
        }
        if p.revision != revision {
            return Err(Conflict);
        }
        self.prayers.get_mut(&(church, id)).ok_or(Unavailable)
    }
    pub fn edit_prayer(
        &mut self,
        dir: &Directory,
        actor: &VerifiedAccount,
        church: ChurchId,
        id: PrayerId,
        revision: u64,
        title: &str,
        text: &str,
        code: Option<&str>,
        status: PrayerStatus,
    ) -> Result<u64> {
        let p = self.author_prayer(dir, actor, church, id, revision)?;
        if p.archived {
            return Err(Conflict);
        }
        let (title, body, country) = (name(title, 120)?, body(text)?, country(code)?);
        let next = p.revision.checked_add(1).ok_or(Conflict)?;
        p.title = title;
        p.body = body;
        p.country = country;
        p.status = status;
        p.revision = next;
        Ok(next)
    }
    pub fn archive_prayer(
        &mut self,
        dir: &Directory,
        actor: &VerifiedAccount,
        church: ChurchId,
        id: PrayerId,
        revision: u64,
        archived: bool,
    ) -> Result<u64> {
        let p = self.author_prayer(dir, actor, church, id, revision)?;
        if p.archived == archived {
            return Err(Conflict);
        }
        let next = p.revision.checked_add(1).ok_or(Conflict)?;
        p.archived = archived;
        p.revision = next;
        Ok(next)
    }
}
