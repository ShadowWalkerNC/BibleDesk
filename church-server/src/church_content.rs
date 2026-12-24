//! In-memory church publication domain. No HTTP, account authentication, local private
//! study access, external publishing, or persistence. The trusted service must hold
//! directory and content mutation together in a transaction before deployment.
use crate::church::{ChurchId, Denied, Directory, VerifiedAccount};
use std::collections::BTreeMap;

#[derive(
    Copy, Clone, Debug, PartialEq, Eq, Ord, PartialOrd, serde::Serialize, serde::Deserialize,
)]
pub struct ContentId(pub u128);
#[derive(Copy, Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    Sermon,
    Devotional,
    Announcement,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Status {
    Draft,
    Published,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Entry {
    pub church: ChurchId,
    pub id: ContentId,
    pub kind: Kind,
    pub title: String,
    pub body: String,
    pub revision: u64,
    pub status: Status,
    // Event date only; never a publish trigger. Old stored entries default undated.
    #[serde(default)]
    pub scheduled_at: Option<i64>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub id: ContentId,
    pub kind: Kind,
    pub title: String,
    pub revision: u64,
    pub scheduled_at: Option<i64>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub entries: Vec<Summary>,
    pub next_after: Option<ContentId>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum ScheduleEdit {
    Preserve,
    Set { at: i64 },
    Clear,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
pub enum FeedCategory {
    Upcoming,
    Past,
    Unscheduled,
    Other,
}
pub struct ScheduledPage {
    pub entries: Vec<Summary>,
    pub next_offset: Option<usize>,
}
// UTC range 1900-01-01 through 2100-12-31, inclusive, signed Unix seconds.
const MIN_EVENT: i64 = -2_208_988_800;
const MAX_EVENT: i64 = 4_133_980_799;
fn valid_schedule(kind: Kind, at: Option<i64>) -> bool {
    at.is_none_or(|t| kind == Kind::Sermon && (MIN_EVENT..=MAX_EVENT).contains(&t))
}
fn category(entry: &Entry, now: i64) -> FeedCategory {
    if entry.kind != Kind::Sermon {
        return FeedCategory::Other;
    }
    match entry.scheduled_at {
        None => FeedCategory::Unscheduled,
        Some(at) if at >= now => FeedCategory::Upcoming,
        Some(_) => FeedCategory::Past,
    }
}
fn summary(v: &Entry) -> Summary {
    Summary {
        id: v.id,
        kind: v.kind,
        title: v.title.clone(),
        revision: v.revision,
        scheduled_at: v.scheduled_at,
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ContentError {
    Unavailable,
    Invalid,
    Conflict,
}
type Result<T> = std::result::Result<T, ContentError>;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Publications {
    #[serde(with = "crate::map_pairs")]
    entries: BTreeMap<(ChurchId, ContentId), Entry>,
}

fn valid_text(title: &str, body: &str) -> bool {
    !title.trim().is_empty()
        && title.chars().count() <= 160
        && !title.chars().any(char::is_control)
        && !body.trim().is_empty()
        && body.len() <= 128 * 1024
        && !body
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t' && c != '\r')
}
fn require_publish(dir: &Directory, actor: &VerifiedAccount, church: ChurchId) -> Result<()> {
    if dir.can_publish(actor, church) {
        Ok(())
    } else {
        Err(ContentError::Unavailable)
    }
}
fn require_member(dir: &Directory, actor: &VerifiedAccount, church: ChurchId) -> Result<()> {
    dir.role(actor, church)
        .map(|_| ())
        .map_err(|_: Denied| ContentError::Unavailable)
}

impl Publications {
    pub(crate) fn has_record(&self,church:ChurchId,id:ContentId)->bool {
        self.entries.contains_key(&(church,id))
    }
    pub(crate) fn valid_backup(&self,dir:&Directory)->bool {
        self.entries.iter().all(|((church,id),e)| id.0!=0 && dir.has_church_record(*church)
            && e.church==*church && e.id==*id && e.revision>0
            && valid_text(&e.title,&e.body) && valid_schedule(e.kind,e.scheduled_at))
    }
    pub fn create_draft(
        &mut self,
        dir: &Directory,
        actor: &VerifiedAccount,
        church: ChurchId,
        id: ContentId,
        kind: Kind,
        title: &str,
        body: &str,
    ) -> Result<u64> {
        self.create_scheduled_draft(dir, actor, church, id, kind, title, body, None)
    }
    pub fn create_scheduled_draft(
        &mut self,
        dir: &Directory,
        actor: &VerifiedAccount,
        church: ChurchId,
        id: ContentId,
        kind: Kind,
        title: &str,
        body: &str,
        scheduled_at: Option<i64>,
    ) -> Result<u64> {
        require_publish(dir, actor, church)?;
        if id.0 == 0 || !valid_text(title, body) || !valid_schedule(kind, scheduled_at) {
            return Err(ContentError::Invalid);
        }
        if self.entries.contains_key(&(church, id)) {
            return Err(ContentError::Conflict);
        }
        self.entries.insert(
            (church, id),
            Entry {
                church,
                id,
                kind,
                title: title.trim().to_owned(),
                body: body.to_owned(),
                revision: 1,
                status: Status::Draft,
                scheduled_at,
            },
        );
        Ok(1)
    }
    pub fn preview(
        &self,
        dir: &Directory,
        actor: &VerifiedAccount,
        church: ChurchId,
        id: ContentId,
    ) -> Result<Entry> {
        require_publish(dir, actor, church)?;
        self.entries
            .get(&(church, id))
            .cloned()
            .ok_or(ContentError::Unavailable)
    }
    pub fn edit_draft(
        &mut self,
        dir: &Directory,
        actor: &VerifiedAccount,
        church: ChurchId,
        id: ContentId,
        expected: u64,
        title: &str,
        body: &str,
    ) -> Result<u64> {
        self.edit_scheduled_draft(
            dir,
            actor,
            church,
            id,
            expected,
            title,
            body,
            ScheduleEdit::Preserve,
        )
    }
    pub fn edit_scheduled_draft(
        &mut self,
        dir: &Directory,
        actor: &VerifiedAccount,
        church: ChurchId,
        id: ContentId,
        expected: u64,
        title: &str,
        body: &str,
        schedule: ScheduleEdit,
    ) -> Result<u64> {
        require_publish(dir, actor, church)?;
        if !valid_text(title, body) {
            return Err(ContentError::Invalid);
        }
        let item = self
            .entries
            .get_mut(&(church, id))
            .ok_or(ContentError::Unavailable)?;
        if item.revision != expected || item.status != Status::Draft {
            return Err(ContentError::Conflict);
        }
        let scheduled_at = match schedule {
            ScheduleEdit::Preserve => item.scheduled_at,
            ScheduleEdit::Set { at } => Some(at),
            ScheduleEdit::Clear if item.kind == Kind::Sermon => None,
            ScheduleEdit::Clear => return Err(ContentError::Invalid),
        };
        if !valid_schedule(item.kind, scheduled_at) {
            return Err(ContentError::Invalid);
        }
        let next = item.revision.checked_add(1).ok_or(ContentError::Conflict)?;
        item.title = title.trim().to_owned();
        item.body = body.to_owned();
        item.scheduled_at = scheduled_at;
        item.revision = next;
        Ok(next)
    }
    pub fn set_published(
        &mut self,
        dir: &Directory,
        actor: &VerifiedAccount,
        church: ChurchId,
        id: ContentId,
        expected: u64,
        published: bool,
    ) -> Result<u64> {
        require_publish(dir, actor, church)?;
        let item = self
            .entries
            .get_mut(&(church, id))
            .ok_or(ContentError::Unavailable)?;
        if item.revision != expected {
            return Err(ContentError::Conflict);
        }
        let next_status = if published {
            Status::Published
        } else {
            Status::Draft
        };
        if item.status == next_status {
            return Err(ContentError::Conflict);
        }
        let next = item.revision.checked_add(1).ok_or(ContentError::Conflict)?;
        item.status = next_status;
        item.revision = next;
        Ok(next)
    }
    pub fn read_published(
        &self,
        dir: &Directory,
        actor: &VerifiedAccount,
        church: ChurchId,
        id: ContentId,
    ) -> Result<Entry> {
        require_member(dir, actor, church)?;
        self.entries
            .get(&(church, id))
            .filter(|v| v.status == Status::Published)
            .cloned()
            .ok_or(ContentError::Unavailable)
    }
    /// Membership is checked before any list is returned; listings do not expose drafts.
    pub fn list_published(
        &self,
        dir: &Directory,
        actor: &VerifiedAccount,
        church: ChurchId,
        after: Option<ContentId>,
        limit: usize,
    ) -> Result<Page> {
        require_member(dir, actor, church)?;
        self.list_by_status(church, after, limit, Status::Published)
    }

    /// Draft discovery uses the same current role gate as preview and edit.
    /// Owner/publisher may see authorized church drafts, never another church.
    pub fn list_drafts(
        &self,
        dir: &Directory,
        actor: &VerifiedAccount,
        church: ChurchId,
        after: Option<ContentId>,
        limit: usize,
    ) -> Result<Page> {
        require_publish(dir, actor, church)?;
        self.list_by_status(church, after, limit, Status::Draft)
    }

    /// Schedule categorization is a query over already-published entries only.
    /// Upcoming includes the exact current second; passing the date cannot publish a draft.
    pub fn scheduled_feed(
        &self,
        dir: &Directory,
        actor: &VerifiedAccount,
        church: ChurchId,
        filter: FeedCategory,
        now: i64,
        offset: usize,
        limit: usize,
    ) -> Result<ScheduledPage> {
        require_member(dir, actor, church)?;
        if limit == 0 || limit > 100 || offset > 100_000 {
            return Err(ContentError::Invalid);
        }
        // ponytail: local review sorts one tenant's published reference list;
        // normalized SQL indexes/cursors replace this before production scale.
        let mut matches: Vec<_> = self
            .entries
            .range((church, ContentId(0))..=(church, ContentId(u128::MAX)))
            .filter_map(|(_, e)| {
                (e.status == Status::Published && category(e, now) == filter).then_some(e)
            })
            .collect();
        match filter {
            FeedCategory::Upcoming => matches.sort_by_key(|e| (e.scheduled_at, e.id)),
            FeedCategory::Past => {
                matches.sort_by_key(|e| (std::cmp::Reverse(e.scheduled_at), e.id))
            }
            _ => {}
        }
        let mut entries: Vec<_> = matches
            .into_iter()
            .skip(offset)
            .take(limit + 1)
            .map(summary)
            .collect();
        let more = entries.len() > limit;
        if more {
            entries.pop();
        }
        Ok(ScheduledPage {
            entries,
            next_offset: more.then_some(offset + limit),
        })
    }

    fn list_by_status(
        &self,
        church: ChurchId,
        after: Option<ContentId>,
        limit: usize,
        status: Status,
    ) -> Result<Page> {
        if limit == 0 || limit > 100 {
            return Err(ContentError::Invalid);
        }
        let lower = match after {
            Some(id) => std::ops::Bound::Excluded((church, id)),
            None => std::ops::Bound::Included((church, ContentId(0))),
        };
        let upper = std::ops::Bound::Included((church, ContentId(u128::MAX)));
        let mut entries: Vec<Summary> = self
            .entries
            .range((lower, upper))
            .filter(|(_, v)| v.status == status)
            .take(limit + 1)
            .map(|(_, v)| summary(v))
            .collect();
        let more = entries.len() > limit;
        if more {
            entries.pop();
        }
        let next_after = if more {
            entries.last().map(|v| v.id)
        } else {
            None
        };
        Ok(Page {
            entries,
            next_after,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::church::{AccountId, InviteDigest, Role, VerifiedChurchOwner};
    fn account(id: u128) -> VerifiedAccount {
        VerifiedAccount::from_verified_session(AccountId(id)).unwrap()
    }
    fn setup() -> (
        Directory,
        VerifiedAccount,
        VerifiedAccount,
        VerifiedAccount,
        VerifiedAccount,
        ChurchId,
        ChurchId,
    ) {
        let (owner, pastor, member, outsider) = (account(1), account(2), account(3), account(4));
        let (a, b) = (ChurchId(101), ChurchId(202));
        let mut d = Directory::default();
        d.create_church(
            &owner,
            VerifiedChurchOwner::from_verified_authority(&owner, a).unwrap(),
            "Fixture A",
        )
        .unwrap();
        d.create_church(
            &outsider,
            VerifiedChurchOwner::from_verified_authority(&outsider, b).unwrap(),
            "Fixture B",
        )
        .unwrap();
        for (recipient, id, role, key) in [
            (&pastor, 2u128, Role::Publisher, 1u8),
            (&member, 3u128, Role::Member, 2u8),
        ] {
            let digest = InviteDigest::from_trusted_digest([key; 32]).unwrap();
            d.issue_invite(&owner, a, AccountId(id), role, digest, 100, 200)
                .unwrap();
            assert_eq!(d.redeem_invite(recipient, a, digest, 101, true), Ok(role));
        }
        (d, owner, pastor, member, outsider, a, b)
    }
    #[test]
    fn pastor_to_member_publish_with_tenant_isolation_and_revocation() {
        let (mut d, owner, pastor, member, outsider, a, b) = setup();
        let mut s = Publications::default();
        let id = ContentId(1);
        assert_eq!(
            s.create_draft(&d, &member, a, id, Kind::Sermon, "Fixture", "Example"),
            Err(ContentError::Unavailable)
        );
        assert_eq!(
            s.create_draft(
                &d,
                &pastor,
                a,
                id,
                Kind::Sermon,
                "First",
                "Synthetic sermon"
            ),
            Ok(1)
        );
        assert_eq!(
            s.read_published(&d, &member, a, id),
            Err(ContentError::Unavailable)
        );
        assert!(s
            .list_published(&d, &member, a, None, 10)
            .unwrap()
            .entries
            .is_empty());
        assert_eq!(s.preview(&d, &pastor, a, id).unwrap().status, Status::Draft);
        assert_eq!(s.set_published(&d, &pastor, a, id, 1, true), Ok(2));
        assert_eq!(s.read_published(&d, &member, a, id).unwrap().title, "First");
        assert_eq!(
            s.list_published(&d, &member, a, None, 10)
                .unwrap()
                .entries
                .len(),
            1
        );
        assert_eq!(
            s.read_published(&d, &outsider, a, id),
            Err(ContentError::Unavailable)
        );
        assert_eq!(
            s.preview(&d, &pastor, b, id),
            Err(ContentError::Unavailable)
        );
        assert_eq!(
            s.set_published(&d, &member, a, id, 2, false),
            Err(ContentError::Unavailable)
        );
        d.revoke_member(&owner, a, AccountId(3)).unwrap();
        assert_eq!(
            s.read_published(&d, &member, a, id),
            Err(ContentError::Unavailable)
        );
        d.revoke_member(&owner, a, AccountId(2)).unwrap();
        assert_eq!(
            s.set_published(&d, &pastor, a, id, 2, false),
            Err(ContentError::Unavailable)
        );
        assert_eq!(
            s.preview(&d, &owner, a, id).unwrap().status,
            Status::Published
        );
    }
    #[test]
    fn revision_guard_publish_unpublish_and_duplicate_ids_across_churches() {
        let (d, owner, pastor, member, outsider, a, b) = setup();
        let mut s = Publications::default();
        let id = ContentId(5);
        assert_eq!(
            s.create_draft(&d, &owner, a, id, Kind::Devotional, "One", "Fixture"),
            Ok(1)
        );
        assert_eq!(
            s.create_draft(&d, &outsider, b, id, Kind::Announcement, "Two", "Fixture B"),
            Ok(1)
        );
        assert_eq!(s.set_published(&d, &pastor, a, id, 1, true), Ok(2));
        assert_eq!(
            s.edit_draft(&d, &pastor, a, id, 2, "Edited", "Body"),
            Err(ContentError::Conflict)
        );
        assert_eq!(
            s.set_published(&d, &pastor, a, id, 1, false),
            Err(ContentError::Conflict)
        );
        assert_eq!(s.set_published(&d, &pastor, a, id, 2, false), Ok(3));
        assert_eq!(
            s.read_published(&d, &member, a, id),
            Err(ContentError::Unavailable)
        );
        assert_eq!(s.edit_draft(&d, &pastor, a, id, 3, "Edited", "Body"), Ok(4));
        assert_eq!(s.set_published(&d, &pastor, a, id, 4, true), Ok(5));
        assert_eq!(
            s.read_published(&d, &member, a, id).unwrap().title,
            "Edited"
        );
        assert_eq!(s.preview(&d, &outsider, b, id).unwrap().title, "Two");
    }
    #[test]
    fn list_is_bounded_and_member_scope_is_rechecked() {
        let (mut d, owner, pastor, member, outsider, a, b) = setup();
        let admin = account(5);
        let digest = InviteDigest::from_trusted_digest([5; 32]).unwrap();
        d.issue_invite(&owner, a, AccountId(5), Role::Admin, digest, 100, 200)
            .unwrap();
        assert_eq!(
            d.redeem_invite(&admin, a, digest, 101, true),
            Ok(Role::Admin)
        );
        let mut s = Publications::default();
        for id in [1, 2, 3] {
            assert_eq!(
                s.create_draft(
                    &d,
                    &pastor,
                    a,
                    ContentId(id),
                    Kind::Sermon,
                    "Fixture",
                    "Body"
                ),
                Ok(1)
            );
            if id != 2 {
                assert_eq!(
                    s.set_published(&d, &pastor, a, ContentId(id), 1, true),
                    Ok(2)
                );
            }
        }
        assert_eq!(
            s.create_draft(
                &d,
                &admin,
                a,
                ContentId(4),
                Kind::Announcement,
                "No",
                "Body"
            ),
            Err(ContentError::Unavailable)
        );
        assert_eq!(
            s.list_published(&d, &outsider, a, None, 1),
            Err(ContentError::Unavailable)
        );
        assert_eq!(
            s.list_published(&d, &member, a, None, 101),
            Err(ContentError::Invalid)
        );
        let first = s.list_published(&d, &member, a, None, 1).unwrap();
        assert_eq!(first.entries[0].id, ContentId(1));
        assert_eq!(first.next_after, Some(ContentId(1)));
        let second = s
            .list_published(&d, &member, a, first.next_after, 1)
            .unwrap();
        assert_eq!(second.entries[0].id, ContentId(3));
        assert_eq!(second.next_after, None);
        assert!(s
            .list_published(&d, &outsider, b, None, 10)
            .unwrap()
            .entries
            .is_empty());
        d.revoke_member(&owner, a, AccountId(3)).unwrap();
        assert_eq!(
            s.list_published(&d, &member, a, None, 1),
            Err(ContentError::Unavailable)
        );
    }
}
