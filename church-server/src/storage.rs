//! B1a: local account/session normalization, not whole-tenant storage or encryption.
use super::*;
use rusqlite::{params, Transaction, TransactionBehavior};
use serde::de::{MapAccess, Visitor};
use std::{fmt, marker::PhantomData};

const V1_TABLE: &str = "CREATE TABLE church_state (singleton INTEGER PRIMARY KEY CHECK(singleton=1), version INTEGER NOT NULL CHECK(version=1), state TEXT NOT NULL)";
const V2_TABLE: &str = "CREATE TABLE church_state (singleton INTEGER PRIMARY KEY CHECK(singleton=1), version INTEGER NOT NULL CHECK(version=2), state TEXT NOT NULL) STRICT";
const V3_TABLE:&str="CREATE TABLE church_state (singleton INTEGER PRIMARY KEY CHECK(singleton=1), version INTEGER NOT NULL CHECK(version=3), state TEXT NOT NULL) STRICT";
const COMMUNITY_TABLE:&str="CREATE TABLE church_community (church_id TEXT PRIMARY KEY NOT NULL CHECK(length(church_id)=32 AND church_id NOT GLOB '*[^0-9a-f]*' AND church_id!='00000000000000000000000000000000'), state TEXT NOT NULL) STRICT";
const ACCOUNT_TABLE: &str = "CREATE TABLE accounts (username TEXT PRIMARY KEY NOT NULL CHECK(length(username) BETWEEN 3 AND 60 AND username NOT GLOB '*[^a-z0-9._-]*'), account_id TEXT NOT NULL UNIQUE CHECK(length(account_id)=32 AND account_id NOT GLOB '*[^0-9a-f]*' AND account_id!='00000000000000000000000000000000'), password_hash TEXT NOT NULL CHECK(length(password_hash)>0), disabled INTEGER NOT NULL CHECK(disabled IN (0,1))) STRICT";
const SESSION_TABLE: &str = "CREATE TABLE sessions (digest TEXT PRIMARY KEY NOT NULL CHECK(length(digest)=64 AND digest NOT GLOB '*[^0-9a-f]*'), account_id TEXT NOT NULL REFERENCES accounts(account_id) ON DELETE RESTRICT, expires_at INTEGER NOT NULL CHECK(expires_at>=0)) STRICT";
const SESSION_INDEX: &str =
    "CREATE INDEX sessions_account_expiry ON sessions(account_id,expires_at)";
