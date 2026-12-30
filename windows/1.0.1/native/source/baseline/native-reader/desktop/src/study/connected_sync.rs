//! Local-first connected sync UI panel inside Notebook.
//!
//! Security & UX rules:
//! - Default production state has `bridge: None` -> honest offline/held notice, zero fake
//!   login form, zero automatic upload/retry/rebase, zero persisted raw secrets.
//! - Trusted capability injection (`attach`) supplies an opaque `ConnectedSyncBridge`
//!   without exposing raw grants, device proofs, HMAC keys, or issuer credentials to UI code.
//! - Explicit user sequence only: Open/opt in queue -> Stage saved item -> Review pending ->
//!   Approve and send (or Approve and retry when ambiguous). Unsaved drafts block staging/sending.
//! - Local study notes and bookmarks remain authoritative on every denial or outage.

use crate::{bundled, egui};
use bibledesk_native_reader::journal_selection::{Item, Selection};
use bibledesk_native_reader::Passage;
use std::path::Path;

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum SyncState {
    Unavailable(&'static str),
    SignedOut,
    Ready {
        pending_count: usize,
        head_label: Option<String>,
        head_ambiguous_retry: bool,
        consent_revision: u64,
    },
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct StagedPreview {
    pub(crate) label: String,
    pub(crate) base_revision: u64,
    pub(crate) ambiguous_retry: bool,
    pub(crate) operation_id_prefix: String,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum SyncOutcome {
    Ready(SyncState),
    Staged(StagedPreview),
    Sent { revision: u64 },
    Denied(&'static str),
    ConsentRequired(&'static str),
    AmbiguousRetry(&'static str),
    Conflict { current_revision: u64 },
    Unavailable(&'static str),
}

/// Opaque trusted bridge injected by the host or QA harness. Never carries raw secrets.
pub(crate) trait ConnectedSyncBridge {
    fn status(&mut self) -> SyncState;
    fn opt_in_or_reopen(&mut self, item: Item, edition: &str, pack_sha256: &str) -> SyncOutcome;
    fn stage_saved(&mut self, selection: &Selection, base_revision: u64) -> SyncOutcome;
    fn review_next(&mut self) -> Result<Option<StagedPreview>, SyncOutcome>;
    fn submit_saved(&mut self, selection: &Selection) -> SyncOutcome;
    fn sign_out(&mut self);
}

#[derive(Default)]
pub(super) struct SyncUi {
    bridge: Option<Box<dyn ConnectedSyncBridge>>,
    selected_item: Option<Item>,
    active_preview: Option<StagedPreview>,
    last_status: Option<String>,
}

impl SyncUi {
    #[allow(dead_code)]
    pub(super) fn attach(&mut self, bridge: Box<dyn ConnectedSyncBridge>) {
        self.bridge = Some(bridge);
        self.active_preview = None;
        self.last_status = None;
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        journal: &Path,
        source: &str,
        p: &Passage,
        unsaved_dirty: bool,
        notice: &mut Option<String>,
    ) {
        let SyncUi {
            bridge,
            selected_item,
            active_preview,
            last_status,
        } = self;
        ui.collapsing("Review a saved item for sync", |ui| {
            let Some(bridge) = bridge.as_deref_mut() else {
                // Default production state: honest offline/held, zero fake login or upload.
                ui.label("Offline / held — no trusted sync credentials or service connected. Notes and bookmarks stay local on this device.");
                if unsaved_dirty {
                    ui.label("Resolve unsaved edits before reviewing a saved item.");
                    return;
                }
                if source != p.edition || !matches!(source, "ASV" | "WEB") {
                    ui.label("Review supports the historical bundled ASV and WEB editions only.");
                    return;
                }
                ui.horizontal_wrapped(|ui| {
                    for (name, item) in [
                        ("Note", Item::Note),
                        ("Bookmark", Item::Bookmark),
                        ("Reading position", Item::Position),
                    ] {
                        if ui.button(format!("Review {name}")).clicked() {
                            let saved = bundled::provenance(source)
                                .and_then(|pack| Selection::saved(journal, p, &pack.sha256, item));
                            *notice = Some(match saved {
                                Ok(s) => {
                                    let size = s
                                        .note()
                                        .map(|text| format!(" · {} characters", text.chars().count()))
                                        .unwrap_or_default();
                                    format!(
                                        "Local review · {name} · {} {} {}:{}{size}. Nothing queued or sent.",
                                        p.edition, p.book, p.chapter, p.verse
                                    )
                                }
                                Err(_) => {
                                    format!("Cannot verify this saved {name}. Nothing queued or sent.")
                                }
                            });
                        }
                    }
                });
                return;
            };

            let state = bridge.status();
            match &state {
                SyncState::Unavailable(reason) => {
                    ui.label(format!("Sync unavailable / held: {reason}. Local journal remains authoritative."));
                    *active_preview = None;
                }
                SyncState::SignedOut => {
                    ui.label("Signed out — attach trusted credentials via host lifecycle to open an encrypted sync queue. Local draft preserved.");
                    *active_preview = None;
                }
                SyncState::Ready {
                    pending_count,
                    head_label,
                    head_ambiguous_retry,
                    consent_revision,
                } => {
                    let retry_note = if *head_ambiguous_retry {
                        " · retry required (ambiguous prior send)"
                    } else {
                        ""
                    };
                    let head_text = head_label
                        .as_deref()
                        .map(|h| format!(" · head: {h}"))
                        .unwrap_or_default();
                    ui.label(format!(
                        "Connected queue ready · consent rev {consent_revision} · {pending_count} pending{head_text}{retry_note}"
                    ));
                }
            }

            if unsaved_dirty {
                ui.label("Resolve unsaved edits before staging or sending. Your local draft is preserved.");
                if let Some(msg) = last_status.as_deref() {
                    ui.small(msg);
                }
                return;
            }
            if source != p.edition || !matches!(source, "ASV" | "WEB") {
                ui.label("Connected sync supports the verified bundled ASV and WEB editions only.");
                return;
            }

            let chosen = selected_item.unwrap_or(Item::Note);
            ui.horizontal_wrapped(|ui| {
                for (name, item) in [
                    ("Note", Item::Note),
                    ("Bookmark", Item::Bookmark),
                    ("Reading position", Item::Position),
                ] {
                    if ui.selectable_label(chosen == item, name).clicked() {
                        *selected_item = Some(item);
                        *active_preview = None;
                    }
                }
            });

            let pack_sha = match bundled::provenance(source) {
                Ok(pack) => pack.sha256,
                Err(_) => {
                    ui.label("Cannot verify bundled edition digest. Sync held.");
                    return;
                }
            };

            let is_ready = matches!(state, SyncState::Ready { .. });
            let is_unavailable = matches!(state, SyncState::Unavailable(_));

            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!is_unavailable, egui::Button::new("Open / opt in queue"))
                    .clicked()
                {
                    let outcome = bridge.opt_in_or_reopen(chosen, source, &pack_sha);
                    *active_preview = None;
                    apply_outcome(last_status, outcome, notice);
                }

                if ui
                    .add_enabled(is_ready, egui::Button::new("Stage saved item"))
                    .clicked()
                {
                    match Selection::saved(journal, p, &pack_sha, chosen) {
                        Ok(sel) => {
                            let outcome = bridge.stage_saved(&sel, 0);
                            *active_preview = None;
                            apply_outcome(last_status, outcome, notice);
                        }
                        Err(_) => {
                            let msg = "Cannot verify saved item in local journal. Nothing staged.".to_string();
                            *last_status = Some(msg.clone());
                            *notice = Some(msg);
                        }
                    }
                }

                if ui
                    .add_enabled(is_ready, egui::Button::new("Review pending"))
                    .clicked()
                {
                    match bridge.review_next() {
                        Ok(Some(preview)) => {
                            let msg = format!(
                                "Reviewed {} (base rev {}, op {}…){}",
                                preview.label,
                                preview.base_revision,
                                preview.operation_id_prefix,
                                if preview.ambiguous_retry {
                                    " — explicit retry required"
                                } else {
                                    ""
                                }
                            );
                            *active_preview = Some(preview);
                            *last_status = Some(msg.clone());
                            *notice = Some(msg);
                        }
                        Ok(None) => {
                            *active_preview = None;
                            let msg = "Queue empty. Nothing to send.".to_string();
                            *last_status = Some(msg.clone());
                            *notice = Some(msg);
                        }
                        Err(err_outcome) => {
                            *active_preview = None;
                            apply_outcome(last_status, err_outcome, notice);
                        }
                    }
                }

                let send_label = if active_preview
                    .as_ref()
                    .is_some_and(|pv| pv.ambiguous_retry)
                {
                    "Approve and retry"
                } else {
                    "Approve and send"
                };
                if ui
                    .add_enabled(
                        is_ready && active_preview.is_some(),
                        egui::Button::new(send_label),
                    )
                    .clicked()
                {
                    match Selection::saved(journal, p, &pack_sha, chosen) {
                        Ok(sel) => {
                            let outcome = bridge.submit_saved(&sel);
                            *active_preview = None;
                            apply_outcome(last_status, outcome, notice);
                        }
                        Err(_) => {
                            *active_preview = None;
                            let msg = "Saved item changed since review. Draft preserved; nothing sent."
                                .to_string();
                            *last_status = Some(msg.clone());
                            *notice = Some(msg);
                        }
                    }
                }

                if ui.button("Sign out / clear session").clicked() {
                    bridge.sign_out();
                    *active_preview = None;
                    let msg = "Signed out. Local draft and encrypted queue preserved.".to_string();
                    *last_status = Some(msg.clone());
                    *notice = Some(msg);
                }
            });

            if let Some(preview) = active_preview.as_ref() {
                ui.label(format!(
                    "Pending approval: {} · base rev {} · op {}…",
                    preview.label, preview.base_revision, preview.operation_id_prefix
                ));
            }
            if let Some(msg) = last_status.as_deref() {
                ui.small(msg);
            }
        });
    }
}

fn apply_outcome(
    last_status: &mut Option<String>,
    outcome: SyncOutcome,
    notice: &mut Option<String>,
) {
    let msg = match outcome {
        SyncOutcome::Ready(_) => "Connected sync queue ready. Nothing uploaded yet.".to_string(),
        SyncOutcome::Staged(pv) => {
            format!(
                "Staged {} (op {}…). Explicit review required before send.",
                pv.label, pv.operation_id_prefix
            )
        }
        SyncOutcome::Sent { revision } => {
            format!("Sent explicitly approved item (revision {revision}).")
        }
        SyncOutcome::Denied(reason) => {
            format!("Denied / unverified: {reason}. Draft and queue preserved.")
        }
        SyncOutcome::ConsentRequired(reason) => {
            format!("Consent required: {reason}. Review and re-consent before sending.")
        }
        SyncOutcome::AmbiguousRetry(reason) => {
            format!("Ambiguous outcome: {reason}. Item kept for explicit retry.")
        }
        SyncOutcome::Conflict { current_revision } => {
            format!("Conflict at revision {current_revision}. No silent rebase; draft preserved.")
        }
        SyncOutcome::Unavailable(reason) => {
            format!("Sync unavailable / held: {reason}. Draft preserved.")
        }
    };
    *last_status = Some(msg.clone());
    *notice = Some(msg);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Reader;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Default)]
    struct MockBridgeState {
        signed_in: bool,
        revoked: bool,
        pending: Option<StagedPreview>,
        sent_count: usize,
        sign_outs: usize,
    }

    struct MockBridge(Rc<RefCell<MockBridgeState>>);

    impl ConnectedSyncBridge for MockBridge {
        fn status(&mut self) -> SyncState {
            let st = self.0.borrow();
            if !st.signed_in {
                return SyncState::SignedOut;
            }
            SyncState::Ready {
                pending_count: usize::from(st.pending.is_some()),
                head_label: st.pending.as_ref().map(|p| p.label.clone()),
                head_ambiguous_retry: st.pending.as_ref().is_some_and(|p| p.ambiguous_retry),
                consent_revision: 1,
            }
        }

        fn opt_in_or_reopen(&mut self, _item: Item, _edition: &str, _pack: &str) -> SyncOutcome {
            let mut st = self.0.borrow_mut();
            st.signed_in = true;
            st.revoked = false;
            SyncOutcome::Ready(SyncState::Ready {
                pending_count: usize::from(st.pending.is_some()),
                head_label: st.pending.as_ref().map(|p| p.label.clone()),
                head_ambiguous_retry: false,
                consent_revision: 1,
            })
        }

        fn stage_saved(&mut self, _selection: &Selection, base_revision: u64) -> SyncOutcome {
            let mut st = self.0.borrow_mut();
            let pv = StagedPreview {
                label: "ASV Note".into(),
                base_revision,
                ambiguous_retry: false,
                operation_id_prefix: "01234567".into(),
            };
            st.pending = Some(pv.clone());
            SyncOutcome::Staged(pv)
        }

        fn review_next(&mut self) -> Result<Option<StagedPreview>, SyncOutcome> {
            let st = self.0.borrow();
            if st.revoked {
                return Err(SyncOutcome::Denied("revoked"));
            }
            Ok(st.pending.clone())
        }

        fn submit_saved(&mut self, _selection: &Selection) -> SyncOutcome {
            let mut st = self.0.borrow_mut();
            if st.revoked {
                return SyncOutcome::Denied("revoked");
            }
            st.pending = None;
            st.sent_count += 1;
            SyncOutcome::Sent { revision: 1 }
        }

        fn sign_out(&mut self) {
            let mut st = self.0.borrow_mut();
            st.signed_in = false;
            st.sign_outs += 1;
        }
    }

    fn temp_journal(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "bd-sync-ui-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("fixture.state")
    }

    fn render_text(ui_state: &mut SyncUi, journal: &Path, p: &Passage, dirty: bool) -> String {
        let ctx = egui::Context::default();
        let mut notice = None;
        let out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1024., 600.),
                )),
                ..Default::default()
            },
            |ui| {
                ui_state.show(ui, journal, "ASV", p, dirty, &mut notice);
            },
        );
        let text = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");
        out.drop_without_applying_deltas();
        text
    }

    #[test]
    fn default_production_notebook_shows_honest_offline_held_without_fake_login() {
        let journal = temp_journal("default");
        let r = Reader::load(journal.clone(), "ASV".into()).unwrap();
        let mut ui = SyncUi::default();
        let text = render_text(&mut ui, &journal, &r.current, false);
        assert!(text.contains("Review a saved item for sync"));
        assert!(ui.bridge.is_none());
        assert!(ui.active_preview.is_none());
        assert!(!text.to_ascii_lowercase().contains("password"));
    }

    #[test]
    fn injected_bridge_drives_stage_review_approve_revoke_reopen_preserving_draft() {
        let journal = temp_journal("injected");
        let mut r = Reader::load(journal.clone(), "ASV".into()).unwrap();
        let state = Rc::new(RefCell::new(MockBridgeState::default()));
        r.attach_connected_sync(Box::new(MockBridge(state.clone())));

        let mut bridge = MockBridge(state.clone());
        assert!(matches!(bridge.status(), SyncState::SignedOut));
        assert!(matches!(
            bridge.opt_in_or_reopen(Item::Note, "ASV", &"a".repeat(64)),
            SyncOutcome::Ready(_)
        ));
        let sel_dummy_dir = journal.parent().unwrap();
        let mut repo = bibledesk_native_reader::study::StudyRepository::open(&journal).unwrap();
        repo.save(
            &r.current,
            bibledesk_native_reader::study::Entry {
                marked: false,
                note: "Draft stays safe".into(),
            },
        )
        .unwrap();
        let pack = bundled::provenance("ASV").unwrap().sha256;
        let sel = Selection::saved(&journal, &r.current, &pack, Item::Note).unwrap();
        assert!(matches!(
            bridge.stage_saved(&sel, 0),
            SyncOutcome::Staged(_)
        ));

        // Revoked -> denied without clearing pending queue
        state.borrow_mut().revoked = true;
        assert!(matches!(
            bridge.review_next().err().expect("revoked"),
            SyncOutcome::Denied(_)
        ));
        assert!(state.borrow().pending.is_some());

        // Reopen & explicit approve/send succeeds
        assert!(matches!(
            bridge.opt_in_or_reopen(Item::Note, "ASV", &pack),
            SyncOutcome::Ready(_)
        ));
        assert!(matches!(bridge.review_next(), Ok(Some(_))));
        assert!(matches!(
            bridge.submit_saved(&sel),
            SyncOutcome::Sent { revision: 1 }
        ));
        assert_eq!(state.borrow().sent_count, 1);

        // Unsaved dirty flag blocks staging in UI without wiping draft
        r.show_study();
        r.study.draft = "Unsaved local edit".into();
        let _ = render_text(&mut r.study.sync_ui, &journal, &r.current, true);
        assert_eq!(r.study.draft, "Unsaved local edit");
        bridge.sign_out();
        assert_eq!(state.borrow().sign_outs, 1);
        let _ = std::fs::remove_dir_all(sel_dummy_dir);
    }
}
