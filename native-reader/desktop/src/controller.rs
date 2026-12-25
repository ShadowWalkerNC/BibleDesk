//! Windows controller adapter for the first safe reader/navigation slice.
use super::{egui, input_policy::{self, Action, Context, Direction, InputPolicy, Pad, Scope}, Reader};
use std::time::{Duration, Instant};
#[cfg(any(windows,test))]
#[path="controller_wake.rs"]
mod wake;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Mode { #[default] Auto, On, Off }
#[derive(Clone, Copy, Default)]
struct FrameInput { active: bool, activate: bool, focus: Option<egui::Id>, scroll: Option<Direction> }
fn mode_id() -> egui::Id { egui::Id::new("bible-controller-mode") }
fn frame_id() -> egui::Id { egui::Id::new("bible-controller-frame") }
fn mode(ctx: &egui::Context) -> Mode { ctx.data(|d| d.get_temp::<Mode>(mode_id())).unwrap_or_default() }
fn frame(ctx: &egui::Context) -> FrameInput { ctx.data(|d| d.get_temp::<FrameInput>(frame_id())).unwrap_or_default() }
pub(super) fn active(ui: &egui::Ui) -> bool { frame(ui.ctx()).active }
/// Consume one semantic D-pad page scroll at the end of the intended enclosing ScrollArea.
pub(super) fn scroll_page(ui:&egui::Ui){
    let ctx=ui.ctx();
    let state=frame(ctx);
    if let Some(direction)=state.scroll{
        ctx.data_mut(|d|d.insert_temp(frame_id(),FrameInput{scroll:None,..state}));
        if !ctx.text_edit_focused()&&!popup_open(ctx)&&ctx.memory(|m|m.top_modal_layer().is_none()) {
            let amount=(ctx.content_rect().height()*0.40).clamp(80.,260.);
            let dy=if direction==Direction::Up{amount}else{-amount};
            ui.scroll_with_delta(egui::vec2(0.,dy));
        }
    }
}
const DESTINATIONS:[&str;7]=["Read","Notebook","Prayer Atlas","Church","Library","Settings","Documents"];
fn cycle(list:&[usize],current:usize,forward:bool)->usize{
    let i=list.iter().position(|&v|v==current);
    match i {Some(i)=>list[(i+if forward{1}else{list.len()-1})%list.len()],None=>if forward{list[0]}else{list[list.len()-1]}}
}
fn destination(reader:&mut Reader,forward:bool){
    if reader.nav_locked(){return;}
    let current=reader.destination();
    let Some(i)=DESTINATIONS.iter().position(|s|*s==current)else{return;};
    let dest=DESTINATIONS[(i+if forward{1}else{DESTINATIONS.len()-1})%DESTINATIONS.len()];
    reader.change_destination(dest);
}
fn tab(reader:&mut Reader,forward:bool){
    if reader.nav_locked(){return;}
    match reader.destination(){
        "Read"=>reader.controller_study_tab(forward),
        "Library"=>reader.controller_library_tab(forward),
        _=>{}
    }
}
pub(super) fn cycle_tab(list:&[usize],current:usize,forward:bool)->usize{cycle(list,current,forward)}
pub(super) fn layout(ui: &egui::Ui) -> input_policy::Layout {
    let rect = ui.ctx().content_rect();
    input_policy::layout(rect.width(),rect.height(),active(ui))
}
// Session-only preference; no profile migration or extra settings file.
pub(super) fn mode_option(ui: &mut egui::Ui) {
    let current=mode(ui.ctx());
    let label=match current { Mode::Auto=>"Controller layout: Auto",Mode::On=>"Controller layout: On",Mode::Off=>"Controller layout: Off" };
    if ui.button(label).on_hover_text("Cycle Auto / On / Off. Auto follows actual controller or mouse/keyboard use.").clicked(){
        let next=match current { Mode::Auto=>Mode::On,Mode::On=>Mode::Off,Mode::Off=>Mode::Auto };
        ui.ctx().data_mut(|d|d.insert_temp(mode_id(),next));
        ui.ctx().request_repaint();
    }
}

pub(super) struct Controller {
    policy: InputPolicy,
    controller_id: Option<u8>,
    last_controller: bool,
    start: Instant,
    #[cfg(windows)] worker: Option<wake::Worker>,
    #[cfg(windows)] worker_failed: bool,
    #[cfg(windows)] worker_context: Option<(Scope,bool,&'static str)>,
}
impl Default for Controller {
    fn default() -> Self { Self { policy:Default::default(),controller_id:None,last_controller:false,start:Instant::now(), #[cfg(windows)] worker:None, #[cfg(windows)] worker_failed:false, #[cfg(windows)] worker_context:None } }
}
impl Controller {
    pub(super) fn begin(&mut self, ui: &egui::Ui, reader: &mut Reader) {
        self.begin_impl(ui,reader,poll,true);
    }
    // One injectable sample seam: the live app still uses the exact XInput poll.
    #[cfg(test)]
    fn begin_with(&mut self, ui:&egui::Ui, reader:&mut Reader, sample:impl FnOnce(Option<u8>)->Option<Pad>){self.begin_impl(ui,reader,sample,false);}
    fn begin_impl(&mut self, ui:&egui::Ui, reader:&mut Reader, sample:impl FnOnce(Option<u8>)->Option<Pad>,live:bool){
        let ctx=ui.ctx(); let setting=mode(ctx);
        // Passive mouse motion is not an activation. Real clicks, keys, text and touch
        // win dispatch this frame, but must not manufacture a controller disconnect.
        let (focused,native_input)=ctx.input(|i|(i.focused,i.events.iter().any(|e|matches!(e,
            egui::Event::Key{..}|egui::Event::Text(_)|egui::Event::PointerButton{..}|
            egui::Event::Touch{..}|egui::Event::MouseWheel{..}|egui::Event::Zoom(_)|egui::Event::Rotate(_)|
            egui::Event::Ime(_)|egui::Event::Copy|egui::Event::Cut|egui::Event::Paste(_)|egui::Event::PasteImage(_)|egui::Event::MiddleClickPaste{..}
        ))));
        if native_input || !focused || setting==Mode::Off {self.last_controller=false;}
        let enabled=focused&&setting!=Mode::Off;
        let editor=ctx.text_edit_focused();
        let modal=popup_open(ctx)||ctx.memory(|m|m.top_modal_layer().is_some())||reader.study.close_pending||ctx.input(|i|i.viewport().close_requested());
        let scope=if modal {Scope::Modal} else if editor {Scope::Editor} else if reader.destination()=="Read" {Scope::Reader} else {Scope::OtherPage};
        let locked=reader.nav_locked();
        let context=Context{focused,scope,dirty:locked,activate_allowed:!locked&&!editor&&!modal};
        let now=self.start.elapsed().as_millis().min(u64::MAX as u128) as u64;
        #[cfg(windows)]
        let (pad,at,reset,fallback)=if live{
            if enabled&&self.worker.is_none()&&!self.worker_failed{match wake::Worker::spawn(ctx.clone(),self.start){Ok(worker)=>self.worker=Some(worker),Err(_)=>self.worker_failed=true}}
            if let Some(worker)=&self.worker{
                let current=(scope,locked,reader.destination());
                let suppress=native_input||self.worker_context!=Some(current);
                self.worker_context=enabled.then_some(current);
                let (pad,at,reset)=worker.sample(ctx,enabled,now,suppress);(pad,at,reset,false)
            }else{(if enabled{sample(self.controller_id)}else{None},now,false,true)}
        }else{(if enabled{sample(self.controller_id)}else{None},now,false,false)};
        #[cfg(not(windows))]
        let (pad,at,reset)={let _=live;(if enabled{sample(self.controller_id)}else{None},now,false)};
        // Live queue discards untrusted stale edges at a scope/input/reconnect boundary.
        // Re-arm only from the most recent actual neutral state; do not inject keys.
        if reset{self.policy=InputPolicy::default();}
        self.controller_id=pad.map(|p|p.id);if pad.is_none(){self.last_controller=false;}
        let action=self.policy.sample(pad,context,at);
        // Consume the actual edge even on deliberate native-input frames, preventing a
        // held controller button becoming a new action on the next render.
        if action.is_some()&&!native_input{self.last_controller=true;}
        let active=setting==Mode::On||(setting==Mode::Auto&&self.last_controller);
        let mut state=FrameInput{active,activate:false,focus:ctx.memory(|m|m.focused()),scroll:None};
        if active && focused && !native_input {
            match action {
                Some(Action::Activate) => state.activate=true, // provisional; same-frame visible target guard below
                Some(Action::Move(direction)) if !modal&&!editor => {
                    let direction=match direction {Direction::Up=>egui::FocusDirection::Up,Direction::Down=>egui::FocusDirection::Down,Direction::Left=>egui::FocusDirection::Left,Direction::Right=>egui::FocusDirection::Right};
                    ctx.memory_mut(|m|m.move_focus(direction));
                }
                Some(Action::Back) if !reader.nav_locked()&&!modal&&!editor => {
                    if reader.destination()!="Read" {reader.change_destination("Read");}
                    else if reader.workspace.drawer {reader.study.close_margin_if_clean();reader.workspace.drawer=false;}
                    else if reader.workspace.focus {reader.workspace.focus=false;}
                    else if let Some(prev)=reader.refs.history.last().cloned(){reader.visit(prev,false);}
                }
                Some(Action::ResolveDraft) if !modal => {
                    // Release text focus, not the text or recovered draft. Existing guards still own navigation.
                    if editor {ctx.memory_mut(|m|if let Some(id)=m.focused(){m.surrender_focus(id)});}
                    if reader.nav_locked(){reader.error=Some("Save or cancel changes before navigating. Your draft is unchanged.".into());}
                }
                Some(Action::CloseSafeModal) if popup_open(ctx)&&!ctx.memory(|m|m.top_modal_layer().is_some())&&!reader.study.close_pending&&!reader.nav_locked() => egui::Popup::close_all(ctx),
                Some(Action::Scroll(direction)) if !editor&&!modal&&!locked=>state.scroll=Some(direction),
                Some(Action::PreviousTab) if !editor&&!modal&&!locked=>{tab(reader,false);ctx.memory_mut(|m|if let Some(id)=m.focused(){m.surrender_focus(id)});}
                Some(Action::NextTab) if !editor&&!modal&&!locked=>{tab(reader,true);ctx.memory_mut(|m|if let Some(id)=m.focused(){m.surrender_focus(id)});}
                Some(Action::PreviousDestination) if !editor&&!modal&&!locked=>{destination(reader,false);ctx.memory_mut(|m|if let Some(id)=m.focused(){m.surrender_focus(id)});}
                Some(Action::NextDestination) if !editor&&!modal&&!locked=>{destination(reader,true);ctx.memory_mut(|m|if let Some(id)=m.focused(){m.surrender_focus(id)});}
                _=>{},
            }
        }
        ctx.data_mut(|d|d.insert_temp(frame_id(),state));
        // Only a failed worker spawn uses the original bounded repaint fallback.
        // Normal idle detection is independent of UI painting.
        #[cfg(windows)]
        if fallback&&enabled {ctx.request_repaint_after(Duration::from_millis(if self.controller_id.is_some(){33}else{250}));}
    }
}

fn popup_open(ctx:&egui::Context)->bool {egui::Popup::is_any_open(ctx)||ctx.any_popup_open()}

fn eligible(state:FrameInput,id:egui::Id,enabled:bool,visible:bool,focused:bool,allowed:bool)->bool{
    state.active&&state.activate&&state.focus==Some(id)&&enabled&&visible&&focused&&allowed
}
/// Use only on explicitly allowlisted, non-destructive controls. Real mouse/keyboard clicks
/// retain their existing handler. A is consumed once, and only against the exact prior focus.
pub(super) fn clicked(ui:&egui::Ui,response:&egui::Response,allowed:bool)->bool{
    let ctx=ui.ctx();let state=frame(ctx);
    let visible=ui.clip_rect().contains_rect(response.rect)&&ctx.layer_id_at(response.rect.center())==Some(response.layer_id);
    if state.active&&response.enabled() {
        if response.has_focus(){
            let color=if ui.visuals().dark_mode {egui::Color32::from_rgb(255,218,126)}else{egui::Color32::from_rgb(22,80,148)};
            ui.painter().rect_stroke(response.rect.shrink(1.),6.,egui::Stroke::new(3.,color),egui::StrokeKind::Inside);
            if !visible {response.scroll_to_me(Some(egui::Align::Center));}
        } else if visible&&allowed&&ctx.memory(|m|m.focused().is_none())&&!popup_open(ctx)&&ctx.memory(|m|m.top_modal_layer().is_none()){response.request_focus();}
    }
    if response.clicked(){return true;}
    if eligible(state,response.id,response.enabled(),visible,response.has_focus(),allowed)
        && !ctx.text_edit_focused()&&!popup_open(ctx)&&ctx.memory(|m|m.top_modal_layer().is_none())&&ctx.input(|i|i.focused&&!i.viewport().close_requested())
    {
        ctx.data_mut(|d|d.insert_temp(frame_id(),FrameInput{activate:false,..state}));
        return true;
    }
    false
}

#[cfg(windows)]
fn poll(preferred:Option<u8>)->Option<Pad>{
    use windows_sys::Win32::UI::Input::XboxController::*;
    let mut order=[0,1,2,3];if let Some(id)=preferred.filter(|id|*id<4){order.swap(0,id as usize);}
    for id in order {
        let mut state=XINPUT_STATE::default();
        // SAFETY: XInputGetState accepts controller indices 0..3 and a writable,
        // correctly aligned XINPUT_STATE for this synchronous call. No pointer retained.
        if unsafe{XInputGetState(id as u32,&mut state)}!=0{continue;}
        let g=state.Gamepad;let has=|mask|g.wButtons&mask!=0;
        let axis=|v:i16|(v as f32/32767.).clamp(-1.,1.);
        return Some(Pad{id,up:has(XINPUT_GAMEPAD_DPAD_UP),down:has(XINPUT_GAMEPAD_DPAD_DOWN),left:has(XINPUT_GAMEPAD_DPAD_LEFT),right:has(XINPUT_GAMEPAD_DPAD_RIGHT),a:has(XINPUT_GAMEPAD_A),b:has(XINPUT_GAMEPAD_B),lb:has(XINPUT_GAMEPAD_LEFT_SHOULDER),rb:has(XINPUT_GAMEPAD_RIGHT_SHOULDER),lt:g.bLeftTrigger,rt:g.bRightTrigger,x:axis(g.sThumbLX),y:axis(g.sThumbLY)});
    }
    None
}
#[cfg(not(windows))]
fn poll(_:Option<u8>)->Option<Pad>{None}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_egui_frames_keep_pad_rearmed_through_motion_and_arbitrate_native_input(){
        let dir=std::env::temp_dir().join(format!("bd-pad-arbitration-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&dir).unwrap();
        let mut reader=Reader::open(dir.join("fixture.state")).unwrap();
        let ctx=egui::Context::default();let mut controller=Controller::default();let mut clicks=0;
        let mut render=|pad:Option<Pad>,events:Vec<egui::Event>,initial_focus:bool|{
            let input=egui::RawInput{focused:true,screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,700.))),events,..Default::default()};
            ctx.run_ui(input,|ui|{
                controller.begin_with(ui,&mut reader,|_|pad);
                egui::CentralPanel::default().show(ui,|ui|{
                    let button=ui.button("Safe controller fixture");
                    if initial_focus{button.request_focus();}
                    if clicked(ui,&button,true){clicks+=1;}
                });
            }).drop_without_applying_deltas();
            clicks
        };
        let neutral=Pad::default();let a=Pad{a:true,..neutral};
        // Real egui focus, two passive hover frames and one A edge. v4 would reset
        // InputPolicy on PointerMoved instead of advancing neutral/edge state.
        assert_eq!(render(Some(neutral),vec![],true),0);
        assert_eq!(render(Some(neutral),vec![egui::Event::PointerMoved(egui::pos2(700.,600.))],false),0);
        assert_eq!(render(Some(a),vec![egui::Event::PointerMoved(egui::pos2(701.,600.))],false),1);
        assert_eq!(render(Some(a),vec![],false),1);
        assert_eq!(render(Some(neutral),vec![],false),1);
        // Native Enter clicks the same focused widget once; simultaneous controller A
        // is sampled but suppressed and cannot be replayed during subsequent held frames.
        let enter=|pressed|egui::Event::Key{key:egui::Key::Enter,physical_key:None,pressed,repeat:false,modifiers:egui::Modifiers::NONE};
        assert_eq!(render(Some(a),vec![enter(true)],false),2);
        assert_eq!(render(Some(a),vec![enter(false)],false),2);
        assert_eq!(render(Some(a),vec![],false),2);
        assert_eq!(render(Some(neutral),vec![],false),2);
        assert_eq!(render(Some(a),vec![],false),3);
        // Real disconnect remains a neutral-rearm boundary; reconnect held A is ignored.
        assert_eq!(render(None,vec![],false),3);
        assert_eq!(render(Some(a),vec![],false),3);
        assert_eq!(render(Some(neutral),vec![],false),3);
        assert_eq!(render(Some(a),vec![],false),4);
        drop(render);drop(reader);std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn destination_tab_and_scroll_route_to_one_visible_surface(){
        let dir=std::env::temp_dir().join(format!("bd-pad-route-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&dir).unwrap();
        let mut r=Reader::open(dir.join("fixture.state")).unwrap();
        assert_eq!(r.destination(),"Read");
        destination(&mut r,false);assert_eq!(r.destination(),"Documents");
        destination(&mut r,true);assert_eq!(r.destination(),"Read");
        assert!(!r.workspace.drawer);
        tab(&mut r,true);assert!(r.workspace.drawer);
        destination(&mut r,true);assert_eq!(r.destination(),"Notebook");
        destination(&mut r,true);assert_eq!(r.destination(),"Prayer Atlas");
        destination(&mut r,true);assert_eq!(r.destination(),"Church");
        destination(&mut r,true);assert_eq!(r.destination(),"Library");
        tab(&mut r,true);tab(&mut r,false);
        assert_eq!(cycle_tab(&[0,3,1,2],0,false),2);
        assert_eq!(cycle_tab(&[0,3,1,2],2,true),0);
        let ctx=egui::Context::default();
        ctx.run_ui(egui::RawInput{focused:true,screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,700.))),..Default::default()},|ui|{
            ctx.data_mut(|d|d.insert_temp(frame_id(),FrameInput{active:true,scroll:Some(Direction::Down),..Default::default()}));
            egui::ScrollArea::vertical().show(ui,|ui|{for _ in 0..100{ui.label("scroll fixture");}scroll_page(ui);assert!(frame(&ctx).scroll.is_none());scroll_page(ui);assert!(frame(&ctx).scroll.is_none());});
        }).drop_without_applying_deltas();
        drop(r);std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn activation_requires_exact_focused_visible_enabled_allowed_target(){
        let id=egui::Id::new("safe");let other=egui::Id::new("other");
        let frame=FrameInput{active:true,activate:true,focus:Some(id),scroll:None};
        assert!(eligible(frame,id,true,true,true,true));
        assert!(!eligible(frame,other,true,true,true,true));
        assert!(!eligible(frame,id,false,true,true,true));
        assert!(!eligible(frame,id,true,false,true,true));
        assert!(!eligible(frame,id,true,true,false,true));
        assert!(!eligible(frame,id,true,true,true,false));
        assert!(!eligible(FrameInput{activate:false,..frame},id,true,true,true,true));
    }
}