const LEGACY_TRIGGER: &str = "CREATE TRIGGER church_state_no_legacy_insert BEFORE INSERT ON church_state BEGIN SELECT RAISE(ABORT,'Unsupported database version'); END";
const NO_DELETE_TRIGGER: &str = "CREATE TRIGGER church_state_no_delete BEFORE DELETE ON church_state BEGIN SELECT RAISE(ABORT,'Unsupported database operation'); END";

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ContentState {
    directory: Directory,
    publications: Publications,
    community: Community,
    #[serde(with = "crate::map_pairs")]
    references: BTreeMap<(ChurchId, ContentId), VerseLink>,
}
// v3 normal requests only load this non-community global snapshot.
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct GlobalContent {
    directory: Directory,
    publications: Publications,
    #[serde(with = "crate::map_pairs")]
    references: BTreeMap<(ChurchId, ContentId), VerseLink>,
}
impl GlobalContent {
    fn from_store(s: Store) -> Self {
        Self {
            directory: s.directory,
            publications: s.publications,
            references: s.references,
        }
    }
    fn into_store(
        self,
        accounts: BTreeMap<String, Account>,
        sessions: BTreeMap<String, Session>,
    ) -> Store {
        Store {
            accounts,
            sessions,
            directory: self.directory,
            publications: self.publications,
            community: Community::default(),
            references: self.references,
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyStore {
    #[serde(deserialize_with = "unique_map")]
    accounts: BTreeMap<String, Account>,
    #[serde(deserialize_with = "unique_map")]
    sessions: BTreeMap<String, Session>,
    directory: Directory,
    publications: Publications,
    #[serde(default)]
    community: Community,
    #[serde(default, with = "crate::map_pairs")]
    references: BTreeMap<(ChurchId, ContentId), VerseLink>,
}
// Preserve typed u128 IDs; avoid intermediate JSON Value/f64 conversions. Reject duplicate raw auth keys.
fn unique_map<'de, D, V>(d: D) -> Result<BTreeMap<String, V>, D::Error>
where
    D: serde::Deserializer<'de>,
    V: Deserialize<'de>,
{
    struct Unique<V>(PhantomData<V>);
    impl<'de, V: Deserialize<'de>> Visitor<'de> for Unique<V> {
        type Value = BTreeMap<String, V>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("unique authentication records")
        }
        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut out = BTreeMap::new();
            while let Some((key, value)) = map.next_entry::<String, V>()? {
                if out.insert(key, value).is_some() {
                    return Err(serde::de::Error::custom("Duplicate authentication record"));
                }
            }
            Ok(out)
        }
    }
    d.deserialize_map(Unique(PhantomData))
}
impl LegacyStore {
    fn from_store(s: Store) -> Self {
        Self {
            accounts: s.accounts,
            sessions: s.sessions,
            directory: s.directory,
            publications: s.publications,
            community: s.community,
            references: s.references,
        }
    }
    fn into_store(self) -> Store {
        Store {
            accounts: self.accounts,
            sessions: self.sessions,
            directory: self.directory,
            publications: self.publications,
            community: self.community,
            references: self.references,
        }
    }
}
impl ContentState {
    fn from_store(s: Store) -> Self {
        Self {
            directory: s.directory,
            publications: s.publications,
            community: s.community,
            references: s.references,
        }
    }
    fn into_store(
        self,
        accounts: BTreeMap<String, Account>,
        sessions: BTreeMap<String, Session>,
    ) -> Store {
        Store {
            accounts,
            sessions,
            directory: self.directory,
            publications: self.publications,
            community: self.community,
            references: self.references,
        }
    }
}
fn canonical_hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn validate_account(name: &str, a: &Account) -> R<()> {
    if username(name).map_err(|_| internal())? != name || a.id.0 == 0 {
        return Err(internal());
    }
    let hash = PasswordHash::new(&a.hash).map_err(|_| internal())?;
    if hash.algorithm.as_str() != "scrypt" || hash.salt.is_none() || hash.version.is_some() {
        return Err(internal());
    }
    // v1 used the pinned crate's default scrypt cost. Corrupt PHC parameters must not amplify KDF work.
    let recommended = scrypt::Params::default();
    let parsed = scrypt::Params::try_from(&hash).map_err(|_| internal())?;
    if parsed.log_n() != recommended.log_n()
        || parsed.r() != recommended.r()
        || parsed.p() != recommended.p()
        || !hash
            .hash
            .as_ref()
            .is_some_and(|h| h.len() == scrypt::Params::RECOMMENDED_LEN)
    {
        return Err(internal());
    }
    Ok(())
}
fn validate_auth(
    accounts: &BTreeMap<String, Account>,
    sessions: &BTreeMap<String, Session>,
) -> R<()> {
    let mut ids = std::collections::BTreeSet::new();
    for (name, a) in accounts {
        validate_account(name, a)?;
        if !ids.insert(a.id.0) {
            return Err(internal());
        }
    }
    for (digest, s) in sessions {
        if !canonical_hex(digest, 64)
            || !ids.contains(&s.account.0)
            || i64::try_from(s.expiry).is_err()
        {
            return Err(internal());
        }
    }
    Ok(())
}
fn decode_id(s: &str) -> R<AccountId> {
    if !canonical_hex(s, 32) {
        return Err(internal());
    }
    let value = id(s).map_err(|_| internal())?;
    if value == 0 {
        return Err(internal());
    }
    Ok(AccountId(value))
}
fn schema(c: &Connection) -> R<BTreeMap<String, String>> {
    let mut query = c
        .prepare("SELECT name,sql FROM sqlite_master WHERE name NOT LIKE 'sqlite_%' ORDER BY name")
        .map_err(|_| internal())?;
    let rows = query
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|_| internal())?;
    let mut found = BTreeMap::new();
    for row in rows {
        let (name, sql) = row.map_err(|_| internal())?;
        found.insert(name, sql);
    }
    Ok(found)
}
fn normalize_sql(s: &str) -> String {
    s.trim_end_matches(';')
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
fn schema_matches(actual: &BTreeMap<String, String>, expected: &[(&str, &str)]) -> bool {
    actual.len() == expected.len()
        && expected.iter().all(|(name, sql)| {
            actual
                .get(*name)
                .is_some_and(|v| normalize_sql(v) == normalize_sql(sql))
        })
}
fn valid_v2_schema(c: &Connection) -> R<()> {
    let expected = [
        ("church_state", V2_TABLE),
        ("accounts", ACCOUNT_TABLE),
        ("sessions", SESSION_TABLE),
        ("sessions_account_expiry", SESSION_INDEX),
        ("church_state_no_legacy_insert", LEGACY_TRIGGER),
        ("church_state_no_delete", NO_DELETE_TRIGGER),
    ];
    if !schema_matches(&schema(c)?, &expected) {
        return Err(internal());
    }
    Ok(())
}
fn valid_v3_schema(c: &Connection) -> R<()> {
    let expected = [
        ("church_state", V3_TABLE),
        ("accounts", ACCOUNT_TABLE),
        ("sessions", SESSION_TABLE),
        ("sessions_account_expiry", SESSION_INDEX),
        ("church_state_no_legacy_insert", LEGACY_TRIGGER),
        ("church_state_no_delete", NO_DELETE_TRIGGER),
        ("church_community", COMMUNITY_TABLE),
    ];
    if !schema_matches(&schema(c)?, &expected) {
        return Err(internal());
    }
    Ok(())
}
fn pragma_version(c: &Connection) -> R<i64> {
    c.pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(|_| internal())
}
fn configure(c: &Connection) -> R<()> {
    c.busy_timeout(std::time::Duration::from_secs(5))
        .map_err(|_| internal())?;
    c.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")
        .map_err(|_| internal())?;
    if c.pragma_query_value(None, "foreign_keys", |r| r.get::<_, i64>(0))
        .map_err(|_| internal())?
        != 1
    {
        return Err(internal());
    }
    Ok(())
}
fn integrity(c: &Connection) -> R<()> {
    let result: String = c
        .query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))
        .map_err(|_| internal())?;
    if result != "ok" {
        return Err(internal());
    }
    let mut query = c
        .prepare("PRAGMA foreign_key_check")
        .map_err(|_| internal())?;
    let mut rows = query.query([]).map_err(|_| internal())?;
    if rows.next().map_err(|_| internal())?.is_some() {
        return Err(internal());
    }
    Ok(())
}
fn read_singleton(c: &Connection, version: i64) -> R<String> {
    if c.query_row("SELECT count(*) FROM church_state", [], |r| {
        r.get::<_, i64>(0)
    })
    .map_err(|_| internal())?
        != 1
    {
        return Err(internal());
    }
    c.query_row(
        "SELECT state FROM church_state WHERE singleton=1 AND version=?1",
        [version],
        |r| r.get(0),
    )
    .map_err(|_| internal())
}
fn insert_account(tx: &Transaction, name: &str, a: &Account) -> R<()> {
    if tx
        .execute(
            "INSERT INTO accounts(username,account_id,password_hash,disabled) VALUES(?1,?2,?3,?4)",
            params![name, show(a.id.0), a.hash, a.disabled],
        )
        .map_err(|_| internal())?
        != 1
    {
        return Err(internal());
    }
    Ok(())
}
fn insert_session(tx: &Transaction, digest: &str, s: &Session) -> R<()> {
    let expiry = i64::try_from(s.expiry).map_err(|_| internal())?;
    if tx
        .execute(
            "INSERT INTO sessions(digest,account_id,expires_at) VALUES(?1,?2,?3)",
            params![digest, show(s.account.0), expiry],
        )
        .map_err(|_| internal())?
        != 1
    {
        return Err(internal());
    }
    Ok(())
}
fn create_v2(tx: &Transaction, state: Store) -> R<()> {
    validate_auth(&state.accounts, &state.sessions)?;
    tx.execute_batch(&format!(
        "{V2_TABLE}; {ACCOUNT_TABLE}; {SESSION_TABLE}; {SESSION_INDEX};"
    ))
    .map_err(|_| internal())?;
    for (name, a) in &state.accounts {
        insert_account(tx, name, a)?;
    }
    for (digest, s) in &state.sessions {
        insert_session(tx, digest, s)?;
    }
    let content =
        serde_json::to_string(&ContentState::from_store(state)).map_err(|_| internal())?;
    tx.execute("INSERT INTO church_state VALUES(1,2,?1)", [content])
        .map_err(|_| internal())?;
    // Install the explicit RAISE trigger after the sole insert. It overrides old INSERT OR IGNORE.
    tx.execute_batch(&format!("{LEGACY_TRIGGER}; {NO_DELETE_TRIGGER};"))
        .map_err(|_| internal())?;
    tx.pragma_update(None, "user_version", 2i64)
        .map_err(|_| internal())?;
    valid_v2_schema(tx)?;
    integrity(tx)?;
    let _ = load_v2_state(tx)?;
    Ok(())
}
fn initialize_or_validate(tx: &Transaction, allow_initialize: bool) -> R<()> {
    match pragma_version(tx)? {
        3 => {
            valid_v3_schema(tx)?;
            integrity(tx)?;
            let _ = load_v3_complete(tx)?;
            Ok(())
        }
        2 => {
            valid_v2_schema(tx)?;
            Err(Error(StatusCode::BAD_REQUEST,"Normalized Church database requires migrate-community-copy to a fresh destination."))
        }
        0 => {
            let actual = schema(tx)?;
            if actual.is_empty() && allow_initialize {
                return create_v3(tx, Store::default());
            }
            if schema_matches(&actual, &[("church_state", V1_TABLE)]) {
                return Err(Error(
                    StatusCode::BAD_REQUEST,
                    "Legacy Church database requires migrate-copy to a fresh destination.",
                ));
            }
            Err(internal())
        }
        _ => Err(internal()),
    }
}
// Existing v1 is never migrated by opening. Only an empty DB initializes automatically.
pub(super) fn db_open(path: &Path) -> R<Connection> {
    let c = Connection::open(path).map_err(|_| internal())?;
    prepare(c, true)
}
pub(super) fn operator_open(path: &Path) -> R<Connection> {
    if !path.is_file() {
        return Err(bad());
    }
    let c = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|_| internal())?;
    prepare(c, false)
}
fn prepare(mut c: Connection, allow_initialize: bool) -> R<Connection> {
    configure(&c)?;
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| internal())?;
    initialize_or_validate(&tx, allow_initialize)?;
    tx.commit().map_err(|_| internal())?;
    Ok(c)
}
fn load_auth(c: &Connection) -> R<(BTreeMap<String, Account>, BTreeMap<String, Session>)> {
    let mut accounts = BTreeMap::new();
    {
        let mut q = c
            .prepare("SELECT username,account_id,password_hash,disabled FROM accounts")
            .map_err(|_| internal())?;
        let rows = q
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })
            .map_err(|_| internal())?;
        for row in rows {
            let (name, aid, hash, disabled) = row.map_err(|_| internal())?;
            if !matches!(disabled, 0 | 1) {
                return Err(internal());
            }
            if accounts
                .insert(
                    name,
                    Account {
                        id: decode_id(&aid)?,
                        hash,
                        disabled: disabled == 1,
                    },
                )
                .is_some()
            {
                return Err(internal());
            }
        }
    }
    let mut sessions = BTreeMap::new();
    {
        let mut q = c
            .prepare("SELECT digest,account_id,expires_at FROM sessions")
            .map_err(|_| internal())?;
        let rows = q
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })
            .map_err(|_| internal())?;
        for row in rows {
            let (digest, aid, expiry) = row.map_err(|_| internal())?;
            let expiry = u64::try_from(expiry).map_err(|_| internal())?;
            if sessions
                .insert(
                    digest,
                    Session {
                        account: decode_id(&aid)?,
                        expiry,
                    },
                )
                .is_some()
            {
                return Err(internal());
            }
        }
    }
    validate_auth(&accounts, &sessions)?;
    Ok((accounts, sessions))
}
fn load_v2_state(c: &Connection) -> R<Store> {
    let content: ContentState =
        serde_json::from_str(&read_singleton(c, 2)?).map_err(|_| internal())?;
    let (accounts, sessions) = load_auth(c)?;
    Ok(content.into_store(accounts, sessions))
}
fn load_v3_global(c: &Connection) -> R<Store> {
    let content: GlobalContent =
        serde_json::from_str(&read_singleton(c, 3)?).map_err(|_| internal())?;
    let (accounts, sessions) = load_auth(c)?;
    Ok(content.into_store(accounts, sessions))
}
fn insert_partition(tx: &Transaction, church: ChurchId, community: &Community) -> R<()> {
    let body = serde_json::to_string(community).map_err(|_| internal())?;
    if tx
        .execute(
            "INSERT INTO church_community(church_id,state) VALUES(?1,?2)",
            params![show(church.0), body],
        )
        .map_err(|_| internal())?
        != 1
    {
        return Err(internal());
    }
    Ok(())
}
fn load_partition(c: &Connection, church: ChurchId, dir: &Directory) -> R<(Community, String)> {
    // The only normal request partition query. Caller must check actor/current membership first.
    let body: String = c
        .query_row(
            "SELECT state FROM church_community WHERE church_id=?1",
            [show(church.0)],
            |r| r.get(0),
        )
        .map_err(|_| internal())?;
    let part: Community = serde_json::from_str(&body).map_err(|_| internal())?;
    if !part.valid_partition(church, dir) {
        return Err(internal());
    }
    Ok((part, body))
}
// Full join is ONLY for startup integrity and explicit operator backup/copy/restore checks.
fn load_v3_complete(c: &Connection) -> R<Store> {
    let mut state = load_v3_global(c)?;
    let mut found = std::collections::BTreeSet::new();
    {
        let mut q = c
            .prepare("SELECT church_id FROM church_community")
            .map_err(|_| internal())?;
        let rows = q
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|_| internal())?;
        for row in rows {
            let raw = row.map_err(|_| internal())?;
            if !canonical_hex(&raw, 32) {
                return Err(internal());
            }
            let id = ChurchId(id(&raw).map_err(|_| internal())?);
            if id.0 == 0 || !found.insert(id) {
                return Err(internal());
            }
        }
    }
    if found != state.directory.church_ids() {
        return Err(internal());
    }
    for church in found {
        let (part, _) = load_partition(c, church, &state.directory)?;
        if !state
            .community
            .join_partition(church, part, &state.directory)
        {
            return Err(internal());
        }
    }
    Ok(state)
}
fn create_v3(tx: &Transaction, mut state: Store) -> R<()> {
    validate_auth(&state.accounts, &state.sessions)?;
    valid_backup_content(&state)?;
    let mut partitions = std::mem::take(&mut state.community).split();
    let ids = state.directory.church_ids();
    if partitions.keys().any(|c| !ids.contains(c)) {
        return Err(internal());
    }
    tx.execute_batch(&format!(
        "{V3_TABLE}; {ACCOUNT_TABLE}; {SESSION_TABLE}; {SESSION_INDEX}; {COMMUNITY_TABLE};"
    ))
    .map_err(|_| internal())?;
    for (name, a) in &state.accounts {
        insert_account(tx, name, a)?;
    }
    for (digest, s) in &state.sessions {
        insert_session(tx, digest, s)?;
    }
    for church in ids {
        let part = partitions.remove(&church).unwrap_or_default();
        if !part.valid_partition(church, &state.directory) {
            return Err(internal());
        }
        insert_partition(tx, church, &part)?;
    }
    if !partitions.is_empty() {
        return Err(internal());
    }
    let body = serde_json::to_string(&GlobalContent::from_store(state)).map_err(|_| internal())?;
    if tx
        .execute("INSERT INTO church_state VALUES(1,3,?1)", [body])
        .map_err(|_| internal())?
        != 1
    {
        return Err(internal());
    }
    tx.execute_batch(&format!("{LEGACY_TRIGGER}; {NO_DELETE_TRIGGER};"))
        .map_err(|_| internal())?;
    tx.pragma_update(None, "user_version", 3i64)
        .map_err(|_| internal())?;
    valid_v3_schema(tx)?;
    integrity(tx)?;
    let _ = load_v3_complete(tx)?;
    Ok(())
}
fn write_diff(
    tx: &Transaction,
    before: &(BTreeMap<String, Account>, BTreeMap<String, Session>),
    after: &Store,
) -> R<()> {
    validate_auth(&after.accounts, &after.sessions)?;
    for (name, a) in &before.0 {
        let next = after.accounts.get(name).ok_or_else(internal)?; // No account deletion or ID reassignment in B1a.
        if a.id != next.id {
            return Err(internal());
        }
        if a!=next && tx.execute("UPDATE accounts SET password_hash=?1,disabled=?2 WHERE username=?3 AND account_id=?4",
            params![next.hash,next.disabled,name,show(a.id.0)]).map_err(|_|internal())?!=1{return Err(internal());}
    }
    for (name, a) in &after.accounts {
        if !before.0.contains_key(name) {
            insert_account(tx, name, a)?;
        }
    }
    for (digest, s) in &before.1 {
        match after.sessions.get(digest) {
            Some(next) if next != s => return Err(internal()), // Digest bindings are immutable.
            Some(_) => {}
            None => {
                if tx
                    .execute("DELETE FROM sessions WHERE digest=?1", [digest])
                    .map_err(|_| internal())?
                    != 1
                {
                    return Err(internal());
                }
            }
        }
    }
    for (digest, s) in &after.sessions {
        if !before.1.contains_key(digest) {
            insert_session(tx, digest, s)?;
        }
    }
    Ok(())
}
pub(super) fn transact<T>(c: &mut Connection, run: impl FnOnce(&mut Store) -> R<T>) -> R<T> {
    transact_scoped(c, None, &HeaderMap::new(), 0, run)
}
pub(super) fn transact_scoped<T>(
    c: &mut Connection,
    scope: Option<CommunityScope>,
    h: &HeaderMap,
    now: u64,
    run: impl FnOnce(&mut Store) -> R<T>,
) -> R<T> {
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| internal())?;
    if pragma_version(&tx)? != 3 {
        return Err(internal());
    }
    let mut state = load_v3_global(&tx)?;
    let before = (state.accounts.clone(), state.sessions.clone());
    let before_churches = state.directory.church_ids();
    let selected = if let Some(scope) = scope {
        let account = actor(&state, h, now)?;
        let role = state.directory.role(&account, scope.church)?;
        if scope.manager && !matches!(role, Role::Owner | Role::Admin) {
            return Err(denied());
        }
        // No selected row is read before actor and current church membership are verified in this transaction.
        let (part, body) = load_partition(&tx, scope.church, &state.directory)?;
        state.community = part;
        Some((scope.church, body))
    } else {
        None
    };
    let _out = run(&mut state)?;
    let after_churches = state.directory.church_ids();
    if !before_churches.is_subset(&after_churches) {
        return Err(internal());
    }
    if let Some((church, before_body)) = selected {
        if after_churches != before_churches
            || !state.community.valid_partition(church, &state.directory)
        {
            return Err(internal());
        }
        let body = serde_json::to_string(&state.community).map_err(|_| internal())?;
        if body != before_body
            && tx
                .execute(
                    "UPDATE church_community SET state=?1 WHERE church_id=?2",
                    params![body, show(church.0)],
                )
                .map_err(|_| internal())?
                != 1
        {
            return Err(internal());
        }
    } else {
        if !state.community.is_empty() {
            return Err(internal());
        }
        // Trusted bootstrap is the only current global operation adding a church; insert explicit empty row atomically.
        for church in after_churches.difference(&before_churches) {
            insert_partition(&tx, *church, &Community::default())?;
        }
    }
    write_diff(&tx, &before, &state)?;
    let content =
        serde_json::to_string(&GlobalContent::from_store(state)).map_err(|_| internal())?;
    if content != read_singleton(&tx, 3)?
        && tx
            .execute(
                "UPDATE church_state SET state=?1 WHERE singleton=1 AND version=3",
                [content],
            )
            .map_err(|_| internal())?
            != 1
    {
        return Err(internal());
    }
    tx.commit().map_err(|_| internal())?;
    Ok(_out)
}

