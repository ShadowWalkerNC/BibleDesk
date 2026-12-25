//! Bounded native polling, independent from egui rendering. No UI actions here.
//! Only meaningful changes or a held directional repeat request a frame.
use super::{egui, poll, Direction, Pad};
use std::{collections::VecDeque,sync::{Arc,Mutex},thread,time::{Duration,Instant}};

const CAP:usize=8;
const STALE_EDGE_MS:u64=250;
const CONNECTED_MS:u64=33;
const DISCONNECTED_MS:u64=250;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
struct Key {id:u8,buttons:u16,neutral:bool,direction:Option<Direction>,scroll:bool}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Wake {Quiet,Change,Repeat,Connection}
#[derive(Default)]
struct WakeGate {last:Option<Key>,repeat_at:u64}
impl WakeGate {
    fn observe(&mut self,pad:Option<Pad>,at:u64)->Wake {
        let next=pad.map(|p|{let previous=self.last.filter(|k|k.id==p.id);let direction=p.direction(previous.and_then(|k|k.direction));Key{id:p.id,buttons:p.wake_buttons(previous.map_or(0,|k|k.buttons)),neutral:p.neutral(),direction,scroll:matches!(direction,Some(Direction::Up|Direction::Down))&&(p.up||p.down)}});
        let connection=self.last.map(|k|k.id)!=next.map(|k|k.id);
        let direction=self.last.map(|k|(k.direction,k.scroll))!=next.map(|k|(k.direction,k.scroll));
        if direction || connection {self.repeat_at=at.saturating_add(350);}
        let change=self.last!=next;self.last=next;
        if connection {Wake::Connection}
        else if change {Wake::Change}
        else if next.is_some_and(|k|k.direction.is_some())&&at>=self.repeat_at {
            self.repeat_at=at.saturating_add(120);Wake::Repeat
        } else {Wake::Quiet}
    }
}
#[derive(Clone,Copy,Debug)]
struct Sample {pad:Option<Pad>,at:u64}
#[derive(Default)]
struct Buffer {
    enabled:bool,
    stop:bool,
    epoch:u64,
    latest:Option<Sample>,
    pending:VecDeque<Sample>,
    reset:bool,
}
impl Buffer {
    fn configure(&mut self,enabled:bool)->bool{
        if self.enabled==enabled{return false;}
        self.enabled=enabled;self.epoch=self.epoch.wrapping_add(1);
        self.latest=None;self.pending.clear();self.reset=true;true
    }
    fn publish(&mut self,sample:Sample,wake:Wake)->bool{
        self.latest=Some(sample);
        match wake {
            Wake::Quiet=>false,
            Wake::Connection=>{
                // A queued action from a disconnected/replaced controller is unsafe.
                self.pending.clear();self.reset=true;true
            }
            Wake::Change|Wake::Repeat=>{
                if self.reset{return true;}
                if wake==Wake::Repeat&&!self.pending.is_empty(){return false;}
                if self.pending.len()==CAP{
                    // Never replay a catch-up burst after a blocked UI.
                    self.pending.clear();self.reset=true;return true;
                }
                self.pending.push_back(sample);true
            }
        }
    }
    fn take(&mut self,now:u64,suppress:bool)->(Option<Pad>,u64,bool,bool){
        let stale=self.pending.front().is_some_and(|s|now.saturating_sub(s.at)>STALE_EDGE_MS);
        let reset=self.reset||suppress||stale;
        if reset {self.pending.clear();self.reset=false;}
        let sample=self.pending.pop_front().or(self.latest).unwrap_or(Sample{pad:None,at:now});
        (sample.pad,sample.at,reset,!self.pending.is_empty())
    }
}

