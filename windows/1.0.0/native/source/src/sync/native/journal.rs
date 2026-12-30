//! Private native bridge. Existing consent + a deliberate stage and separate
//! approval are all required. Neither profile opening nor sign-in calls this.
use super::*;
use bibledesk_native_reader::journal_selection::{Item, Selection};
use ring::rand::{SecureRandom, SystemRandom};

fn collection(selection: &Selection) -> Collection {
    match selection.item() {
        Item::Note => Collection::Notes,
        Item::Bookmark => Collection::Bookmarks,
        Item::Position => Collection::Position,
    }
}

fn matches_saved(op: &Mutation, selection: &Selection) -> bool {
    let p = selection.passage();
    let t = &op.target;
    t.edition == p.edition
        && t.book == p.book
        && t.chapter == p.chapter
        && t.verse == p.verse
        && t.pack_sha256 == selection.pack()
        && match (&op.change, selection.item()) {
            (Change::SaveNote { text }, Item::Note) => Some(text.as_str()) == selection.note(),
            (Change::Bookmark { marked: true }, Item::Bookmark)
            | (Change::SetPosition {}, Item::Position) => true,
            _ => false,
        }
}

impl NativeOutbox {
    /// Pass the revision that was actually reviewed. Never pull and silently rebase.
    pub fn stage_saved(
        &mut self,
        reader: &Reader,
        client: &LoopbackClient,
        selection: &Selection,
        base_revision: u64,
    ) -> Result<(), Refusal> {
        let session = client.session()?;
        self.check(client, session)?;
        if self.queue.grant.0.collection != collection(selection) {
            return Err(Refusal::ConsentRequired);
        }
        selection.recheck().map_err(|_| Refusal::Storage)?;
        // Retry the existing operation after an unknown outcome. Never replace a pending edit.
        if let Some(head) = self.queue.pending.front() {
            return if matches_saved(head, selection) && head.base_revision == base_revision {
                Ok(())
            } else {
                Err(Refusal::QueueFull)
            };
        }
        let p = selection.passage();
        let target = Target {
            edition: p.edition.clone(),
            pack_sha256: selection.pack().into(),
            book: p.book.clone(),
            chapter: p.chapter,
            verse: p.verse,
        };
        let change = match selection.item() {
            Item::Note => Change::SaveNote {
                text: selection.note().ok_or(Refusal::Invalid)?.into(),
            },
            Item::Bookmark => Change::Bookmark { marked: true },
            Item::Position => Change::SetPosition {},
        };
        let mut id = [0; 16];
        SystemRandom::new()
            .fill(&mut id)
            .map_err(|_| Refusal::Storage)?;
        self.stage(
            reader,
            client,
            session,
            Mutation {
                operation_id: format!("{:032x}", u128::from_be_bytes(id)),
                base_revision,
                target,
                change,
            },
        )
    }
}

impl PendingReview<'_> {
    /// Only the exact reviewed queue head can be submitted. Never auto-apply returned records.
    pub fn submit_saved(
        self,
        client: &mut LoopbackClient,
        selection: &Selection,
    ) -> Result<Ack, Refusal> {
        self.0.check(client, client.session()?)?;
        if !matches_saved(self.mutation(), selection) {
            return Err(Refusal::Invalid);
        }
        selection.recheck().map_err(|_| Refusal::Storage)?;
        self.submit_loopback(client)
    }
}
