use super::*;
use bibledesk_native_reader::reading_plan::{DAYS, ReadingPlanRepository, reflection};
impl Reader {
    pub(super) fn plan_panel(&mut self, ui: &mut egui::Ui) -> Option<Passage> {
        if self.guided_panel(ui){return None;}
        let mut practice=false;
        ui.horizontal_wrapped(|ui|{ui.heading("Gospel of John");practice=ui.button("Practice").on_hover_text("Optional guided practice").clicked();});
        if practice{self.workspace.open_learning();ui.ctx().request_repaint();return None;}
        ui.label("Read one chapter a day at your own pace. ASV and WEB share progress.");
        let ed = self.current.edition.as_str();
        if !matches!(ed, "ASV" | "WEB") {
            ui.label("Choose ASV or WEB to start.");
            return None;
        }
        let repo = match self.workspace.plan.get_or_insert_with(|| {
            ReadingPlanRepository::open(&self.journal).map_err(|e| e.to_string())
        }) {
            Ok(repo) => repo,
            Err(e) => {
                ui.label(format!("Cannot read progress. File unchanged. {e}"));
                return None;
            }
        };
        ui.strong(format!("{} of {} complete", repo.total_completed(), DAYS));
        let mut jump = None;
        let address = |day: usize| {
            Passage::new("John", day as u16, 1, ed)
                .ok()
                .filter(|p| self.catalog.lookup(p).is_some())
        };
        if let Some(day) = repo.next_day() {
            if let Some(p) = address(day) {
                if ui
                    .button(format!("Continue next chapter: John {day}"))
                    .clicked()
                {
                    jump = Some(p);
                }
                if let Some(prompt) = reflection(day) {
                    ui.label("Reflection");
                    ui.label(prompt);
                    ui.small("Use notes for your own observations.");
                }
            } else {
                ui.label(format!("John {day} unavailable in {ed}"));
            }
        } else {
            ui.label("Plan complete. Revisit any chapter below.");
        }
        if self.current.book == "John" && (1..=DAYS).contains(&(self.current.chapter as usize)) {
            let day = self.current.chapter as usize;
            let mut checked = repo.completed(day);
            if ui
                .checkbox(&mut checked, format!("Mark current chapter {day} complete"))
                .changed()
            {
                if let Err(e) = repo.set_completed(day, checked) {
                    self.error = Some(format!("Progress not saved. {e}"));
                }
            }
        }
        egui::ScrollArea::vertical()
            .id_salt("john-plan-chapters")
            .max_height(270.)
            .show(ui, |ui| {
                for day in 1..=DAYS {
                    ui.separator();
                    let Some(p) = address(day) else {
                        ui.label(format!("John {day} unavailable in {ed}"));
                        continue;
                    };
                    if ui
                        .button(format!("Day {day} | John {day} ({ed})"))
                        .clicked()
                    {
                        jump = Some(p);
                    }
                    let mut completed = repo.completed(day);
                    if ui
                        .checkbox(&mut completed, format!("Completed day {day}"))
                        .changed()
                    {
                        if let Err(e) = repo.set_completed(day, completed) {
                            self.error = Some(format!("Progress not saved. {e}"));
                        }
                    }
                }
            });
        jump
    }
}
#[test]
fn reading_plan_reopen() {
    let dir = std::env::temp_dir().join(format!(
        "bd-plan-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let j = dir.join("reading.state");
    std::fs::write(
        j.with_extension("state.john-1-3.v1.json"),
        b"[true,true,false]",
    )
    .unwrap();
    let click = test_clicks(egui::Context::default(), std::cell::Cell::new(true));
    let mut r = Reader::startup(j.clone()).unwrap();
    r.workspace.desk = true;
    let origin = r.current.clone();
    click(&mut r, "Reading plan");
    click(&mut r, "Continue next chapter: John 3");
    assert_eq!(r.current, Passage::new("John", 3, 1, "ASV").unwrap());
    click(&mut r, "Mark current chapter 3 complete");
    click(&mut r, "Continue next chapter: John 4");
    assert_eq!(r.current, Passage::new("John", 4, 1, "ASV").unwrap());
    click(&mut r, "Mark current chapter 4 complete");
    click(&mut r, "Back one passage");
    assert_eq!(r.current, Passage::new("John", 3, 1, "ASV").unwrap());
    drop(r);
    let mut r = Reader::startup(j.clone()).unwrap();
    r.workspace.desk = true;
    click(&mut r, "Reading plan");
    assert_eq!(
        r.workspace
            .plan
            .as_ref()
            .unwrap()
            .as_ref()
            .ok()
            .unwrap()
            .next_day(),
        Some(5)
    );
    click(&mut r, "Continue next chapter: John 5");
    assert_eq!(r.current, Passage::new("John", 5, 1, "ASV").unwrap());
    assert_ne!(r.current, origin);
    assert_eq!(
        ReadingPlanRepository::open(&j).unwrap().total_completed(),
        4
    );
}
