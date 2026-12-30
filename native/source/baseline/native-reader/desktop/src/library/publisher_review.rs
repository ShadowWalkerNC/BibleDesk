//! Comparison remains read-only. Separate reading requires an explicit action.
#[cfg(feature = "publisher-reading")]
pub(crate) mod reading;
use crate::{bundled, egui};
use bibledesk_native_reader::{
    catalog::Catalog,
    publisher::{self, Pack},
    Passage,
};
use std::{fs, io, path::Path};

struct Comparison {
    at: Passage,
    edition: &'static publisher::Edition,
    slots: Vec<Option<String>>,
    selected: usize,
}

#[derive(Default)]
pub(super) struct Preview {
    comparison: Option<Comparison>,
    #[cfg(feature = "publisher-reading")]
    pub(super) requested: Option<Passage>,
    error: Option<(Passage, String)>,
}

fn plain(path: &Path, directory: bool) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(io::Error::other("Review paths must not be reparse points"));
        }
    }
    if meta.is_symlink()
        || (if directory {
            !meta.is_dir()
        } else {
            !meta.is_file()
        })
    {
        return Err(io::Error::other("Expected a plain review folder and file"));
    }
    Ok(())
}

pub(super) fn folder() -> io::Result<std::path::PathBuf> {
    let exe = std::env::current_exe()?;
    Ok(exe
        .parent()
        .ok_or_else(|| io::Error::other("No review directory"))?
        .join("publisher-review"))
}

fn open_pack(folder: &Path, requested: &str, at: &Passage) -> io::Result<Pack> {
    let edition = publisher::registered(requested)
        .ok_or_else(|| io::Error::other("Choose an exact dated publisher edition"))?;
    if edition.historical_id != at.edition {
        return Err(io::Error::other(
            "Select the matching historical edition first",
        ));
    }
    let origin = bundled::provenance(&at.edition)?;
    if !origin
        .sha256
        .eq_ignore_ascii_case(edition.historical_sha256)
    {
        return Err(io::Error::other("Historical edition identity mismatch"));
    }
    let name = match edition.historical_id {
        "ASV" => "asv.json",
        "WEB" => "web.json",
        _ => return Err(io::Error::other("Unregistered source")),
    };
    #[cfg(windows)]
    if !matches!(folder.components().next(), Some(std::path::Component::Prefix(prefix))
        if matches!(prefix.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
    {
        return Err(io::Error::other("Use a local review folder"));
    }
    plain(folder, true)?;
    let path = folder.join(name);
    plain(&path, false)?;
    Pack::read_verified(requested, fs::File::open(path)?)
}

fn load(folder: &Path, requested: &str, at: &Passage) -> io::Result<Comparison> {
    let pack = open_pack(folder, requested, at)?;
    let edition = pack.edition();
    let slots = pack
        .compare_chapter(at, edition.historical_sha256)?
        .into_iter()
        .map(|slot| slot.map(str::to_owned))
        .collect();
    Ok(Comparison {
        at: at.clone(),
        edition,
        slots,
        selected: usize::from(at.verse) - 1,
    })
}

impl Preview {
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, catalog: &Catalog, at: &Passage) {
        self.panel(ui, catalog, at, |id| {
            if !bundled::available(&at.edition) {
                return Err(io::Error::other("Historical source unavailable"));
            }
            let folder = folder()?;
            load(&folder, id, at)
        });
    }

    fn panel(
        &mut self,
        ui: &mut egui::Ui,
        catalog: &Catalog,
        at: &Passage,
        open: impl FnOnce(&str) -> io::Result<Comparison>,
    ) {
        let Some(edition) = publisher::EDITIONS
            .iter()
            .find(|e| e.historical_id == at.edition)
        else {
            self.clear();
            return;
        };
        if catalog.imported_sha256().is_some() || catalog.lookup(at).is_none() {
            self.clear();
            return;
        }
        if self
            .comparison
            .as_ref()
            .is_some_and(|c| c.at != *at || c.edition.id != edition.id)
            || self.error.as_ref().is_some_and(|(p, _)| p != at)
        {
            self.clear();
        }
        ui.separator();
        ui.heading("Private edition comparison");
        ui.label(format!("{} · {}", edition.title, publisher::REVISION));
        ui.label("Read-only preview. Your reading position, notes and bookmarks stay with the original edition.");
        if ui
            .button(format!(
                "Compare {} {}:{} with eBible.org",
                at.book, at.chapter, at.verse
            ))
            .clicked()
        {
            self.clear();
            match open(edition.id) {
                Ok(comparison) => self.comparison = Some(comparison),
                Err(e) => self.error = Some((at.clone(), format!("Preview unavailable. {e}"))),
            }
        }
        if let Some((_, error)) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        let Some(c) = &mut self.comparison else {
            return;
        };
        let mut close = false;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(c.selected > 0, egui::Button::new("Previous slot"))
                .clicked()
            {
                c.selected -= 1;
            }
            if ui
                .add_enabled(
                    c.selected + 1 < c.slots.len(),
                    egui::Button::new("Next slot"),
                )
                .clicked()
            {
                c.selected += 1;
            }
            close = ui.button("Close comparison").clicked();
        });
        let mut original = at.clone();
        original.verse = (c.selected + 1) as u16;
        ui.strong(format!(
            "{} {}:{}",
            original.book, original.chapter, original.verse
        ));
        ui.label(format!(
            "Historical {} · {}",
            original.edition, edition.historical_sha256
        ));
        ui.label(
            catalog
                .lookup(&original)
                .map_or("No reading at this historical slot.", |r| r.text.as_str()),
        );
        ui.label(format!("{} · {}", edition.title, publisher::REVISION));
        ui.label(
            c.slots[c.selected]
                .as_deref()
                .unwrap_or("Blank slot in this publisher edition."),
        );
        #[cfg(feature = "publisher-reading")]
        {
            ui.label("Start here or resume this dated edition. Notes, bookmarks and position stay in a separate unencrypted local folder. Nothing is copied from your original library.");
            if ui
                .add_enabled(
                    c.slots[c.selected].is_some(),
                    egui::Button::new("Read separately"),
                )
                .clicked()
            {
                original.edition = edition.id.into();
                self.requested = Some(original);
            }
        }
        ui.label(publisher::CREDIT);
        ui.label(format!("{} · SHA-256 {}", edition.id, edition.sha256));
        ui.collapsing("Publisher source details", |ui| {
            ui.label(edition.source);
            ui.label(format!("Archive SHA-256 {}", edition.archive_sha256));
            ui.label(format!("VPL text SHA-256 {}", edition.vpl_sha256));
            ui.label("Private review only. No publisher endorsement or distribution approval.");
        });
        if close {
            self.clear();
        }
    }
}

#[cfg(test)]
mod tests;