#[cfg(windows)]
pub(super) struct Worker {shared:Arc<Mutex<Buffer>>,thread:Option<thread::JoinHandle<()>>}
#[cfg(windows)]
impl Worker {
    pub(super) fn spawn(ctx:egui::Context,start:Instant)->std::io::Result<Self>{
        Self::spawn_with(start,poll,move||ctx.request_repaint())
    }
    fn spawn_with(start:Instant,mut poll_sample:impl FnMut(Option<u8>)->Option<Pad>+Send+'static,mut notify_frame:impl FnMut()+Send+'static)->std::io::Result<Self>{
        let shared=Arc::new(Mutex::new(Buffer::default()));
        let task=Arc::clone(&shared);
        let thread=thread::Builder::new().name("bibledesk-controller".into()).spawn(move||{
            let mut gate=WakeGate::default();let mut preferred=None;let mut last_epoch=None;
            loop{
                let (stop,enabled,epoch)={let b=task.lock().unwrap();(b.stop,b.enabled,b.epoch)};
                if stop{break;}
                if !enabled {thread::park();continue;}
                if last_epoch!=Some(epoch){gate=WakeGate::default();preferred=None;last_epoch=Some(epoch);}
                let pad=poll_sample(preferred);preferred=pad.map(|p|p.id);
                let at=start.elapsed().as_millis().min(u64::MAX as u128) as u64;
                let wake=gate.observe(pad,at);
                let notify={let mut b=task.lock().unwrap();if b.stop||!b.enabled||b.epoch!=epoch{false}else{b.publish(Sample{pad,at},wake)}};
                // No shared lock survives the egui callback.
                if notify{notify_frame();}
                thread::park_timeout(Duration::from_millis(if pad.is_some(){CONNECTED_MS}else{DISCONNECTED_MS}));
            }
        })?;
        Ok(Self{shared,thread:Some(thread)})
    }
    pub(super) fn sample(&self,ctx:&egui::Context,enabled:bool,now:u64,suppress:bool)->(Option<Pad>,u64,bool){
        let (changed,pad,at,reset,more)={
            let mut b=self.shared.lock().unwrap();let changed=b.configure(enabled);
            let (pad,at,reset,more)=b.take(now,suppress||!enabled);
            (changed,pad,at,reset,more)
        };
        if changed{if let Some(t)=&self.thread{t.thread().unpark();}}
        if more{ctx.request_repaint();}
        (pad,at,reset)
    }
}
#[cfg(windows)]
impl Drop for Worker {
    fn drop(&mut self){
        {let mut b=self.shared.lock().unwrap();b.stop=true;}
        if let Some(t)=self.thread.take(){t.thread().unpark();let _=t.join();}
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn neutral()->Pad{Pad::default()}
    #[test]
    fn idle_neutral_and_analog_drift_do_not_wake(){
        let mut g=WakeGate::default();assert_eq!(g.observe(None,0),Wake::Quiet);
        assert_eq!(g.observe(Some(neutral()),1),Wake::Connection);
        for i in 2..200{assert_eq!(g.observe(Some(Pad{x:0.1,y:-0.2,..neutral()}),i*33),Wake::Quiet);}
        assert_eq!(g.observe(None,7000),Wake::Connection);assert_eq!(g.observe(None,7250),Wake::Quiet);
    }
    #[test]
    fn direction_repeat_release_uses_existing_delays(){
        let mut g=WakeGate::default();g.observe(Some(neutral()),0);
        let right=Pad{x:0.8,..neutral()};assert_eq!(g.observe(Some(right),10),Wake::Change);
        assert_eq!(g.observe(Some(Pad{x:0.4,..neutral()}),359),Wake::Quiet);
        assert_eq!(g.observe(Some(right),360),Wake::Repeat);assert_eq!(g.observe(Some(right),479),Wake::Quiet);
        assert_eq!(g.observe(Some(right),480),Wake::Repeat);
        assert_eq!(g.observe(Some(neutral()),481),Wake::Change);
        assert_eq!(g.observe(Some(neutral()),900),Wake::Quiet);
    }
    #[test]
    fn buffer_preserves_short_tap_order_without_duplicate_replay(){
        let mut b=Buffer::default();b.configure(true);
        let n=Sample{pad:Some(neutral()),at:0};b.publish(n,Wake::Connection);
        assert!(b.take(0,false).2);
        b.publish(Sample{pad:Some(Pad{a:true,..neutral()}),at:33},Wake::Change);
        b.publish(Sample{pad:Some(neutral()),at:66},Wake::Change);
        let (p,at,reset,more)=b.take(67,false);assert!(p.unwrap().a&&more&&!reset);assert_eq!(at,33);
        let (p,at,reset,more)=b.take(68,false);assert!(!p.unwrap().a&&!more&&!reset);assert_eq!(at,66);
        assert!(!b.take(69,false).0.unwrap().a);
    }
    #[test]
    fn trigger_latches_scroll_intent_and_dispatch_survive_wake_buffer(){
        use super::super::{Action,Context,InputPolicy,Scope};
        let mut g=WakeGate::default();let mut b=Buffer::default();let mut policy=InputPolicy::default();
        let c=Context{focused:true,scope:Scope::Reader,dirty:false,activate_allowed:true};
        b.configure(true);
        let mut sample=|pad:Pad,at:u64|{let wake=g.observe(Some(pad),at);b.publish(Sample{pad:Some(pad),at},wake);let(p,t,reset,_)=b.take(at,false);if reset{policy=InputPolicy::default();} (wake,policy.sample(p,c,t))};
        assert_eq!(sample(neutral(),0),(Wake::Connection,None));
        assert_eq!(sample(Pad{lt:100,..neutral()},33),(Wake::Change,None));
        assert_eq!(sample(Pad{lt:110,..neutral()},66),(Wake::Quiet,None));
        assert_eq!(sample(Pad{lt:120,..neutral()},99),(Wake::Change,Some(Action::PreviousDestination)));
        assert_eq!(sample(Pad{lt:100,..neutral()},132),(Wake::Quiet,None));
        assert_eq!(sample(Pad{lt:70,..neutral()},165),(Wake::Quiet,None));
        assert_eq!(sample(Pad{lt:69,..neutral()},198),(Wake::Change,None));
        assert_eq!(sample(Pad{rt:120,..neutral()},231),(Wake::Change,Some(Action::NextDestination)));
        assert_eq!(sample(neutral(),264),(Wake::Change,None));
        assert_eq!(sample(Pad{lb:true,..neutral()},297),(Wake::Change,Some(Action::PreviousTab)));
        assert_eq!(sample(neutral(),330),(Wake::Change,None));
        assert_eq!(sample(Pad{rb:true,..neutral()},363),(Wake::Change,Some(Action::NextTab)));
        assert_eq!(sample(neutral(),396),(Wake::Change,None));
        assert_eq!(sample(Pad{y:0.8,..neutral()},429),(Wake::Change,Some(Action::Move(Direction::Up))));
        assert_eq!(sample(Pad{up:true,..neutral()},462),(Wake::Change,Some(Action::Scroll(Direction::Up))));
        assert_eq!(sample(Pad{b:true,..neutral()},495),(Wake::Change,Some(Action::Back)));
    }
    #[test]
    fn queued_short_press_dispatches_once_and_native_input_rearms(){
        use super::super::{Action,Context,InputPolicy,Scope};
        let mut b=Buffer::default();let mut policy=InputPolicy::default();
        let c=Context{focused:true,scope:Scope::Reader,dirty:false,activate_allowed:true};
        b.configure(true);b.publish(Sample{pad:Some(neutral()),at:0},Wake::Connection);
        let (p,t,_,_)=b.take(0,false);assert!(policy.sample(p,c,t).is_none());
        let a=Pad{a:true,..neutral()};
        b.publish(Sample{pad:Some(a),at:33},Wake::Change);
        b.publish(Sample{pad:Some(neutral()),at:66},Wake::Change);
        let(p,t,_,_)=b.take(70,false);assert_eq!(policy.sample(p,c,t),Some(Action::Activate));
        let(p,t,_,_)=b.take(71,false);assert_eq!(policy.sample(p,c,t),None);
        let(p,t,_,_)=b.take(72,false);assert_eq!(policy.sample(p,c,t),None);
        b.publish(Sample{pad:Some(a),at:99},Wake::Change);
        let(p,t,reset,_)=b.take(100,true);assert!(reset);policy=InputPolicy::default();
        assert!(policy.sample(p,c,t).is_none());
        let(p,t,_,_)=b.take(101,false);assert!(policy.sample(p,c,t).is_none());
        b.publish(Sample{pad:Some(neutral()),at:132},Wake::Change);
        let(p,t,_,_)=b.take(133,false);assert!(policy.sample(p,c,t).is_none());
        b.publish(Sample{pad:Some(a),at:165},Wake::Change);
        let(p,t,_,_)=b.take(166,false);assert_eq!(policy.sample(p,c,t),Some(Action::Activate));
    }
    #[cfg(windows)]
    #[test]
    fn worker_stops_and_joins_without_real_controller_or_gui(){
        use std::sync::{atomic::{AtomicBool,Ordering},mpsc};
        struct Exit(Arc<AtomicBool>);impl Drop for Exit{fn drop(&mut self){self.0.store(true,Ordering::SeqCst);}}
        let exited=Arc::new(AtomicBool::new(false));let guard=Exit(Arc::clone(&exited));
        let(tx,rx)=mpsc::channel();
        let worker=Worker::spawn_with(Instant::now(),move|_|{let _=&guard;Some(neutral())},move||{let _=tx.send(());}).unwrap();
        let ctx=egui::Context::default();worker.sample(&ctx,true,0,false);
        rx.recv_timeout(Duration::from_secs(2)).expect("fake controller connection was not observed");
        drop(worker);assert!(exited.load(Ordering::SeqCst));
    }
    #[test]
    fn stale_overflow_suppression_and_reconnect_fail_closed(){
        let mut b=Buffer::default();b.configure(true);b.publish(Sample{pad:Some(neutral()),at:0},Wake::Connection);b.take(0,false);
        b.publish(Sample{pad:Some(Pad{a:true,..neutral()}),at:1},Wake::Change);
        assert!(b.take(300,false).2);
        for i in 0..=CAP {b.publish(Sample{pad:Some(Pad{a:i%2==0,..neutral()}),at:301+i as u64},Wake::Change);}
        assert!(b.take(320,false).2);assert!(b.pending.is_empty());
        b.publish(Sample{pad:Some(Pad{a:true,..neutral()}),at:321},Wake::Change);
        assert!(b.take(322,true).2&&b.pending.is_empty());
        b.publish(Sample{pad:Some(Pad{a:true,..neutral()}),at:323},Wake::Change);
        b.publish(Sample{pad:None,at:324},Wake::Connection);
        let (pad,_,reset,more)=b.take(325,false);assert!(pad.is_none()&&reset&&!more);
        b.configure(false);assert!(b.take(326,true).0.is_none());
    }
}
