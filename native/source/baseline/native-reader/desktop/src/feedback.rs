use super::{draft, egui};

#[derive(Default)]
pub(super) struct Feedback {
    pub open: bool,
    topic: usize,
    summary: String,
    details: String,
    share: bool,
    reviewed: bool,
    include_build: bool,
    timings: Option<Timings>,
    snapshot: Option<String>,
    notice: &'static str,
}

#[derive(Default)]
struct Timings {
    total: u32,
    over_50_ms: u32,
}

impl Feedback {
    fn set_timing(&mut self, enabled: bool) {
        self.timings = enabled.then(Timings::default);
        self.reset_consent();
    }
    pub(super) fn start_sample(&self) -> Option<std::time::Instant> {
        self.timings.as_ref().map(|_| std::time::Instant::now())
    }
    pub(super) fn record_sample(&mut self, elapsed: std::time::Duration) {
        if let Some(t) = &mut self.timings {
            t.total = t.total.saturating_add(1);
            if elapsed > std::time::Duration::from_millis(50) {
                t.over_50_ms = t.over_50_ms.saturating_add(1);
            }
        }
    }
    fn capture(&self) -> Option<String> {
        let t = self.timings.as_ref()?;
        if t.total == 0 { return None; }
        Some(format!("UI processing over 50 ms on {} of {} passes.", t.over_50_ms, t.total))
    }
    pub(super) fn telemetry_controls(&mut self, ui: &mut egui::Ui) {
        let mut enabled = self.timings.is_some();
        if ui.checkbox(&mut enabled, "Measure app performance on this device for this session").changed() {
            self.set_timing(enabled);
        }
        ui.small("Counts interface updates and those taking over 50 ms. No reading activity, notes or identifiers. No uploads. Turning this off or exiting clears the counters immediately.");
        if let Some(t) = &self.timings {
            ui.label(format!("{} interface updates measured, {} over 50 ms", t.total, t.over_50_ms));
            ui.small("You can add a snapshot to an F1 draft. A draft already copied or opened in another app remains there.");
        }
        ui.horizontal_wrapped(|ui| {
            ui.hyperlink_to("Privacy", "https://bibledesk.up.railway.app/privacy");
            ui.hyperlink_to("Terms and sources", "https://bibledesk.up.railway.app/terms");
        });
    }

    pub(super) fn reset_consent(&mut self) {
        self.include_build = false;
        self.snapshot = None;
        self.reviewed = false;
        self.share = false;
        self.notice = "";
    }

