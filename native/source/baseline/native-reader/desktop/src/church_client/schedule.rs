use super::{hex, val};
use serde_json::{json, Value};
use std::collections::BTreeSet;

const MIN: i64 = -2_208_988_800;
const MAX: i64 = 4_133_980_799;
const PAGE: u64 = 20;
const INVALID: &str = "Enter YYYY-MM-DD HH:MM UTC (optional :SS), between 1900 and 2100.";
fn leap(y: i64) -> bool {
    y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)
}
fn year_days(y: i64) -> i64 {
    if leap(y) {
        366
    } else {
        365
    }
}
fn month_days(y: i64, m: i64) -> i64 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap(y) => 29,
        2 => 28,
        _ => 0,
    }
}
fn digits(s: &str, n: usize) -> Option<i64> {
    (s.len() == n && s.bytes().all(|x| x.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
}

/// Explicit UTC only; no OS locale/DST or inferred timezone. The bounded
/// 1900–2100 range needs no date library, only Gregorian month lengths.
pub fn parse_date(input: &str) -> Result<Option<i64>, &'static str> {
    let input = input.trim();
    if input.is_empty() {
        return Ok(None);
    }
    let (date, time) = input
        .strip_suffix(" UTC")
        .and_then(|s| s.split_once(' '))
        .ok_or(INVALID)?;
    let d: Vec<_> = date.split('-').collect();
    let t: Vec<_> = time.split(':').collect();
    if d.len() != 3 || !(t.len() == 2 || t.len() == 3) {
        return Err(INVALID);
    }
    let (y, m, day) = (
        digits(d[0], 4).ok_or(INVALID)?,
        digits(d[1], 2).ok_or(INVALID)?,
        digits(d[2], 2).ok_or(INVALID)?,
    );
    let (h, min, sec) = (
        digits(t[0], 2).ok_or(INVALID)?,
        digits(t[1], 2).ok_or(INVALID)?,
        if t.len() == 3 {
            digits(t[2], 2).ok_or(INVALID)?
        } else {
            0
        },
    );
    if !(1900..=2100).contains(&y)
        || !(1..=month_days(y, m)).contains(&day)
        || h > 23
        || min > 59
        || sec > 59
    {
        return Err(INVALID);
    }
    let before = if y >= 1970 {
        (1970..y).map(year_days).sum::<i64>()
    } else {
        -(y..1970).map(year_days).sum::<i64>()
    };
    let days = before + (1..m).map(|month| month_days(y, month)).sum::<i64>() + day - 1;
    let seconds = days * 86400 + h * 3600 + min * 60 + sec;
    if !(MIN..=MAX).contains(&seconds) {
        return Err(INVALID);
    }
    Ok(Some(seconds))
}
pub fn format_date(seconds: i64) -> Option<String> {
    if !(MIN..=MAX).contains(&seconds) {
        return None;
    }
    let mut days = seconds.div_euclid(86400);
    let time = seconds.rem_euclid(86400);
    let mut y = 1970;
    while days < 0 {
        y -= 1;
        days += year_days(y);
    }
    while days >= year_days(y) {
        days -= year_days(y);
        y += 1;
    }
    let mut m = 1;
    while days >= month_days(y, m) {
        days -= month_days(y, m);
        m += 1;
    }
    Some(format!(
        "{y:04}-{m:02}-{:02} {:02}:{:02}:{:02} UTC",
        days + 1,
        time / 3600,
        time % 3600 / 60,
        time % 60
    ))
}
pub fn entry_date(v: &Value) -> Result<Option<i64>, &'static str> {
    let value = v
        .get("scheduled_at")
        .ok_or("Missing event metadata. Use the matching v33 or newer Church service.")?;
    if value.is_null() {
        return Ok(None);
    }
    let at = value
        .as_i64()
        .filter(|n| (MIN..=MAX).contains(n))
        .ok_or("Invalid event date from the Church service.")?;
    if val(v, "kind") != "Sermon" {
        return Err("Unexpected event date on a non-sermon.");
    }
    Ok(Some(at))
}
pub fn label(v: &Value) -> Option<String> {
    entry_date(v).ok().flatten().and_then(format_date)
}
pub fn edit_change(
    kind: &str,
    input: &str,
    original: Option<i64>,
) -> Result<Option<Value>, &'static str> {
    if kind != "Sermon" {
        return Ok(None);
    }
    let at = parse_date(input)?;
    if at == original {
        return Ok(None);
    }
    Ok(Some(match at {
        Some(at) => json!({"mode":"set","at":at}),
        None => json!({"mode":"clear"}),
    }))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Upcoming,
    Past,
    Unscheduled,
    Other,
}
impl Category {
    pub const ALL: [Self; 4] = [Self::Upcoming, Self::Past, Self::Unscheduled, Self::Other];
    pub fn key(self) -> &'static str {
        match self {
            Self::Upcoming => "Upcoming",
            Self::Past => "Past",
            Self::Unscheduled => "Unscheduled",
            Self::Other => "Other",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Upcoming => "Upcoming sermons",
            Self::Past => "Past sermons",
            Self::Unscheduled => "Undated sermons",
            Self::Other => "Announcements and devotionals",
        }
    }
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.key() == key)
    }
    fn index(self) -> usize {
        self as usize
    }
}
#[derive(Default)]
struct Section {
    entries: Vec<Value>,
    next: Option<u64>,
}
#[derive(Default)]
pub struct Feed {
    sections: [Section; 4],
    as_of: Option<i64>,
}
impl Feed {
    pub fn clear(&mut self) {
        *self = Self::default()
    }
    pub fn loaded(&self) -> bool {
        self.as_of.is_some()
    }
    pub fn is_empty(&self) -> bool {
        self.sections.iter().all(|s| s.entries.is_empty())
    }
    pub fn entries(&self, c: Category) -> &[Value] {
        &self.sections[c.index()].entries
    }
    pub fn has_more(&self, c: Category) -> bool {
        self.sections[c.index()].next.is_some()
    }
    pub fn as_of_text(&self) -> Option<String> {
        self.as_of.and_then(format_date)
    }
    pub fn contains_revision(&self, a: &Value) -> bool {
        self.sections.iter().any(|s| {
            s.entries
                .iter()
                .any(|e| val(e, "id") == val(a, "id") && e["revision"] == a["revision"])
        })
    }
    pub fn initial_request(church: &str) -> Value {
        json!({"action":"scheduled_feed","church":church,"limit":PAGE})
    }
    pub fn more_request(&self, church: &str, c: Category) -> Option<Value> {
        Some(
            json!({"action":"scheduled_feed","church":church,"category":c.key(),"offset":self.sections[c.index()].next?,"limit":PAGE,"as_of_utc":self.as_of?}),
        )
    }
    fn parse_page(
        c: Category,
        as_of: i64,
        v: &Value,
        offset: u64,
    ) -> Result<Section, &'static str> {
        let entries = v["entries"]
            .as_array()
            .filter(|a| a.len() <= PAGE as usize)
            .ok_or("Invalid scheduled-feed page.")?;
        let next = match v.get("next_offset") {
            Some(Value::Null) => None,
            Some(n) => Some(
                n.as_u64()
                    .filter(|x| *x == offset + PAGE && *x <= 100_000)
                    .ok_or("Invalid scheduled-feed cursor.")?,
            ),
            None => return Err("Missing scheduled-feed cursor."),
        };
        if next.is_some() && entries.len() != PAGE as usize {
            return Err("Incomplete scheduled-feed page.");
        }
        let mut seen = BTreeSet::new();
        for e in entries {
            if !hex(val(e, "id"), 32)
                || !seen.insert(val(e, "id"))
                || val(e, "title").trim().is_empty()
                || e["revision"].as_u64().is_none_or(|r| r == 0)
            {
                return Err("Invalid scheduled-feed entry.");
            }
            let date = entry_date(e)?;
            let expected = match (val(e, "kind"), date) {
                ("Sermon", Some(at)) if at >= as_of => Category::Upcoming,
                ("Sermon", Some(_)) => Category::Past,
                ("Sermon", None) => Category::Unscheduled,
                ("Announcement" | "Devotional", None) => Category::Other,
                _ => return Err("Invalid scheduled-feed kind."),
            };
            if expected != c {
                return Err("Scheduled-feed category mismatch. Refresh before continuing.");
            }
        }
        Ok(Section {
            entries: entries.clone(),
            next,
        })
    }
    pub fn apply(&mut self, v: &Value) -> Result<(), &'static str> {
        let as_of = v["as_of_utc"]
            .as_i64()
            .filter(|x| format_date(*x).is_some())
            .ok_or("Invalid UTC feed snapshot.")?;
        let mut replacement = Self::default();
        replacement.as_of = Some(as_of);
        let mut seen = BTreeSet::new();
        for c in Category::ALL {
            let page = Self::parse_page(c, as_of, &v["sections"][c.key()], 0)?;
            if page
                .entries
                .iter()
                .any(|e| !seen.insert(val(e, "id").to_owned()))
            {
                return Err("Repeated publication in scheduled feed.");
            }
            replacement.sections[c.index()] = page;
        }
        *self = replacement;
        Ok(())
    }
    pub fn append(&mut self, c: Category, v: &Value) -> Result<(), &'static str> {
        let as_of = self.as_of.ok_or("Refresh the feed first.")?;
        if v["as_of_utc"].as_i64() != Some(as_of) {
            return Err("Feed snapshot changed. Refresh before loading more.");
        }
        let offset = self.sections[c.index()]
            .next
            .ok_or("No further feed page.")?;
        let page = Self::parse_page(c, as_of, v, offset)?;
        // Mutations between pages can shift offsets. Fail closed rather than
        // silently skipping/repeating items; refresh to establish new snapshot.
        if page.entries.iter().any(|e| {
            self.sections
                .iter()
                .any(|s| s.entries.iter().any(|old| val(old, "id") == val(e, "id")))
        }) {
            return Err("Feed changed while paging. Refresh before loading more.");
        }
        let section = &mut self.sections[c.index()];
        section.entries.extend(page.entries);
        section.next = page.next;
        Ok(())
    }
}

