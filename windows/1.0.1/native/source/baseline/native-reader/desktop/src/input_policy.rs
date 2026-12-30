//! Pure viewport and controller policy. No window, OS API, simulation, or I/O.
//! Input samples belong to one selected controller; the caller owns polling.

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Layout {
    pub(crate) rail: bool,
    pub(crate) bottom_study: bool,
    pub(crate) control_height: f32,
    pub(crate) control_font: f32,
}

pub(crate) fn layout(width: f32, height: f32, controller_mode: bool) -> Layout {
    let valid = width.is_finite() && height.is_finite() && width > 0. && height > 0.;
    let narrow = !valid || width < 900.;
    let compact_rail = !valid || width < 820. || height < 420. || (controller_mode && (width < 1440. || height < 800.));
    let bottom_study = narrow || (controller_mode && (width < 1440. || height < 800.));
    let large = controller_mode;
    Layout {
        rail: !compact_rail,
        bottom_study,
        control_height: if large { 44. } else { 32. },
        control_font: if large { 16. } else { 14. },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Direction { Up, Down, Left, Right }

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Pad {
    pub(crate) id: u8,
    pub(crate) up: bool,
    pub(crate) down: bool,
    pub(crate) left: bool,
    pub(crate) right: bool,
    pub(crate) a: bool,
    pub(crate) b: bool,
    pub(crate) lb: bool,
    pub(crate) rb: bool,
    pub(crate) lt: u8,
    pub(crate) rt: u8,
    /// Normalized -1..=1, positive y = up. Platform adapter clamps inputs.
    pub(crate) x: f32,
    pub(crate) y: f32,
}

impl Pad {
    // Poll wake signature mirrors the policy thresholds and preserves D-pad vs stick intent.
    // Same trigger hysteresis as InputPolicy, so a held trigger near the upper
    // threshold does not generate extra redraws. The neutral flag is separate.
    pub(crate) fn wake_buttons(self,previous:u16)->u16{
        let flags=[self.up,self.down,self.left,self.right,self.a,self.b,self.lb,self.rb];
        let digital=flags.iter().enumerate().fold(0u16,|bits,(i,&on)|bits|((on as u16)<<i));
        let latched=|v:u8,bit:u16| if v>=if previous&bit!=0{70}else{120}{bit}else{0};
        digital|latched(self.lt,1<<8)|latched(self.rt,1<<9)
    }
    fn valid(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.x.abs() <= 1. && self.y.abs() <= 1.
    }
    pub(crate) fn neutral(self) -> bool {
        !self.up && !self.down && !self.left && !self.right && !self.a && !self.b
            && !self.lb && !self.rb && self.lt < 70 && self.rt < 70 && self.x.abs().max(self.y.abs()) < 0.35
    }
    pub(crate) fn direction(self, held: Option<Direction>) -> Option<Direction> {
        if self.up || self.down || self.left || self.right {
            return match (self.up, self.down, self.left, self.right) {
                (true, false, false, false) => Some(Direction::Up),
                (false, true, false, false) => Some(Direction::Down),
                (false, false, true, false) => Some(Direction::Left),
                (false, false, false, true) => Some(Direction::Right),
                // Opposing or diagonal D-pad chord has no ambiguous double action.
                _ => None,
            };
        }
        let dominant = if self.x.abs() >= self.y.abs() {
            (self.x.abs(), if self.x >= 0. { Direction::Right } else { Direction::Left })
        } else {
            (self.y.abs(), if self.y >= 0. { Direction::Up } else { Direction::Down })
        };
        let threshold = if held == Some(dominant.1) { 0.35 } else { 0.55 };
        (dominant.0 >= threshold).then_some(dominant.1)
    }
}

/// Focused UI scope; caller resolves this before processing input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scope { Reader, OtherPage, Editor, Modal }

#[derive(Clone, Copy, Debug)]
pub(crate) struct Context {
    pub(crate) focused: bool,
    pub(crate) scope: Scope,
    pub(crate) dirty: bool,
    /// True only for a visible, enabled, non-destructive or explicitly confirmed target.
    /// For text controls use the normal editor activation path; never inject global input.
    pub(crate) activate_allowed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Move(Direction), Scroll(Direction), Activate, Back, ResolveDraft, CloseSafeModal, PreviousTab, NextTab, PreviousDestination, NextDestination,
}

#[derive(Default)]
pub(crate) struct InputPolicy {
    previous: Option<Pad>,
    armed: bool,
    direction: Option<Direction>,
    scroll_intent: bool,
    lt_latched: bool,
    rt_latched: bool,
    navigation_armed: bool,
    repeat_at: u64,
    previous_scope: Option<Scope>,
    last_ms: Option<u64>,
}

impl InputPolicy {
    /// One semantic action per poll at most. Relative monotonic milliseconds only.
    /// Must never execute actions against a stale or hidden focus target.
    pub(crate) fn sample(&mut self, pad: Option<Pad>, context: Context, now: u64) -> Option<Action> {
        let pad = match pad.filter(|p| context.focused && p.valid()) {
            Some(pad) => pad,
            None => { *self = Self::default(); return None; }
        };
        if self.previous.map(|p| p.id) != Some(pad.id)
            || self.previous_scope != Some(context.scope)
            || self.last_ms.is_some_and(|last| now < last)
        {
            *self = Self::default();
        }
        let previous = self.previous.replace(pad).unwrap_or_default();
        self.previous_scope = Some(context.scope);
        self.last_ms = Some(now);
        if !self.armed {
            self.armed = pad.neutral();
            self.navigation_armed=self.armed;
            return None;
        }
        // A/B/shoulders are edge-triggered. Conflicting buttons do not fire twice.
        let direction = pad.direction(self.direction);
        let scroll = matches!(direction,Some(Direction::Up|Direction::Down)) && (pad.up||pad.down);
        let changed = direction != self.direction || scroll != self.scroll_intent;
        let due = direction.is_some() && (changed || now >= self.repeat_at);
        if changed {
            self.repeat_at = now.saturating_add(350);
        } else if due {
            self.repeat_at = now.saturating_add(120);
        }
        self.direction = direction;
        self.scroll_intent=scroll;
        self.lt_latched=pad.lt>=if self.lt_latched{70}else{120};
        self.rt_latched=pad.rt>=if self.rt_latched{70}else{120};
        let navigation=[pad.lb,pad.rb,self.lt_latched,self.rt_latched];
        let count=navigation.iter().filter(|&&held|held).count();
        let nav_edge=self.navigation_armed && count==1;
        self.navigation_armed=count==0;
        if pad.b && !previous.b {
            return Some(match context.scope {
                Scope::Modal => Action::CloseSafeModal,
                Scope::Editor => Action::ResolveDraft,
                _ if context.dirty => Action::ResolveDraft,
                _ => Action::Back,
            });
        }
        if pad.a && !previous.a {
            return (context.scope != Scope::Editor && context.activate_allowed).then_some(Action::Activate);
        }
        if pad.a || pad.b { return None; }
        if count>0 {
            if !nav_edge || context.dirty || matches!(context.scope,Scope::Editor|Scope::Modal) {return None;}
            return if navigation[0] {Some(Action::PreviousTab)}
                else if navigation[1] {Some(Action::NextTab)}
                else if navigation[2] {Some(Action::PreviousDestination)}
                else {Some(Action::NextDestination)};
        }
        if matches!(context.scope,Scope::Editor|Scope::Modal) || context.dirty {return None;}
        if due {direction.map(|d|if scroll{Action::Scroll(d)}else{Action::Move(d)})}else{None}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn context() -> Context { Context { focused: true, scope: Scope::Reader, dirty: false, activate_allowed: true } }
    fn neutral() -> Pad { Pad::default() }
    fn ready() -> InputPolicy {
        let mut state = InputPolicy::default();
        assert_eq!(state.sample(Some(neutral()), context(), 0), None);
        state
    }
    #[test]
    fn logical_viewports_and_input_scale() {
        assert!(layout(1920., 1080., false).rail);
        assert_eq!(layout(1280.,720.,false).control_height,32.);
        assert!(layout(1280.,720.,true).bottom_study);
        assert!(layout(1280./1.25,720./1.25,true).bottom_study);
        assert_eq!(layout(1280./1.5,720./1.5,true).control_height,44.);
        // Desktop 1280x720 at 150% DPI (853x480 logical) keeps the navy rail while using compact bottom study (<900).
        let scaled = layout(1280./1.5, 720./1.5, false);
        assert!(scaled.rail);
        assert!(scaled.bottom_study);
        // Desktop 1280x600 docks the study panel on the right side so the verse stays visible.
        assert!(!layout(1280.,600.,false).bottom_study);
        assert!(layout(800.,480.,false).bottom_study);
        assert!(layout(480.,360.,false).bottom_study);
        assert_eq!(layout(1920.,1080.,true).control_height,44.);
        assert!(!layout(f32::NAN,720.,false).rail);
    }
    #[test]
    fn edge_actions_no_hold_repeat_or_simultaneous_confirmation() {
        let mut s=ready(); let c=context();
        let a=Pad { a:true,..neutral() };
        assert_eq!(s.sample(Some(a),c,1),Some(Action::Activate));
        assert_eq!(s.sample(Some(a),c,1000),None);
        assert_eq!(s.sample(Some(neutral()),c,1001),None);
        let both=Pad {a:true,b:true,..neutral()};
        assert_eq!(s.sample(Some(both),c,1002),Some(Action::Back));
        assert_eq!(s.sample(Some(a),c,1003),None);
        assert_eq!(s.sample(Some(neutral()),c,1004),None);
        assert_eq!(s.sample(Some(a),Context{activate_allowed:false,..c},1005),None);
    }
    #[test]
    fn directional_deadzone_hysteresis_repeat_and_diagonal() {
        let mut s=ready();let c=context();
        let stick=|x,y| Pad { x,y,..neutral() };
        assert_eq!(s.sample(Some(stick(0.54,0.)),c,1),None);
        assert_eq!(s.sample(Some(stick(0.8,0.8)),c,2),Some(Action::Move(Direction::Right)));
        assert_eq!(s.sample(Some(stick(0.4,0.)),c,351),None);
        assert_eq!(s.sample(Some(stick(0.4,0.)),c,352),Some(Action::Move(Direction::Right)));
        assert_eq!(s.sample(Some(stick(0.4,0.)),c,471),None);
        assert_eq!(s.sample(Some(stick(0.4,0.)),c,472),Some(Action::Move(Direction::Right)));
        assert_eq!(s.sample(Some(stick(0.34,0.)),c,473),None);
        assert_eq!(s.sample(Some(stick(0.4,0.)),c,474),None);
        assert_eq!(s.sample(Some(Pad{up:true,left:true,..neutral()}),c,475),None);
        assert_eq!(s.sample(Some(Pad{up:true,..neutral()}),c,476),Some(Action::Scroll(Direction::Up)));
    }
    #[test]
    fn reconnect_focus_loss_scope_change_and_bad_clock_require_neutral() {
        let mut s=ready();let c=context();let a=Pad{a:true,..neutral()};
        assert_eq!(s.sample(Some(a),c,10),Some(Action::Activate));
        assert_eq!(s.sample(None,c,11),None);
        assert_eq!(s.sample(Some(a),c,12),None);
        assert_eq!(s.sample(Some(neutral()),c,13),None);
        assert_eq!(s.sample(Some(a),c,14),Some(Action::Activate));
        assert_eq!(s.sample(Some(a),Context{focused:false,..c},15),None);
        assert_eq!(s.sample(Some(a),c,16),None);
        assert_eq!(s.sample(Some(neutral()),c,17),None);
        assert_eq!(s.sample(Some(Pad{id:1,..a}),c,18),None);
        assert_eq!(s.sample(Some(Pad{id:1,..neutral()}),c,19),None);
        assert_eq!(s.sample(Some(Pad{id:1,..a}),c,20),Some(Action::Activate));
        assert_eq!(s.sample(Some(Pad{id:1,..a}),c,19),None);
        assert_eq!(s.sample(Some(Pad{id:1,x:f32::NAN,..a}),c,21),None);
        assert_eq!(s.sample(Some(Pad{id:1,..a}),c,22),None);
    }
    #[test]
    fn editor_modal_and_dirty_guard_actions() {
        let mut s=ready();let c=context();let a=Pad{a:true,..neutral()};let b=Pad{b:true,..neutral()};let rb=Pad{rb:true,..neutral()};
        let editor=Context{scope:Scope::Editor,dirty:true,..c};
        assert_eq!(s.sample(Some(a),editor,1),None);
        assert_eq!(s.sample(Some(neutral()),editor,2),None);
        assert_eq!(s.sample(Some(a),editor,3),None);
        assert_eq!(s.sample(Some(rb),editor,4),None);
        assert_eq!(s.sample(Some(Pad{up:true,..neutral()}),editor,5),None);
        assert_eq!(s.sample(Some(b),editor,6),Some(Action::ResolveDraft));
        let modal=Context{scope:Scope::Modal,activate_allowed:false,..c};
        assert_eq!(s.sample(Some(b),modal,7),None);
        assert_eq!(s.sample(Some(neutral()),modal,8),None);
        assert_eq!(s.sample(Some(a),modal,9),None);
        assert_eq!(s.sample(Some(b),modal,10),Some(Action::CloseSafeModal));
        let dirty=Context{dirty:true,..c};
        assert_eq!(s.sample(Some(neutral()),dirty,11),None);
        assert_eq!(s.sample(Some(rb),dirty,12),None);
        assert_eq!(s.sample(Some(b),dirty,13),Some(Action::ResolveDraft));
    }
    #[test]
    fn shoulders_triggers_scroll_repeat_and_guarded_rearm(){
        let mut s=ready();let c=context();
        let rb=Pad{rb:true,..neutral()};let lb=Pad{lb:true,..neutral()};
        assert_eq!(s.sample(Some(rb),c,1),Some(Action::NextTab));
        assert_eq!(s.sample(Some(rb),c,4000),None);
        assert_eq!(s.sample(Some(lb),c,4001),None);
        assert_eq!(s.sample(Some(neutral()),c,4002),None);
        let page=Context{scope:Scope::OtherPage,..c};
        assert_eq!(s.sample(Some(neutral()),page,4003),None);
        assert_eq!(s.sample(Some(lb),page,4004),Some(Action::PreviousTab));
        assert_eq!(s.sample(Some(neutral()),page,4005),None);
        assert_eq!(s.sample(Some(Pad{lt:119,..neutral()}),page,4006),None);
        assert_eq!(s.sample(Some(Pad{lt:120,..neutral()}),page,4007),Some(Action::PreviousDestination));
        assert_eq!(s.sample(Some(Pad{lt:90,..neutral()}),page,4008),None);
        assert_eq!(s.sample(Some(Pad{lt:119,..neutral()}),page,4009),None);
        assert_eq!(s.sample(Some(Pad{lt:69,..neutral()}),page,4010),None);
        assert_eq!(s.sample(Some(Pad{rt:255,..neutral()}),page,4011),Some(Action::NextDestination));
        assert_eq!(s.sample(Some(Pad{rt:255,lb:true,..neutral()}),page,4012),None);
        assert_eq!(s.sample(Some(Pad{lb:true,..neutral()}),page,4013),None);
        assert_eq!(s.sample(Some(neutral()),page,4014),None);
        assert_eq!(s.sample(Some(Pad{lt:255,rt:255,..neutral()}),page,4015),None);
        assert_eq!(s.sample(Some(Pad{rt:255,..neutral()}),page,4016),None);
        assert_eq!(s.sample(Some(neutral()),page,4017),None);
        let down=Pad{down:true,..neutral()};
        assert_eq!(s.sample(Some(down),page,4020),Some(Action::Scroll(Direction::Down)));
        assert_eq!(s.sample(Some(down),page,4369),None);
        assert_eq!(s.sample(Some(down),page,4370),Some(Action::Scroll(Direction::Down)));
        assert_eq!(s.sample(Some(down),Context{dirty:true,..page},4490),None);
        assert_eq!(s.sample(Some(neutral()),page,4500),None);
        let editor=Context{scope:Scope::Editor,..page};
        assert_eq!(s.sample(Some(neutral()),editor,4510),None);
        assert_eq!(s.sample(Some(Pad{rt:255,..neutral()}),editor,4511),None);
        assert_eq!(s.sample(Some(neutral()),page,4512),None);
        assert_eq!(s.sample(Some(Pad{rt:255,..neutral()}),page,4513),Some(Action::NextDestination));
    }
}