#[cfg(test)]
mod tests {
    use super::*;
    const PHC: &str =
        "$scrypt$ln=17,r=8,p=1$c29tZXNhbHQ$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    fn v1(body: &str) -> Connection {
        let c = Connection::open_in_memory().unwrap();
        configure(&c).unwrap();
        c.execute_batch(&format!("{V1_TABLE};")).unwrap();
        c.execute("INSERT INTO church_state VALUES(1,1,?1)", [body])
            .unwrap();
        c
    }
    fn fixture(auth: &str) -> String {
        let content = serde_json::to_string(&ContentState::default()).unwrap();
        format!("{{{auth},{}", content.strip_prefix('{').unwrap())
    }
    fn valid_fixture() -> String {
        fixture(&format!(
            r#""accounts":{{"alpha":{{"id":{},"hash":"{PHC}"}},"beta":{{"id":2,"hash":"{PHC}","disabled":true}}}},"sessions":{{"{}":{{"account":{},"expiry":400}}}}"#,
            u128::MAX,
            "a".repeat(64),
            u128::MAX
        ))
    }
    fn copy_plan(source: &Connection) -> RestorePlan {
        let state = load_legacy_for_backup(source).unwrap();
        let bytes = encode_snapshot(state, BackupKind::Legacy).unwrap();
        migration_plan_from_payload(&bytes).unwrap()
    }
    #[test]
    fn legacy_typed_u128_explicit_copy_and_marker() {
        let body = valid_fixture();
        let source = v1(&body);
        let plan = copy_plan(&source);
        let mut dest = Connection::open_in_memory().unwrap();
        configure(&dest).unwrap();
        {
            let tx = dest
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .unwrap();
            create_v2(&tx, plan.state).unwrap();
            tx.commit().unwrap();
        }
        let state = load_v2_state(&dest).unwrap();
        assert_eq!(state.accounts["alpha"].id.0, u128::MAX);
        assert!(!state.accounts["alpha"].disabled);
        assert!(state.accounts["beta"].disabled);
        assert!(state.sessions.is_empty());
        assert_eq!(pragma_version(&dest).unwrap(), 2);
        let new_body = read_singleton(&dest, 2).unwrap();
        assert!(
            !new_body.contains("\"accounts\"")
                && !new_body.contains("\"sessions\"")
                && !new_body.contains(PHC)
        );
        assert!(dest
            .execute("INSERT OR IGNORE INTO church_state VALUES(1,1,'{}')", [])
            .is_err());
        assert!(read_singleton(&dest, 1).is_err());
        valid_v2_schema(&dest).unwrap();
        assert_eq!(pragma_version(&source).unwrap(), 0);
        assert_eq!(read_singleton(&source, 1).unwrap(), body);
        assert_eq!(load_legacy_for_backup(&source).unwrap().sessions.len(), 1);
    }
    #[test]
    fn migration_copy_rollback_leaves_source_and_destination_unchanged() {
        let body = valid_fixture();
        let source = v1(&body);
        let plan = copy_plan(&source);
        let mut dest = Connection::open_in_memory().unwrap();
        configure(&dest).unwrap();
        {
            let tx = dest
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .unwrap();
            create_v2(&tx, plan.state).unwrap();
            assert_eq!(pragma_version(&tx).unwrap(), 2);
        }
        assert_eq!(pragma_version(&dest).unwrap(), 0);
        assert!(schema(&dest).unwrap().is_empty());
        assert_eq!(read_singleton(&source, 1).unwrap(), body);
        assert!(schema_matches(
            &schema(&source).unwrap(),
            &[("church_state", V1_TABLE)]
        ));
    }
    #[test]
    fn duplicate_and_invalid_legacy_auth_refused_without_changing_v1() {
        let row = format!(r#"{{"id":1,"hash":"{PHC}"}}"#);
        let d = "b".repeat(64);
        let cases = [
            format!(r#""accounts":{{"alpha":{row},"alpha":{row}}},"sessions":{{}}"#),
            format!(r#""accounts":{{"alpha":{row},"ALPHA":{row}}},"sessions":{{}}"#),
            format!(r#""accounts":{{"alpha":{row},"beta":{row}}},"sessions":{{}}"#),
            format!(
                r#""accounts":{{"alpha":{row}}},"sessions":{{"{d}":{{"account":1,"expiry":1}},"{d}":{{"account":1,"expiry":1}}}}"#
            ),
            format!(
                r#""accounts":{{"alpha":{row}}},"sessions":{{"{d}":{{"account":99,"expiry":1}}}}"#
            ),
            format!(
                r#""accounts":{{"alpha":{row}}},"sessions":{{"{d}":{{"account":1,"expiry":{}}}}}"#,
                u64::MAX
            ),
            format!(
                r#""accounts":{{"alpha":{row}}},"sessions":{{"bad":{{"account":1,"expiry":1}}}}"#
            ),
            r#""accounts":{"alpha":{"id":1,"hash":"bad"}},"sessions":{}"#.into(),
            format!(
                r#""accounts":{{"alpha":{{"id":1,"hash":"{}"}}}},"sessions":{{}}"#,
                PHC.replace("ln=17", "ln=16")
            ),
        ];
        for content in cases {
            let body = fixture(&content);
            let c = v1(&body);
            assert!(load_legacy_for_backup(&c).is_err());
            assert_eq!(pragma_version(&c).unwrap(), 0);
            assert_eq!(read_singleton(&c, 1).unwrap(), body);
            assert_eq!(schema(&c).unwrap().len(), 1);
        }
    }
    #[test]
    fn v3_fk_and_mutation_rollback() {
        // Explicit fixture for transaction-only FK/session testing, not migration.
        let source = v1(&valid_fixture());
        let fixture = load_legacy_for_backup(&source).unwrap();
        let mut c = Connection::open_in_memory().unwrap();
        configure(&c).unwrap();
        {
            let tx = c
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .unwrap();
            create_v3(&tx, fixture).unwrap();
            tx.commit().unwrap();
        }
        let digest = "c".repeat(64);
        assert!(c
            .execute(
                "INSERT INTO sessions VALUES(?1,?2,?3)",
                params![digest, show(999), 10]
            )
            .is_err());
        assert!(c
            .execute(
                "UPDATE accounts SET account_id=?1 WHERE username='beta'",
                [show(u128::MAX)]
            )
            .is_err());
        assert!(c
            .execute("UPDATE accounts SET disabled=2 WHERE username='beta'", [])
            .is_err());
        assert!(c.execute("UPDATE sessions SET expires_at=-1", []).is_err());
        let err = transact::<()>(&mut c, |s| {
            s.accounts.get_mut("alpha").unwrap().disabled = true;
            s.sessions.clear();
            Err(bad())
        });
        assert!(err.is_err());
        let s = load_v3_global(&c).unwrap();
        assert!(!s.accounts["alpha"].disabled);
        assert_eq!(s.sessions.len(), 1);
        transact(&mut c, |s| {
            s.accounts.get_mut("alpha").unwrap().disabled = true;
            s.sessions.clear();
            Ok(())
        })
        .unwrap();
        let s = load_v3_global(&c).unwrap();
        assert!(s.accounts["alpha"].disabled);
        assert!(s.sessions.is_empty());
        integrity(&c).unwrap();
    }
    #[test]
    fn future_unknown_schema_and_operator_v1_fail_closed() {
        let mut c = v1(&valid_fixture());
        {
            let tx = c
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .unwrap();
            assert!(initialize_or_validate(&tx, false).is_err());
            assert!(initialize_or_validate(&tx, true).is_err());
        }
        c.pragma_update(None, "user_version", 42i64).unwrap();
        {
            let tx = c
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .unwrap();
            assert!(initialize_or_validate(&tx, true).is_err());
        }
        assert_eq!(pragma_version(&c).unwrap(), 42);
        assert_eq!(schema(&c).unwrap().len(), 1);
    }
}

// B2: explicit logical v1/v2 backup kinds. No private reader data and no session capability.
use crate::backup::BackupKind;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BackupPayload {
    schema: u8,
    #[serde(deserialize_with = "unique_map")]
    accounts: BTreeMap<String, Account>,
    content: ContentState,
}
pub(super) struct RestorePlan {
    kind: BackupKind,
    state: Store,
}

fn valid_backup_content(s: &Store) -> R<()> {
    let ids = s
        .accounts
        .values()
        .map(|a| a.id)
        .collect::<std::collections::BTreeSet<_>>();
    if !s.directory.valid_backup(&ids)
        || !s.publications.valid_backup(&s.directory)
        || !s.community.valid_backup(&s.directory)
    {
        return Err(internal());
    }
    if !s.references.is_empty() {
        let library = BibleLibrary::load()?;
        for ((church, entry), link) in &s.references {
            if !s.publications.has_record(*church, *entry) {
                return Err(internal());
            }
            let canonical = library
                .resolve(&link.edition, &link.address)
                .map_err(|_| internal())?;
            if canonical.address != link.address || canonical.edition != link.edition {
                return Err(internal());
            }
        }
    }
    Ok(())
}
struct CappedJson(zeroize::Zeroizing<Vec<u8>>);
impl std::io::Write for CappedJson {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if buf.len() > crate::backup::MAX_PLAINTEXT.saturating_sub(self.0.len()) {
            return Err(std::io::Error::other("Backup exceeds supported limit"));
        }
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn encode_payload(p: &BackupPayload) -> R<zeroize::Zeroizing<Vec<u8>>> {
    let mut writer = CappedJson(zeroize::Zeroizing::new(Vec::new()));
    serde_json::to_writer(&mut writer, p).map_err(|_| internal())?;
    Ok(writer.0)
}
fn check_snapshot_bounds(c: &Connection, version: i64) -> R<()> {
    // Bound logical input before loading JSON/auth maps. Session rows are not exported but are loaded for integrity validation.
    let bytes: i64 = c
        .query_row(
            "SELECT length(CAST(state AS BLOB)) FROM church_state WHERE singleton=1 AND version=?1",
            [version],
            |r| r.get(0),
        )
        .map_err(|_| internal())?;
    let auth:i64=c.query_row("SELECT COALESCE(sum(length(username)+length(account_id)+length(password_hash)+128),0) FROM accounts",[],|r|r.get(0)).map_err(|_|internal())?;
    let sessions: i64 = c
        .query_row(
            "SELECT COALESCE(sum(length(digest)+length(account_id)+64),0) FROM sessions",
            [],
            |r| r.get(0),
        )
        .map_err(|_| internal())?;
    let community = if version == 3 {
        c.query_row("SELECT COALESCE(sum(length(CAST(state AS BLOB))+length(church_id)+64),0) FROM church_community",[],|r|r.get::<_,i64>(0)).map_err(|_|internal())?
    } else {
        0
    };
    let total = bytes
        .checked_add(auth)
        .and_then(|n| n.checked_add(sessions))
        .and_then(|n| n.checked_add(community))
        .ok_or_else(internal)?;
    if total < 0 || usize::try_from(total).map_err(|_| internal())? > crate::backup::MAX_PLAINTEXT {
        return Err(internal());
    }
    Ok(())
}
fn load_legacy_for_backup(c: &Connection) -> R<Store> {
    if pragma_version(c)? != 0 || !schema_matches(&schema(c)?, &[("church_state", V1_TABLE)]) {
        return Err(internal());
    }
    // Bound the single v1 JSON row before reading it.
    let bytes: i64 = c
        .query_row(
            "SELECT length(CAST(state AS BLOB)) FROM church_state WHERE singleton=1 AND version=1",
            [],
            |r| r.get(0),
        )
        .map_err(|_| internal())?;
    if usize::try_from(bytes).map_err(|_| internal())? > crate::backup::MAX_PLAINTEXT {
        return Err(internal());
    }
    integrity(c)?;
    let payload: LegacyStore =
        serde_json::from_str(&read_singleton(c, 1)?).map_err(|_| internal())?;
    let state = payload.into_store();
    validate_auth(&state.accounts, &state.sessions)?;
    Ok(state)
}
fn create_legacy_restored(tx: &Transaction, state: Store) -> R<()> {
    if !state.sessions.is_empty() || pragma_version(tx)? != 0 || !schema(tx)?.is_empty() {
        return Err(internal());
    }
    validate_auth(&state.accounts, &state.sessions)?;
    let payload = LegacyStore::from_store(state);
    let mut writer = CappedJson(zeroize::Zeroizing::new(Vec::new()));
    serde_json::to_writer(&mut writer, &payload).map_err(|_| internal())?;
    let text = std::str::from_utf8(&writer.0).map_err(|_| internal())?;
    // Exact historical DDL and row shape for the legacy executable; user_version remains 0.
    tx.execute_batch(&format!("{V1_TABLE};"))
        .map_err(|_| internal())?;
    if tx
        .execute("INSERT INTO church_state VALUES(1,1,?1)", [text])
        .map_err(|_| internal())?
        != 1
    {
        return Err(internal());
    }
    let restored = load_legacy_for_backup(tx)?;
    if !restored.sessions.is_empty() {
        return Err(internal());
    }
    Ok(())
}
pub(super) fn backup_snapshot(path: &Path, kind: BackupKind) -> R<zeroize::Zeroizing<Vec<u8>>> {
    if !path.is_file() {
        return Err(internal());
    }
    // Read-only, no SQLite initialization or migration. A deferred transaction yields a consistent logical snapshot.
    let mut c = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| internal())?;
    c.busy_timeout(std::time::Duration::from_secs(5))
        .map_err(|_| internal())?;
    c.execute_batch("PRAGMA foreign_keys=ON;")
        .map_err(|_| internal())?;
    if c.pragma_query_value(None, "foreign_keys", |r| r.get::<_, i64>(0))
        .map_err(|_| internal())?
        != 1
    {
        return Err(internal());
    }
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Deferred)
        .map_err(|_| internal())?;
    let state = match kind {
        BackupKind::Legacy => load_legacy_for_backup(&tx)?,
        BackupKind::Normalized => {
            if pragma_version(&tx)? != 2 {
                return Err(internal());
            }
            valid_v2_schema(&tx)?;
            check_snapshot_bounds(&tx, 2)?;
            integrity(&tx)?;
            load_v2_state(&tx)?
        }
        BackupKind::CommunityV3 => {
            if pragma_version(&tx)? != 3 {
                return Err(internal());
            }
            valid_v3_schema(&tx)?;
            check_snapshot_bounds(&tx, 3)?;
            integrity(&tx)?;
            load_v3_complete(&tx)?
        }
    };
    let out = encode_snapshot(state, kind)?;
    tx.commit().map_err(|_| internal())?;
    Ok(out)
}
fn encode_snapshot(mut state: Store, kind: BackupKind) -> R<zeroize::Zeroizing<Vec<u8>>> {
    valid_backup_content(&state)?;
    // Source is not modified; no bearer or session digest included in payload.
    let accounts = std::mem::take(&mut state.accounts);
    encode_payload(&BackupPayload {
        schema: kind.schema(),
        accounts,
        content: ContentState::from_store(state),
    })
}
fn migration_plan_from_payload(bytes: &[u8]) -> R<RestorePlan> {
    let mut plan = validate_restore_payload(bytes, BackupKind::Legacy)?;
    // Explicit upgrade creates a new server identity: no copied sessions, no pending invites.
    plan.kind = BackupKind::Normalized;
    Ok(plan)
}
pub(super) fn migration_copy_plan(path: &Path) -> R<RestorePlan> {
    let payload = backup_snapshot(path, BackupKind::Legacy)?;
    migration_plan_from_payload(&payload)
}
pub(super) fn migration_community_copy_plan(path: &Path) -> R<RestorePlan> {
    let payload = backup_snapshot(path, BackupKind::Normalized)?;
    let mut plan = validate_restore_payload(&payload, BackupKind::Normalized)?;
    if !plan
        .state
        .community
        .valid_all_partitions(&plan.state.directory)
    {
        return Err(internal());
    }
    plan.kind = BackupKind::CommunityV3;
    Ok(plan)
}
pub(super) fn validate_restore_payload(bytes: &[u8], kind: BackupKind) -> R<RestorePlan> {
    if bytes.len() > crate::backup::MAX_PLAINTEXT {
        return Err(internal());
    }
    let payload: BackupPayload = serde_json::from_slice(bytes).map_err(|_| internal())?;
    if payload.schema != kind.schema() {
        return Err(internal());
    }
    // Only accept the format this version writes. Canonical roundtrip also detects ignored/duplicate nested fields.
    if encode_payload(&payload)?.as_slice() != bytes {
        return Err(internal());
    }
    let mut state = payload
        .content
        .into_store(payload.accounts, BTreeMap::new());
    validate_auth(&state.accounts, &state.sessions)?;
    valid_backup_content(&state)?;
    // v3 requires stricter partition invariants before even a staging file is created.
    if kind == BackupKind::CommunityV3 {
        if !state.community.valid_all_partitions(&state.directory) {
            return Err(internal());
        }
    }
    // Preserve terminal history but disable ALL pending invitation capabilities, including those already used after backup.
    state.directory.revoke_pending_for_restore();
    Ok(RestorePlan { kind, state })
}
pub(super) fn restore_to_staged_db(path: &Path, plan: RestorePlan) -> R<()> {
    // Caller owns an exclusive, newly created empty staging file in trusted destination parent.
    let mut c = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|_| internal())?;
    configure(&c)?;
    let mode: String = c
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .map_err(|_| internal())?;
    if mode != "delete" {
        return Err(internal());
    }
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| internal())?;
    if pragma_version(&tx)? != 0 || !schema(&tx)?.is_empty() {
        return Err(internal());
    }
    match plan.kind {
        BackupKind::Legacy => create_legacy_restored(&tx, plan.state)?,
        BackupKind::Normalized => {
            create_v2(&tx, plan.state)?;
            if !load_v2_state(&tx)?.sessions.is_empty() {
                return Err(internal());
            }
        }
        BackupKind::CommunityV3 => {
            create_v3(&tx, plan.state)?;
            if !load_v3_global(&tx)?.sessions.is_empty() {
                return Err(internal());
            }
        }
    }
    tx.commit().map_err(|_| internal())?;
    integrity(&c)?;
    c.close().map_err(|_| internal())?;
    Ok(())
}

