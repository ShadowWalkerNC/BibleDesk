use super::egui;
use egui::{pos2, vec2, Color32, Role, Stroke, WidgetInfo};

pub(super) const ITEMS: [(&str, &str, &str); 7] = [
    ("Read", "Read", "Read Scripture"),
    ("Notebook", "Notes", "Notes and highlights"),
    ("Prayer Atlas", "Atlas", "Prayer Atlas"),
    ("Church", "Church", "Church and optional hosted sign-in"),
    ("Library", "Library", "Library and editions"),
    ("Settings", "Prefs", "Preferences"),
    ("Documents", "Docs", "Study documents"),
];

// Draw in a 20-unit square, independent of emoji support and installed fonts.
fn symbol(ui: &egui::Ui, name: &str, center: egui::Pos2, color: Color32) {
    let stroke = Stroke::new(1.55, color);
    let at = |x: f32, y: f32| center + vec2(x - 10., y - 10.);
    let line = |points: &[(u8, u8)]| {
        for pair in points.windows(2) {
            let p = |(x, y)| at(x as f32, y as f32);
            ui.painter().line_segment([p(pair[0]), p(pair[1])], stroke);
        }
    };
    match name {
        "Read" => {
            line(&[
                (10, 5),
                (6, 3),
                (1, 3),
                (1, 15),
                (6, 15),
                (10, 17),
                (14, 15),
                (19, 15),
                (19, 3),
                (14, 3),
                (10, 5),
                (10, 17),
            ]);
        }
        "Notebook" => {
            line(&[(4, 2), (17, 2), (17, 18), (4, 18), (4, 2)]);
            for y in [5, 10, 15] {
                line(&[(2, y), (6, y)]);
            }
            line(&[(9, 7), (14, 7)]);
            line(&[(9, 11), (14, 11)]);
        }
        "Prayer Atlas" => {
            ui.painter().circle_stroke(center, 8.5, stroke);
            line(&[(2, 10), (18, 10)]);
            line(&[
                (10, 2),
                (7, 6),
                (7, 14),
                (10, 18),
                (13, 14),
                (13, 6),
                (10, 2),
            ]);
        }
        "Church" => {
            line(&[(10, 1), (10, 7)]);
            line(&[(7, 4), (13, 4)]);
            line(&[(1, 13), (10, 7), (19, 13)]);
            line(&[(4, 11), (4, 18), (16, 18), (16, 11)]);
            line(&[(9, 18), (9, 14), (11, 14), (11, 18)]);
        }
        "Library" => {
            for x in [2, 6, 10] {
                line(&[(x, 3), (x, 17)]);
            }
            line(&[(13, 4), (18, 17)]);
            line(&[(1, 18), (19, 18)]);
        }
        "Settings" => {
            ui.painter().circle_stroke(center, 5.7, stroke);
            ui.painter().circle_stroke(center, 2., stroke);
            for i in 0..8 {
                let d = egui::Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4);
                ui.painter().line_segment(
                    [center + d * 5.5, center + d * 8.6],
                    Stroke::new(2.7, color),
                );
            }
        }
        "Documents" => {
            line(&[(4, 2), (12, 2), (17, 7), (17, 18), (4, 18), (4, 2)]);
            line(&[(12, 2), (12, 7), (17, 7)]);
            line(&[(7, 10), (14, 10)]);
            line(&[(7, 14), (14, 14)]);
        }
        _ => {}
    }
}

pub(super) fn item(
    ui: &mut egui::Ui,
    item: (&str, &str, &str),
    expanded: bool,
    selected: bool,
    locked: bool,
    height: f32,
) -> egui::Response {
    let (name, short, tip) = item;
    let enabled = !locked || selected;
    let ink = if !enabled {
        Color32::from_gray(165)
    } else if selected {
        Color32::from_rgb(225, 190, 126)
    } else {
        Color32::from_rgb(229, 235, 243)
    };
    let bg = if selected {
        Color32::from_rgb(46, 67, 89)
    } else {
        Color32::from_rgb(20, 34, 52)
    };
    let size = vec2(ui.available_width(), height);
    let r = ui.add_enabled(enabled, egui::Button::new("").min_size(size).fill(bg));
    r.widget_info(|| WidgetInfo::selected(Role::Button, enabled, selected, tip));
    let rect = r.rect;
    let (icon, text, align, label, font) = if expanded {
        (
            pos2(rect.left() + 15., rect.center().y),
            pos2(rect.left() + 31., rect.center().y),
            egui::Align2::LEFT_CENTER,
            name,
            14.,
        )
    } else {
        (
            pos2(rect.center().x, rect.top() + 11.),
            pos2(rect.center().x, rect.bottom() - 2.),
            egui::Align2::CENTER_BOTTOM,
            short,
            11.,
        )
    };
    symbol(ui, name, icon, ink);
    ui.painter()
        .text(text, align, label, egui::FontId::proportional(font), ink);
    let hint = if enabled {
        tip
    } else {
        "Save or discard changes before switching pages."
    };
    if r.has_focus() {
        r.show_tooltip_text(hint);
    }
    r.on_hover_text(hint).on_disabled_hover_text(hint)
}
