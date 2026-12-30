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
    notice: &'static str,
}

impl Feedback {
    pub(super) fn reset_consent(&mut self) {
        self.include_build = false;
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
            changed |= ui.checkbox(&mut self.include_build, "Include app version and platform (Windows x64) in this draft only").changed();
            if changed {self.reviewed=false;self.notice="";}
            ui.separator();
            ui.label("Automatic telemetry is off. Uncheck the option to remove those details before sending.");
            ui.strong("Review your draft");
            if let Some(mut body)=draft::message(self.topic,&self.summary,&self.details,self.share) {
                if self.include_build {
                    body.push_str(concat!("\n\nBibleDesk ", env!("BIBLEDESK_PRODUCT_VERSION"), " • Windows x64"));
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
    fn resetting_permissions_preserves_text() {
        let mut form = Feedback { summary: "Synthetic issue".into(), include_build: true,
            reviewed: true, share: true, ..Default::default() };
        form.reset_consent();
        assert!(!form.include_build && !form.reviewed && !form.share);
        assert_eq!(form.summary, "Synthetic issue");
    }
}