#[cfg(test)]
mod backup_payload_tests {
    use super::*;
    #[test]
    fn canonical_v2_payload_has_no_session_field_and_rejects_unknown() {
        let payload = BackupPayload {
            schema: 2,
            accounts: BTreeMap::new(),
            content: ContentState::default(),
        };
        let encoded = encode_payload(&payload).unwrap();
        assert!(validate_restore_payload(&encoded, BackupKind::Normalized).is_ok());
        assert!(!std::str::from_utf8(&encoded)
            .unwrap()
            .contains("\"sessions\""));
        let mut extra = encoded.to_vec();
        extra.push(b' ');
        assert!(validate_restore_payload(&extra, BackupKind::Normalized).is_err());
        let mut v: serde_json::Value = serde_json::from_slice(&encoded).unwrap();
        v["sessions"] = json!({});
        assert!(
            validate_restore_payload(&serde_json::to_vec(&v).unwrap(), BackupKind::Normalized)
                .is_err()
        );
        let wrong = BackupPayload {
            schema: 3,
            accounts: BTreeMap::new(),
            content: ContentState::default(),
        };
        assert!(
            validate_restore_payload(&encode_payload(&wrong).unwrap(), BackupKind::Normalized)
                .is_err()
        );
    }
}

#[cfg(test)]
mod legacy_backup_payload_tests {
    use super::*;
    #[test]
    fn legacy_payload_requires_kind1_and_restores_exact_fresh_v1() {
        let payload = BackupPayload {
            schema: 1,
            accounts: BTreeMap::new(),
            content: ContentState::default(),
        };
        let bytes = encode_payload(&payload).unwrap();
        assert!(validate_restore_payload(&bytes, BackupKind::Normalized).is_err());
        let plan = validate_restore_payload(&bytes, BackupKind::Legacy).unwrap();
        let mut c = Connection::open_in_memory().unwrap();
        configure(&c).unwrap();
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        create_legacy_restored(&tx, plan.state).unwrap();
        tx.commit().unwrap();
        assert_eq!(pragma_version(&c).unwrap(), 0);
        assert!(schema_matches(
            &schema(&c).unwrap(),
            &[("church_state", V1_TABLE)]
        ));
        let state = load_legacy_for_backup(&c).unwrap();
        assert!(state.accounts.is_empty() && state.sessions.is_empty());
        let v2 = BackupPayload {
            schema: 2,
            accounts: BTreeMap::new(),
            content: ContentState::default(),
        };
        assert!(
            validate_restore_payload(&encode_payload(&v2).unwrap(), BackupKind::Legacy).is_err()
        );
    }
}

