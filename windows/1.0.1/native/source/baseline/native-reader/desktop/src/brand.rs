//! BibleDesk original, owner-approved mark. Decoded once; no network or extra dependencies.
use super::egui;
use std::sync::OnceLock;
static ICON: OnceLock<Result<egui::IconData,String>>=OnceLock::new();
pub(super) fn icon()->Result<egui::IconData,String> {
    ICON.get_or_init(||eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/brand/mark-128.png"))
        .map_err(|e|format!("BibleDesk original icon could not be decoded: {e}"))).clone()
}
fn rail_icon() -> Result<egui::IconData, String> {
    eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/brand/rail-white.png"))
        .map_err(|err| format!("Cannot decode the BibleDesk navigation mark: {err}"))
}
pub(super) fn mark(ui:&mut egui::Ui,size:f32) {
    let key=egui::Id::new("bibledesk-cross-book-rail");
    let cached=ui.ctx().data(|data|data.get_temp::<egui::TextureHandle>(key));
    let tex=match cached {
        Some(tex)=>tex,
        None=>match rail_icon() {
            Ok(icon)=>{
                let color=egui::ColorImage::from_rgba_unmultiplied([icon.width as usize,icon.height as usize],&icon.rgba);
                let tex=ui.ctx().load_texture("BibleDesk original mark",color,egui::TextureOptions::LINEAR);
                ui.ctx().data_mut(|data|data.insert_temp(key,tex.clone()));
                tex
            }
            Err(_)=>{ui.label("BibleDesk");return;}
        }
    };
    ui.add(egui::Image::new((tex.id(),egui::vec2(size,size)))).on_hover_text("BibleDesk - Local Study");
}
#[cfg(test)]
mod tests {
    #[test]
    fn approved_brand_icon_decodes_exact_rgba_size() {
        let rail = super::rail_icon().unwrap();
        assert_eq!((rail.width, rail.height), (512, 512));
        assert!(rail.rgba.chunks_exact(4).any(|p| p == [255,255,255,255]));
        assert!(rail.rgba.chunks_exact(4).any(|p| p[3] == 0));
        let icon=super::icon().unwrap();
        assert_eq!((icon.width,icon.height),(128,128));
        assert_eq!(icon.rgba.len(),128*128*4);
        assert!(icon.rgba.chunks_exact(4).any(|p|p[3]>0));
        assert!(icon.rgba.chunks_exact(4).any(|p|p[3]==0));
    }
}