#[test]
fn church_utc_event_format_and_edit() {
    for (text, stamp) in [
        ("1900-01-01 00:00 UTC", MIN),
        ("1969-12-31 23:59:59 UTC", -1),
        ("1970-01-01 00:00 UTC", 0),
        ("2027-01-01 00:30 UTC", 1798763400),
        ("2100-12-31 23:59:59 UTC", MAX),
    ] {
        assert_eq!(parse_date(text), Ok(Some(stamp)));
        assert_eq!(parse_date(&format_date(stamp).unwrap()), Ok(Some(stamp)));
    }
    assert!(parse_date("2000-02-29 23:59 UTC").is_ok());
    for bad in [
        "1900-02-29 12:00 UTC",
        "2100-02-29 12:00 UTC",
        "2027-04-31 12:00 UTC",
        "2027-01-01 24:00 UTC",
        "2027-01-01 00:60 UTC",
        "2027-01-01 00:00:60 UTC",
        "2027-01-01 12:00",
        "2027-1-01 12:00 UTC",
        "1899-12-31 12:00 UTC",
        "2101-01-01 12:00 UTC",
    ] {
        assert!(parse_date(bad).is_err(), "{bad}");
    }
    assert_eq!(parse_date(""), Ok(None));
    assert!(format_date(MAX + 1).is_none());
    assert!(format_date(MIN - 1).is_none());
    assert_eq!(
        edit_change("Sermon", "2027-01-01 00:30:00 UTC", Some(1798763400)),
        Ok(None)
    );
    assert_eq!(
        edit_change("Sermon", "", Some(1798763400)),
        Ok(Some(json!({"mode":"clear"})))
    );
    assert_eq!(
        edit_change("Sermon", "2027-01-01 00:30 UTC", None),
        Ok(Some(json!({"mode":"set","at":1798763400})))
    );
    assert!(entry_date(&json!({"kind":"Sermon"})).is_err());
    assert!(entry_date(&json!({"kind":"Announcement","scheduled_at":0})).is_err());
}
#[test]
fn church_scheduled_feed_validation() {
    let now = 1798763400;
    let item = |id: u64, kind: &str, at: Option<i64>| json!({"id":format!("{id:032x}"),"kind":kind,"title":"Synthetic","revision":1,"scheduled_at":at});
    let empty = json!({"entries":[],"next_offset":null});
    let good = json!({"as_of_utc":now,"sections":{"Upcoming":{"entries":[item(1,"Sermon",Some(now))],"next_offset":null},"Past":{"entries":[item(2,"Sermon",Some(now-1))],"next_offset":null},"Unscheduled":{"entries":[item(3,"Sermon",None)],"next_offset":null},"Other":{"entries":[item(4,"Announcement",None)],"next_offset":null}}});
    let mut f = Feed::default();
    assert!(f.apply(&good).is_ok());
    assert_eq!(f.entries(Category::Upcoming).len(), 1);
    assert!(f.contains_revision(&item(2, "Sermon", Some(now - 1))));
    let mut wrong = good.clone();
    wrong["sections"]["Past"]["entries"][0]["scheduled_at"] = json!(now);
    assert!(f.apply(&wrong).is_err());
    let mut duplicate = good.clone();
    duplicate["sections"]["Other"]["entries"][0]["id"] = json!(format!("{:032x}", 1));
    assert!(f.apply(&duplicate).is_err());
    let many = (1..=20)
        .map(|i| item(i, "Sermon", Some(now + i as i64)))
        .collect::<Vec<_>>();
    let first = json!({"as_of_utc":now,"sections":{"Upcoming":{"entries":many,"next_offset":20},"Past":empty,"Unscheduled":empty,"Other":empty}});
    assert!(f.apply(&first).is_ok());
    let req = f.more_request("fixture", Category::Upcoming).unwrap();
    assert_eq!(req["offset"], 20);
    assert_eq!(req["as_of_utc"], now);
    assert!(f
        .append(
            Category::Upcoming,
            &json!({"as_of_utc":now+1,"entries":[],"next_offset":null})
        )
        .is_err());
    assert!(f
        .append(
            Category::Upcoming,
            &json!({"as_of_utc":now,"entries":[item(1,"Sermon",Some(now+1))],"next_offset":null})
        )
        .is_err());
    assert!(f
        .append(
            Category::Upcoming,
            &json!({"as_of_utc":now,"entries":[item(21,"Sermon",Some(now+21))],"next_offset":null})
        )
        .is_ok());
    assert_eq!(f.entries(Category::Upcoming).len(), 21);
    assert!(!f.has_more(Category::Upcoming));
    f.clear();
    assert!(!f.loaded() && f.is_empty());
}