#[cfg(test)]
mod partition_tests {
    use super::*;
    const PHC: &str =
        "$scrypt$ln=17,r=8,p=1$c29tZXNhbHQ$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    fn make_state() -> Store {
        let mut state = Store::default();
        for (name, id, raw) in [
            ("owner-a", 1u128, "a".repeat(64)),
            ("owner-b", 2u128, "b".repeat(64)),
        ] {
            state.accounts.insert(
                name.into(),
                Account {
                    id: AccountId(id),
                    hash: PHC.into(),
                    disabled: false,
                },
            );
            state.sessions.insert(
                hex(&digest(&raw)),
                Session {
                    account: AccountId(id),
                    expiry: 100,
                },
            );
            let actor = VerifiedAccount::from_verified_session(AccountId(id)).unwrap();
            let church = ChurchId(id);
            state
                .directory
                .create_church(
                    &actor,
                    VerifiedChurchOwner::from_verified_authority(&actor, church).unwrap(),
                    name,
                )
                .unwrap();
            state
                .community
                .create_group(&state.directory, &actor, church, GroupId(id + 10), name)
                .unwrap();
        }
        state
    }
    fn bearer(c: char) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(
            header::AUTHORIZATION,
            format!("Bearer {}", c.to_string().repeat(64))
                .parse()
                .unwrap(),
        );
        h
    }
    fn v3() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        configure(&c).unwrap();
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        create_v3(&tx, make_state()).unwrap();
        tx.commit().unwrap();
        c
    }
    fn row(c: &Connection, church: ChurchId) -> String {
        c.query_row(
            "SELECT state FROM church_community WHERE church_id=?1",
            [show(church.0)],
            |r| r.get(0),
        )
        .unwrap()
    }
    #[test]
    fn scope_map_explicit_private_and_public() {
        let church = show(1);
        let cases = [
            ("groups", json!({"church":church}), false),
            (
                "group_create",
                json!({"church":church,"name":"Group"}),
                true,
            ),
            (
                "group_roster",
                json!({"church":church,"group":show(11)}),
                true,
            ),
            (
                "group_member",
                json!({"church":church,"group":show(11),"recipient":"owner-a","add":true}),
                true,
            ),
            ("shared_prayers", json!({"church":church}), false),
            (
                "shared_prayer",
                json!({"church":church,"id":show(21)}),
                false,
            ),
            (
                "create_shared_prayer",
                json!({"church":church,"visibility":"Church","consent":true,"title":"T","body":"B"}),
                false,
            ),
            (
                "edit_shared_prayer",
                json!({"church":church,"id":show(21),"revision":1,"title":"T","body":"B","status":"Active"}),
                false,
            ),
            (
                "archive_shared_prayer",
                json!({"church":church,"id":show(21),"revision":1,"archived":true}),
                false,
            ),
            (
                "revoke_member",
                json!({"church":church,"recipient":"owner-a"}),
                true,
            ),
        ];
        for (action, fields, manager) in cases {
            let mut fields = fields;
            fields["action"] = json!(action);
            let r: Request = serde_json::from_value(fields).unwrap();
            assert_eq!(
                r.community_scope().unwrap(),
                Some(CommunityScope {
                    church: ChurchId(1),
                    manager
                })
            );
        }
        for action in ["my_churches", "logout", "logout_all"] {
            let r: Request = serde_json::from_value(json!({"action":action})).unwrap();
            assert_eq!(r.community_scope().unwrap(), None);
        }
        let r: Request = serde_json::from_value(json!({"action":"groups","church":"bad"})).unwrap();
        assert!(r.community_scope().is_err());
    }
    #[test]
    fn selected_only_read_and_mutation_before_corrupt_other_partition() {
        let mut c = v3();
        let a = ChurchId(1);
        let b = ChurchId(2);
        let scope_a = Some(CommunityScope {
            church: a,
            manager: true,
        });
        let scope_b = Some(CommunityScope {
            church: b,
            manager: false,
        });
        let b_before = row(&c, b);
        let actor_a = VerifiedAccount::from_verified_session(AccountId(1)).unwrap();
        transact_scoped(&mut c, scope_a, &bearer('a'), 50, |s| {
            s.community
                .create_group(&s.directory, &actor_a, a, GroupId(12), "New A")
                .map_err(Into::into)
        })
        .unwrap();
        assert_eq!(row(&c, b), b_before);
        assert!(!read_singleton(&c, 3).unwrap().contains("\"community\""));
        c.execute(
            "UPDATE church_community SET state='broken' WHERE church_id=?1",
            [show(b.0)],
        )
        .unwrap();
        assert!(transact(&mut c, |s| {
            assert!(s.community.is_empty());
            Ok(())
        })
        .is_ok());
        assert!(transact_scoped(&mut c, scope_a, &bearer('a'), 50, |s| {
            assert_eq!(
                s.community.groups(&s.directory, &actor_a, a).unwrap().len(),
                2
            );
            Ok(())
        })
        .is_ok());
        // Invalid and nonmember bearer are denied before B's corrupt row could produce storage failure.
        assert_eq!(
            transact_scoped::<()>(&mut c, scope_b, &HeaderMap::new(), 50, |_| panic!(
                "must not enter process"
            ))
            .unwrap_err()
            .0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            transact_scoped::<()>(&mut c, scope_b, &bearer('a'), 50, |_| panic!(
                "must not enter process"
            ))
            .unwrap_err()
            .0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            transact_scoped::<()>(&mut c, scope_b, &bearer('b'), 50, |_| panic!(
                "must not enter process"
            ))
            .unwrap_err()
            .0,
            StatusCode::INTERNAL_SERVER_ERROR
        );
        assert_eq!(row(&c, b), "broken");
        assert!(load_v3_complete(&c).is_err());
    }
    #[test]
    fn missing_or_foreign_partition_fails_and_bootstrap_inserts_exact_row() {
        let mut c = v3();
        let a = ChurchId(1);
        let b = ChurchId(2);
        let a_body = row(&c, a);
        let b_body = row(&c, b);
        c.execute(
            "UPDATE church_community SET state=?1 WHERE church_id=?2",
            params![a_body, show(b.0)],
        )
        .unwrap();
        assert!(load_v3_complete(&c).is_err());
        c.execute(
            "UPDATE church_community SET state=?1 WHERE church_id=?2",
            params![b_body, show(b.0)],
        )
        .unwrap();
        let before = load_v3_complete(&c).unwrap();
        assert_eq!(before.directory.church_ids().len(), 2);
        let actor = VerifiedAccount::from_verified_session(AccountId(1)).unwrap();
        transact(&mut c, |s| {
            let ch = ChurchId(3);
            s.directory.create_church(
                &actor,
                VerifiedChurchOwner::from_verified_authority(&actor, ch)?,
                "Third",
            )?;
            Ok(())
        })
        .unwrap();
        assert!(serde_json::from_str::<Community>(&row(&c, ChurchId(3)))
            .unwrap()
            .is_empty());
        c.execute(
            "DELETE FROM church_community WHERE church_id=?1",
            [show(b.0)],
        )
        .unwrap();
        let scope = Some(CommunityScope {
            church: b,
            manager: false,
        });
        assert!(
            transact_scoped::<()>(&mut c, scope, &bearer('b'), 50, |_| panic!(
                "missing partition cannot be defaulted"
            ))
            .is_err()
        );
        assert!(load_v3_complete(&c).is_err());
    }
    #[test]
    fn v2_normal_open_refused_and_v3_full_kind_payload_roundtrip() {
        let mut old = Connection::open_in_memory().unwrap();
        configure(&old).unwrap();
        {
            let tx = old
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .unwrap();
            create_v2(&tx, make_state()).unwrap();
            tx.commit().unwrap();
        }
        let body = read_singleton(&old, 2).unwrap();
        {
            let tx = old
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .unwrap();
            assert!(initialize_or_validate(&tx, true).is_err());
        }
        assert_eq!(read_singleton(&old, 2).unwrap(), body);
        let state = load_v2_state(&old).unwrap();
        let encoded = encode_snapshot(state, BackupKind::Normalized).unwrap();
        let mut plan = validate_restore_payload(&encoded, BackupKind::Normalized).unwrap();
        assert!(plan.state.sessions.is_empty());
        plan.kind = BackupKind::CommunityV3;
        let mut next = Connection::open_in_memory().unwrap();
        configure(&next).unwrap();
        {
            let tx = next
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .unwrap();
            create_v3(&tx, plan.state).unwrap();
            tx.commit().unwrap();
        }
        assert_eq!(pragma_version(&next).unwrap(), 3);
        assert!(row(&next, ChurchId(1)).contains("owner-a"));
        assert!(row(&next, ChurchId(2)).contains("owner-b"));
        let payload =
            encode_snapshot(load_v3_complete(&next).unwrap(), BackupKind::CommunityV3).unwrap();
        assert!(validate_restore_payload(&payload, BackupKind::CommunityV3).is_ok());
        assert!(validate_restore_payload(&payload, BackupKind::Normalized).is_err());
    }
}