    pub fn panel(&mut self, ui: &mut egui::Ui) {
        let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        ui.add_space(12.);
        egui::ScrollArea::vertical().id_salt("feedback").show(ui, |ui| {
            ui.set_max_width(680.);
            ui.spacing_mut().interact_size.y = 38.;
            ui.horizontal_wrapped(|ui| {
                ui.heading("Feedback");
                if ui.button("Back to BibleDesk").clicked() || esc {
                    self.open=false;
                    self.reset_consent();
                }
            });
            ui.label("Prepare a draft for BibleDesk support. Only you can send it from your email app.");
            ui.label("Leave out names, prayer requests, private notes and passwords. No files are attached. Sending email reveals your email address.");
            ui.collapsing("Performance telemetry and privacy", |ui| self.telemetry_controls(ui));
            let mut changed=false;
            ui.horizontal_wrapped(|ui|{
                for (i,label) in draft::TOPICS.iter().enumerate() {
                    changed |= ui.radio_value(&mut self.topic,i,*label).changed();
                }
            });
            let label=ui.strong("Summary (required, up to 160 characters)");
            changed |= ui.add(egui::TextEdit::singleline(&mut self.summary).char_limit(160)
                .desired_width(f32::INFINITY)).labelled_by(label.id).changed();
            let label=ui.label("Details or steps to reproduce (optional, up to 900 characters)");
            changed |= ui.add(egui::TextEdit::multiline(&mut self.details).char_limit(900)
                .desired_rows(3).desired_width(f32::INFINITY)).labelled_by(label.id).changed();
            if changed {self.reset_consent();}
            let valid=draft::message(self.topic,&self.summary,&self.details,false).is_some();
            changed |= ui.add_enabled(valid,egui::Checkbox::new(&mut self.share,
                "Allow a reviewer to prepare a redacted issue for ShadowWalkerNC/BibleDesk on GitHub (optional). No issue is posted here.")).changed();
            changed |= ui.add_enabled(valid, egui::Checkbox::new(&mut self.include_build, "Include app version and platform (Windows x64) in this draft only")).changed();
            if self.timings.is_some() {
                let mut include = self.snapshot.is_some();
                if ui.add_enabled(valid && self.capture().is_some(), egui::Checkbox::new(&mut include,
                    "Include a snapshot of performance counts in this draft only")).changed() {
                    self.snapshot = if include { self.capture() } else { None };
                    changed = true;
                }
            }
            if changed {self.reviewed=false;self.notice="";}
            ui.separator();
            ui.label("Nothing is sent automatically. Uncheck an option to remove those details before sending.");
            ui.strong("Review your draft");
            if let Some(mut body)=draft::message(self.topic,&self.summary,&self.details,self.share) {
                if self.include_build {
                    body.push_str(concat!("\n\nBibleDesk ", env!("BIBLEDESK_PRODUCT_VERSION"), " • Windows x64"));
                }
                if let Some(snapshot) = &self.snapshot {
                    body.push_str("\n");
                    body.push_str(snapshot);
                }
                let preview=draft::preview(&body);
                ui.label(&preview);
                if ui.checkbox(&mut self.reviewed,"I reviewed this draft and want to copy it or open my email app.").changed() {
                    self.notice="";
                }
                let url=draft::mailto(&body);
                if url.is_none(){ui.label("This draft is too long for an email link. Copy it instead.");}
                ui.horizontal_wrapped(|ui|{
                    if ui.add_enabled(self.reviewed && url.is_some(),egui::Button::new("Open email draft")).clicked(){
                        self.notice=if url.as_deref().is_some_and(open_mail){
                            "Email app requested. Check your draft there. Delivery is unconfirmed."
                        }else{"Could not open an email app. Copy the draft instead. Nothing was sent."};
                    }
                    if ui.add_enabled(self.reviewed,egui::Button::new("Copy draft")).clicked(){
                        ui.ctx().copy_text(preview);
                        self.notice="Copy requested. Nothing was sent.";
                    }
                });
            } else if self.summary.trim().is_empty() {
                ui.label("Enter a summary to preview your draft.");
            } else {
                ui.label("Shorten the text or remove unsupported characters.");
            }
            if ui.button("Clear draft").clicked(){
                *self=Self{open:true,notice:"Draft cleared.",..Default::default()};
            }
            ui.strong(if self.notice.is_empty(){"Local draft only. Nothing has been submitted."}else{self.notice});
        });
    }
}

#[cfg(windows)]
fn open_mail(url: &str) -> bool {
    use std::ptr::null;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    let link: Vec<u16> = url.encode_utf16().chain([0]).collect();
    // SAFETY: the fixed mailto URI and percent-encoded body are one UTF-16
    // argument, terminated here and kept alive through this synchronous call.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            windows_sys::core::w!("open"),
            link.as_ptr(),
            null(),
            null(),
            1,
        )
    };
    result as isize > 32
}
#[cfg(not(windows))]
fn open_mail(_: &str) -> bool {
    false
}

#[cfg(test)]
mod consent_tests {
    use super::*;
    #[test]
    fn local_counters_require_consent_freeze_and_clear() {
        let mut f = Feedback::default();
        assert!(f.start_sample().is_none());
        f.record_sample(std::time::Duration::from_secs(1));
        assert_eq!(f.capture(), None);
        f.set_timing(true);
        assert!(f.start_sample().is_some());
        f.record_sample(std::time::Duration::from_millis(50));
        f.record_sample(std::time::Duration::from_millis(51));
        assert!(f.snapshot.is_none());
        f.snapshot = f.capture();
        f.record_sample(std::time::Duration::from_secs(1));
        assert_eq!(f.snapshot.as_deref(),Some("UI processing over 50 ms on 1 of 2 passes."));
        f.reset_consent();
        assert!(f.snapshot.is_none());
        assert_eq!(f.capture().as_deref(),Some("UI processing over 50 ms on 2 of 3 passes."));
        f.snapshot=f.capture();
        f.reviewed=true;
        f.set_timing(false);
        assert!(!f.reviewed && f.timings.is_none() && f.snapshot.is_none());
        f.set_timing(true);
        assert!(f.capture().is_none());
    }
    #[test]
    fn resetting_permissions_preserves_text() {
        let mut form = Feedback { summary: "Synthetic issue".into(), include_build: true,
            reviewed: true, share: true, ..Default::default() };
        form.reset_consent();
        assert!(!form.include_build && !form.reviewed && !form.share);
        assert_eq!(form.summary, "Synthetic issue");
    }
}
