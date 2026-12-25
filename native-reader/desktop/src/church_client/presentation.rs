//! Shared Church presentation: only authored content and typed service fields.
use eframe::egui;

pub(super) fn metadata(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).small().strong());
}
pub(super) fn title(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let response = ui.add(egui::Label::new(egui::RichText::new(text).heading()).wrap());
    ui.add_space(6.);
    response
}
pub(super) fn body(ui: &mut egui::Ui, text: &str) {
    // Only explicit author markup. No speaker, date, or meaning inferred.
    // Plain paragraphs/lines retain their text, and no stored bytes change.
    for (i,line) in text.lines().enumerate() {
        if i != 0 && line.is_empty() {
            ui.add_space(8.);
        } else if let Some(section) = line.strip_prefix("## ").filter(|s| !s.trim().is_empty()) {
            ui.add_space(4.);
            ui.add(egui::Label::new(egui::RichText::new(section).strong()).wrap());
        } else {
            ui.add(egui::Label::new(line).wrap());
        }
    }
}
pub(super) fn scripture(ui: &mut egui::Ui, edition: &str, address: &str, verse: &str) {
    crate::surface_card(ui).show(ui, |ui| {
        metadata(ui,"Scripture reference");
        ui.strong(format!("{edition}  |  {address}"));
        ui.add(egui::Label::new(verse).wrap());
    });
}
pub(super) fn section_outline(kind: &str) -> Option<&'static str> {
    match kind {
        "Sermon" => Some("## Scripture\n\n## Main points\n\n## Application\n\n## Closing"),
        "Devotional" => Some("## Scripture\n\n## Reflection\n\n## Prayer"),
        "Announcement" => Some("## Details\n\n## When and where\n\n## Next steps"),
        _ => None,
    }
}
pub(super) fn template_only(kind: &str, body: &str) -> bool {
    let Some(template) = section_outline(kind) else {return false;};
    let headings: Vec<_> = template.lines().filter(|s|!s.is_empty()).collect();
    // Refuse publishing the empty outline. Existing saved text is never rewritten.
    body.lines().filter(|s|!s.trim().is_empty()).all(|s|headings.contains(&s.trim()))
}

#[test]
fn presentation_presets_are_empty_outlines_not_published_content() {
    for kind in ["Sermon","Devotional","Announcement"] {
        let template=section_outline(kind).unwrap();
        assert!(template_only(kind,template));
        assert!(template_only(kind,&format!("\n{template}\n  ")));
        assert!(!template_only(kind,&format!("{template}\nMy own authored content")));
    }
    assert!(section_outline("Unsupported").is_none());
    assert!(!template_only("Unsupported","Existing content"));
}
