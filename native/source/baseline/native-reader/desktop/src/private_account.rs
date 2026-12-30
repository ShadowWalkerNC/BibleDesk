//! Optional private native account surface. Default/public app has no account
//! startup, no network, no token fields. This module exists only in the
//! reviewed private-desktop-host build. Trusted boot pipe is explicit.
use bibledesk_api::{Reader as ApiReader,sync::{PrivateHost,SupervisorBoot,HostStatus,ConsentResult,DeviceViewStatus,Collection,Store,QueueResult}};
use eframe::egui::{self,RichText};
use std::{path::PathBuf,sync::mpsc::{self,Receiver,TryRecvError},thread,time::{Duration,Instant}};
use zeroize::{Zeroizing,Zeroize};
pub(crate) struct AccountPanel {
    active:bool,open:bool,host:PrivateHost,
    boot_rx:Option<Receiver<Result<SupervisorBoot,()>>>,boot_deadline:Option<Instant>,boot:Option<SupervisorBoot>,
    preparation:Option<Receiver<Result<(SupervisorBoot,ApiReader,Store,PathBuf),()>>>,
    journal:PathBuf,email:String,password:Zeroizing<String>,queue_collection:Collection,notice:&'static str,
}
impl Default for AccountPanel {
    fn default()->Self{Self{active:false,open:false,host:PrivateHost::default(),boot_rx:None,boot_deadline:None,boot:None,preparation:None,journal:PathBuf::new(),email:String::new(),password:Zeroizing::new(String::new()),queue_collection:Collection::Notes,notice:""}}
}
impl AccountPanel {
    pub(crate) fn from_pipe(journal:PathBuf)->Self{
        let mut this=Self::default();this.active=true;this.open=true;this.journal=journal;this.notice="Waiting for the reviewed private host…";
        let(tx,rx)=mpsc::sync_channel(1);
        if thread::Builder::new().name("bibledesk-private-bootstrap".into()).spawn(move||{
            use std::io::IsTerminal;let input=std::io::stdin();let result=if input.is_terminal(){Err(())}else{SupervisorBoot::read_private_pipe(input.lock()).map_err(|_|())};let _=tx.send(result);
        }).is_ok(){this.boot_rx=Some(rx);this.boot_deadline=Some(Instant::now()+Duration::from_secs(3));}else{this.notice="Private host not available.";}
        this
    }
    #[cfg(feature="private-edition-client")]
    pub(crate) fn from_boot_receiver(journal:PathBuf,rx:Receiver<Result<SupervisorBoot,()>>)->Self{
        let mut this=Self::default();this.active=true;this.open=true;this.journal=journal;this.notice="Waiting for the reviewed private host…";this.boot_rx=Some(rx);this.boot_deadline=Some(Instant::now()+Duration::from_secs(3));this
    }
    fn prepare(&mut self,create:bool){
        let Some(boot)=self.boot.take()else{return;};
        let journal=self.journal.clone();
        let(tx,rx)=mpsc::sync_channel(1);
        let launched=thread::Builder::new().name("bibledesk-private-profile".into()).spawn(move||{
            let result=(||->Result<_,()>{
                // Only the dedicated sibling of the already locked native profile.
                // Explicit first setup may create it; reopen never silently resets it.
                let raw_parent=journal.parent().ok_or(())?;
                PrivateHost::validate_profile_dir(raw_parent).map_err(|_|())?;
                let parent=raw_parent.canonicalize().map_err(|_|())?;
                PrivateHost::validate_profile_dir(&parent).map_err(|_|())?;
                let dir=parent.join("private-connected-host");
                if !dir.exists(){if !create{return Err(());}std::fs::create_dir(&dir).map_err(|_|())?;}
                let metadata=std::fs::symlink_metadata(&dir).map_err(|_|())?;
                if !metadata.is_dir()||metadata.file_type().is_symlink(){return Err(());}
                PrivateHost::validate_profile_dir(&dir).map_err(|_|())?;
                // Verify exact local ASV/WEB source admission before account operations.
                let reader=ApiReader::open().map_err(|_|())?;
                let store=if create{Store::create_local(&dir,boot.deployment())}else{Store::reopen_local(&dir,boot.deployment(),&reader)}.map_err(|_|())?;
                Ok((boot,reader,store,dir))
            })();
            let _=tx.send(result);
        }).is_ok();
        if launched{self.preparation=Some(rx);self.notice="Preparing the isolated private store…";}else{self.notice="Private host not available.";}
    }
    pub(crate) fn active(&self)->bool{self.active}
    pub(crate) fn toolbar(&mut self,ui:&mut egui::Ui){
        if self.active&&ui.button("Private account...").clicked(){self.open=true;}
        if self.active{ui.small(match self.host.status(){HostStatus::Connected=>"Connected",HostStatus::RemoteSignedOut=>"Signed out",HostStatus::RemoteSignOutUnknown=>"Sign-out unverified",_=>"Private account"});}
    }
    pub(crate) fn render(&mut self,ui:&mut egui::Ui,loaded_source:&str){
        if !self.active{return;}
        match self.boot_rx.as_ref().map(|rx|rx.try_recv()){
            Some(Ok(Ok(boot)))=>{self.boot_rx=None;self.boot=Some(boot);self.notice="Private host received. Choose first setup or reopen.";}
            Some(Ok(Err(())))|Some(Err(TryRecvError::Disconnected))=>{self.boot_rx=None;self.notice="Private host unavailable. Offline reading is unchanged.";}
            _=>{}
        }
        if self.boot_rx.is_some()&&self.boot_deadline.is_some_and(|deadline|Instant::now()>=deadline){
            self.boot_rx=None;self.notice="Private bootstrap timed out. Offline reading is unchanged.";
        }
        match self.preparation.as_ref().map(|rx|rx.try_recv()){
            Some(Ok(Ok((boot,reader,store,dir))))=>{
                self.preparation=None;let deployment=boot.deployment().to_owned();
                self.notice=if self.host.arm(boot,reader,store,dir,&deployment).is_ok(){"Private store ready. Sign in to this reviewed host."}else{"Private store could not be opened. Offline reading is unchanged."};
            }
            Some(Ok(Err(())))|Some(Err(TryRecvError::Disconnected))=>{self.preparation=None;self.notice="Private store unavailable. No automatic reset.";}
            _=>{}
        }
        let state=self.host.poll();
        if let Some(result)=self.host.take_consent_result(){self.notice=match result{ConsentResult::Changed=>"Consent updated. Refresh the devices to see current consent.",ConsentResult::Unknown=>"Consent outcome unknown. Private connection held; nothing will automatically retry."};}
        if let Some(result)=self.host.take_queue_result(){self.notice=match result{
            QueueResult::Ready=>"Protected queue opened for the exact current session and edition. No items sent.",
            QueueResult::ConsentRequired=>"Enable this collection explicitly and refresh before opening its protected queue.",
            QueueResult::Unavailable=>"Protected queue unavailable. Existing files left intact.",
            _=>"Protected queue operation refused. No automatic retry."};}
        if self.boot_rx.is_some()||self.preparation.is_some()||self.host.lifecycle_busy()||self.host.queue_busy()||matches!(state,HostStatus::VerifyingAccount|HostStatus::Completing|HostStatus::Attaching)||matches!(self.host.device_status(),DeviceViewStatus::Refreshing|DeviceViewStatus::Revoking){ui.ctx().request_repaint_after(Duration::from_millis(100));}
        // Compact bar only for this explicitly bootstrapped private app.
        // The owning Session supplies one shared compact utility strip.
        if !self.open{return;}
        let mut open=self.open;
        egui::Window::new("Private account").open(&mut open).resizable(true).default_width(420.).show(ui.ctx(),|ui|{
            egui::ScrollArea::vertical().max_height((ui.ctx().content_rect().height()-90.).max(180.)).show(ui,|ui|{
                ui.heading("Private account & devices");ui.label("Scripture reading remains local. No content is sent simply by signing in.");
                if !self.notice.is_empty(){ui.label(self.notice);}
                if self.boot.is_some(){
                    ui.horizontal_wrapped(|ui|{if ui.button("First-time setup").clicked(){self.prepare(true);}if ui.button("Reopen existing store").clicked(){self.prepare(false);}});
                }
                match state{
                    HostStatus::ReadyForAccount=>{
                        ui.label("Email");ui.add(egui::TextEdit::singleline(&mut self.email).char_limit(320));
                        ui.label("Password");ui.add(egui::TextEdit::singleline(&mut *self.password).password(true).char_limit(128));
                        if ui.add_enabled(!self.email.trim().is_empty()&&!self.password.is_empty(),egui::Button::new("Verify account")).clicked(){
                            let email=std::mem::take(&mut self.email);let password=std::mem::replace(&mut self.password,Zeroizing::new(String::new()));
                            if !self.host.submit_account(email,password){self.notice="Account verification not started.";}
                        }
                    }
                    HostStatus::ReviewDeviceEnrollment=>{
                        ui.label("You are reviewing this device only. Notes, bookmarks and position remain off until separately enabled.");
                        ui.horizontal_wrapped(|ui|{if ui.button("Enroll this device").clicked(){self.host.confirm_device(true);}if ui.button("Cancel local enrollment").clicked(){self.host.cancel_local();}});
                    }
                    HostStatus::Connected=>{
                        if ui.button("Refresh devices").clicked(){self.host.refresh_devices();}
                        let status=self.host.device_status();let rows=self.host.devices();
                        for(i,row)in rows.iter().enumerate(){
                            ui.group(|ui|{
                                ui.label(RichText::new(if row.current{"This device"}else{"Other verified device"}).strong());
                                ui.label(format!("Notes: {} • Bookmarks: {} • Position: {}",if row.notes{"On"}else{"Off"},if row.bookmarks{"On"}else{"Off"},if row.position{"On"}else{"Off"}));
                                if row.current{
                                    // Buttons reflect only last verified inventory; explicit action,
                                    // never unchecked local settings or automatic persistent consent.
                                    for (label,collection,enabled) in [("Notes",Collection::Notes,row.notes),("Bookmarks",Collection::Bookmarks,row.bookmarks),("Position",Collection::Position,row.position)]{
                                        if ui.add_enabled(!self.host.lifecycle_busy(),egui::Button::new(format!("{} {label}",if enabled{"Disable"}else{"Enable"}))).clicked(){if self.host.set_consent(collection,!enabled,true){self.notice="Updating explicit consent…";}}
                                    }
                                }else if ui.button("Review device revocation").clicked(){self.host.review_other_device(i);}
                            });
                        }
                        if matches!(status,DeviceViewStatus::ConfirmOther{..}){
                            ui.label("Remove the reviewed other device from the authority?");
                            ui.horizontal_wrapped(|ui|{if ui.button("Confirm revoke").clicked(){self.host.confirm_other_revoke(true);}if ui.button("Cancel").clicked(){self.host.cancel_device_review();}});
                        }
                        if matches!(status,DeviceViewStatus::Reconcile){ui.label("Outcome unknown. Refresh before any new action.");}
                        ui.separator();ui.label("Protected local queue (optional)");
                        ui.horizontal_wrapped(|ui|{
                            ui.selectable_value(&mut self.queue_collection,Collection::Notes,"Notes");
                            ui.selectable_value(&mut self.queue_collection,Collection::Bookmarks,"Bookmarks");
                            ui.selectable_value(&mut self.queue_collection,Collection::Position,"Position");
                        });
                        if matches!(loaded_source,"ASV"|"WEB"){
                            if let Ok(pack)=crate::bundled::provenance(loaded_source){
                                let available=!self.host.queue_busy()&&!self.host.lifecycle_busy();
                                if ui.add_enabled(available,egui::Button::new("Create protected queue")).clicked(){
                                    self.host.prepare_queue(self.queue_collection,pack.id.clone(),pack.sha256.clone(),true,true);
                                }
                                if ui.add_enabled(available,egui::Button::new("Reopen exact protected queue")).clicked(){
                                    self.host.prepare_queue(self.queue_collection,pack.id,pack.sha256,false,true);
                                }
                            }
                        }else{ui.label("Select a verified supported bundled edition first.");}
                        ui.small("Creating or reopening a queue does not send any study content.");
                        if ui.button("Sign out this device").clicked(){if self.host.sign_out(true){self.notice="Requesting remote sign-out…";}}
                    }
                    HostStatus::VerifyingAccount|HostStatus::Completing|HostStatus::Attaching=>{ui.spinner();ui.label("Working with the reviewed private host…");if ui.button("Cancel locally").clicked(){self.host.cancel_local();self.password.zeroize();}}
                    HostStatus::RemoteSignedOut=>{ui.label("Remote sign-out acknowledged. Local reading remains available.");}
                    HostStatus::RemoteSignOutUnknown=>{ui.label("Remote sign-out could not be verified; local access closed.");}
                    HostStatus::Unavailable=>{ui.label("Private connection unavailable. Offline reading remains available.");}
                    _=>{}
                }
                ui.separator();ui.small("Private pilot. No public account endpoint or cross-device sync is enabled by this screen.");
            });
        });
        if !open{self.password.zeroize();self.email.clear();}
        self.open=open;
    }
}
impl Drop for AccountPanel {fn drop(&mut self){self.password.zeroize();self.host.cancel_local();}}
