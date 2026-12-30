//! Update orchestration. All network operations are explicit user actions.
mod manual;
use super::update_core::{self as core, Channel, Release};
use eframe::egui;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{mpsc, Mutex},
};
const CURRENT: &str = match option_env!("BIBLEDESK_RELEASE_VERSION") {
    Some(v) => v,
    None => "Private review build",
};
fn err(s: &str) -> io::Error {
    io::Error::other(s)
}
// Protocol 1 authenticates two files. It supplies neither a recoverable install
// inventory nor a reversible profile schema transition. Configuration alone must
// never enable it. Replace this guard only with a verified recovery protocol.
const RECOVERY_HOLD: &str =
    "Automatic updates are disabled. This build cannot restore a partial installation or a migrated library.";
fn require_recovery() -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, RECOVERY_HOLD))
}

fn retain_verified(original: &Path, retained: &Path) -> io::Result<()> {
    let before = core::sha_file(original, core::MAX_ARTIFACT)?;
    if before.0 == 0 {
        return Err(err("Cannot retain an empty executable"));
    }
    let mut source = fs::File::open(original)?.take(before.0 + 1);
    // Never replace an earlier recovery copy, including a partial one.
    let mut output = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(retained)?;
    io::copy(&mut source, &mut output)?;
    output.sync_all()?;
    drop(output);
    if core::sha_file(retained, before.0)? != before
        || core::sha_file(original, before.0)? != before
    {
        return Err(err("Cannot verify retained executable"));
    }
    Ok(())
}

fn config(channel: Channel) -> io::Result<([u8; 32], String)> {
    require_recovery()?;
    core::Version::parse(
        option_env!("BIBLEDESK_RELEASE_VERSION")
            .ok_or_else(|| err("Release version is not configured"))?,
    )?;
    let key = option_env!("BIBLEDESK_UPDATE_PUBKEY")
        .ok_or_else(|| err("Release signing key is not configured"))?;
    let raw = core::hex(key, 32)?;
    let key = raw.try_into().map_err(|_| err("Invalid public key"))?;
    let url = match channel {
        Channel::Stable => option_env!("BIBLEDESK_UPDATE_STABLE_URL"),
        Channel::Beta => option_env!("BIBLEDESK_UPDATE_BETA_URL"),
    }
    .ok_or_else(|| err("Release manifest endpoint is not configured"))?;
    if !core::https(url) {
        return Err(err("Invalid manifest endpoint"));
    }
    Ok((key, url.into()))
}
fn normal_dir(path: &Path) -> io::Result<()> {
    let md = fs::symlink_metadata(path)?;
    if !md.is_dir() || md.file_type().is_symlink() {
        return Err(err("Expected ordinary local directory"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if md.file_attributes() & 0x400 != 0 {
            return Err(err("Reparse point rejected"));
        }
    }
    Ok(())
}
fn session_dir() -> io::Result<PathBuf> {
    let base = PathBuf::from(
        std::env::var_os("LOCALAPPDATA")
            .ok_or_else(|| err("Local application storage unavailable"))?,
    );
    normal_dir(&base)?;
    let root = base.join("BibleDesk Updates");
    match fs::create_dir(&root) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => normal_dir(&root)?,
        Err(e) => return Err(e),
    }
    let stage = root.join(format!(
        "update-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| err("Clock invalid"))?
            .as_nanos()
    ));
    fs::create_dir(&stage)?;
    Ok(stage)
}
fn read_manifest(path: &Path) -> io::Result<Vec<u8>> {
    let (_, _) = core::sha_file(path, core::MAX_MANIFEST)?;
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(core::MAX_MANIFEST + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > core::MAX_MANIFEST {
        return Err(err("Manifest too large"));
    }
    Ok(bytes)
}
fn download(url: &str, to: &Path, max: u64) -> io::Result<()> {
    if !core::https(url) || to.exists() {
        return Err(err("Unsafe download target"));
    }
    let system =
        PathBuf::from(std::env::var_os("SystemRoot").ok_or_else(|| err("Windows required"))?);
    let curl = system.join("System32").join("curl.exe");
    let mut cmd = Command::new(curl);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let status = cmd
        .args([
            "-q",
            "--fail",
            "--silent",
            "--show-error",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--location",
            "--max-redirs",
            "3",
            "--connect-timeout",
            "15",
            "--max-time",
            "900",
            "--max-filesize",
            &max.to_string(),
            "--output",
        ])
        .arg(to)
        .arg("--")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if !status.success() {
        return Err(err("HTTPS download failed; no installation started"));
    }
    let (size, _) = core::sha_file(to, max)?;
    if size == 0 {
        return Err(err("Empty download"));
    }
    Ok(())
}
// Bind consent to all signed metadata, including the expected installed executable.
fn manifest_id(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn approved_release(
    bytes: &[u8],
    key: &[u8; 32],
    channel: Channel,
    current: &str,
    expected: &str,
) -> io::Result<Release> {
    if manifest_id(bytes) != expected {
        return Err(err("The release changed. Check for updates again."));
    }
    core::verified_release(bytes, key, channel, current)?.ok_or_else(|| err("Release not newer"))
}
#[derive(Clone)]
struct Offer {
    approved: String,
    release: Release,
    manifest: PathBuf,
    channel: Channel,
    stage: PathBuf,
}
fn check(channel: Channel) -> io::Result<Option<Offer>> {
    let (key, url) = config(channel)?;
    let stage = session_dir()?;
    let manifest = stage.join("release.json");
    download(&url, &manifest, core::MAX_MANIFEST)?;
    let bytes = read_manifest(&manifest)?;
    Ok(
        core::verified_release(&bytes, &key, channel, CURRENT)?.map(|release| Offer {
            approved: manifest_id(&bytes),
            release,
            manifest,
            channel,
            stage,
        }),
    )
}
fn get_installer(offer: Offer) -> io::Result<Offer> {
    let (key, _) = config(offer.channel)?;
    let release = approved_release(
        &read_manifest(&offer.manifest)?,
        &key,
        offer.channel,
        CURRENT,
        &offer.approved,
    )?;
    let partial = offer.stage.join("installer.download");
    let final_file = offer.stage.join("installer.exe");
    download(&release.artifact_url, &partial, release.bytes)?;
    core::verify_artifact(&partial, &release)?;
    fs::rename(&partial, &final_file)?;
    Ok(offer)
}
struct Pending {
    offer: Offer,
    exe: PathBuf,
    journal: PathBuf,
}
static PENDING: Mutex<Option<Pending>> = Mutex::new(None);
pub fn launch_after_exit() -> io::Result<()> {
    let Some(plan) = PENDING
        .lock()
        .map_err(|_| err("Update state unavailable"))?
        .take()
    else {
        return Ok(());
    };
    require_recovery()?;
    let helper = plan.offer.stage.join("rollback-helper.exe");
    if helper.exists() {
        return Err(err("Existing helper file"));
    }
    retain_verified(&plan.exe, &helper)?;
    Command::new(&helper)
        .arg("--update-helper")
        .arg(&plan.offer.stage)
        .arg(&plan.exe)
        .arg(&plan.journal)
        .arg(plan.offer.channel.label())
        .arg(std::process::id().to_string())
        .arg(&plan.offer.approved)
        .spawn()?;
    Ok(())
}
#[cfg(windows)]
fn wait_for_parent(pid: u32) -> io::Result<()> {
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut std::ffi::c_void;
        fn WaitForSingleObject(h: *mut std::ffi::c_void, ms: u32) -> u32;
        fn CloseHandle(h: *mut std::ffi::c_void) -> i32;
    }
    // SAFETY: only a non-null synchronization handle is waited on. This function
    // owns the handle and closes it once after the bounded wait.
    unsafe {
        let h = OpenProcess(0x0010_0000, 0, pid);
        if h.is_null() {
            let e = io::Error::last_os_error();
            if e.raw_os_error() == Some(87) {
                return Ok(());
            }
            return Err(e);
        }
        let result = WaitForSingleObject(h, 30000);
        CloseHandle(h);
        if result != 0 {
            return Err(err("Original application did not exit safely"));
        }
    }
    Ok(())
}
#[cfg(not(windows))]
fn wait_for_parent(_: u32) -> io::Result<()> {
    Err(err("Windows updater only"))
}
fn validate_install_path(exe: &Path, journal: &Path) -> io::Result<()> {
    // The installer stores a library directory and its shortcuts reopen reading.state.
    if !exe.is_absolute()
        || !journal.is_absolute()
        || !journal
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("reading.state"))
    {
        return Err(err(
            "Use manual updates for a custom journal. Your file has not changed.",
        ));
    }
    let program = exe
        .parent()
        .ok_or_else(|| err("Missing install directory"))?;
    normal_dir(program)?;
    let lib = journal
        .parent()
        .ok_or_else(|| err("Missing library directory"))?;
    normal_dir(lib)?;
    let has_uninstaller =
        program.join("unins000.exe").is_file() || program.join("uninstall.exe").is_file();
    if !exe
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("BibleDesk.exe"))
        || !has_uninstaller
    {
        return Err(err("Only installed BibleDesk supports automatic updates"));
    }
    let a = fs::canonicalize(program)?.to_string_lossy().to_lowercase();
    let b = fs::canonicalize(lib)?.to_string_lossy().to_lowercase();
    if a == b || a.starts_with(&(b.clone() + "\\")) || b.starts_with(&(a + "\\")) {
        return Err(err("Library and application must be separate"));
    }
    Ok(())
}
// Failure after setup is not evidence that the previous application can still
// read this library. Never open either executable on an uncertain profile.
fn restart_after_setup(
    setup_ok: bool,
    installed_ok: bool,
    exe: &Path,
    journal: &Path,
) -> io::Result<Command> {
    if !setup_ok || !installed_ok {
        return Err(err(
            "Installation incomplete. Retain the previous executable and library for recovery.",
        ));
    }
    require_recovery()?;
    let mut cmd = Command::new(exe);
    cmd.arg(journal).arg("--resume-profile");
    Ok(cmd)
}
fn helper(
    stage: &Path,
    exe: &Path,
    journal: &Path,
    channel: Channel,
    pid: u32,
    approved: &str,
) -> io::Result<()> {
    let (key, _) = config(channel)?;
    wait_for_parent(pid)?;
    validate_install_path(exe, journal)?;
    normal_dir(stage)?;
    let release = approved_release(
        &read_manifest(&stage.join("release.json"))?,
        &key,
        channel,
        CURRENT,
        approved,
    )?;
    let installer = stage.join("installer.exe");
    core::verify_artifact(&installer, &release)?;
    let old = stage.join("rollback-helper.exe");
    let (_, old_hash) = core::sha_file(&old, core::MAX_ARTIFACT)?;
    let (_, installed_hash) = core::sha_file(exe, core::MAX_ARTIFACT)?;
    if old_hash != installed_hash {
        return Err(err("Original executable changed; update aborted"));
    }
    let folder = exe
        .parent()
        .ok_or_else(|| err("Missing install directory"))?;
    let lib = journal
        .parent()
        .ok_or_else(|| err("Missing library directory"))?;
    let status = Command::new(&installer)
        .args([
            "/SILENT",
            "/NORESTART",
            "/NOCLOSEAPPLICATIONS",
            "/NORESTARTAPPLICATIONS",
            "/SP-",
        ])
        .arg(format!("/DIR={}", folder.display()))
        .arg(format!("/BIBLELIBRARY={}", lib.display()))
        .arg(format!("/LOG={}", stage.join("setup.log").display()))
        .status();
    let mut log = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(stage.join("update-result.txt"))?;
    let installed_ok = core::sha_file(exe, release.installed_exe_bytes).is_ok_and(|(n, h)| {
        n == release.installed_exe_bytes && h.eq_ignore_ascii_case(&release.installed_exe_sha256)
    });
    match restart_after_setup(
        status.as_ref().is_ok_and(|s| s.success()),
        installed_ok,
        exe,
        journal,
    ) {
        Ok(mut command) => {
            writeln!(log, "Setup verified. Restart requested.")?;
            command.spawn()?;
            Ok(())
        }
        Err(reason) => {
            writeln!(log, "Automatic restart stopped. {reason}")?;
            Err(reason)
        }
    }
}
pub fn maybe_helper_mode() -> Option<io::Result<()>> {
    let mut a = std::env::args_os().skip(1);
    if a.next()?.to_string_lossy() != "--update-helper" {
        return None;
    }
    Some((|| {
        let stage = PathBuf::from(a.next().ok_or_else(|| err("Missing stage"))?);
        let exe = PathBuf::from(a.next().ok_or_else(|| err("Missing application"))?);
        let journal = PathBuf::from(a.next().ok_or_else(|| err("Missing library"))?);
        let ch = match a.next().and_then(|x| x.into_string().ok()).as_deref() {
            Some("stable") => Channel::Stable,
            Some("beta") => Channel::Beta,
            _ => return Err(err("Unknown channel")),
        };
        let pid = a
            .next()
            .and_then(|x| x.into_string().ok())
            .and_then(|x| x.parse().ok())
            .ok_or_else(|| err("Missing parent PID"))?;
        let approved = a
            .next()
            .and_then(|x| x.into_string().ok())
            .ok_or_else(|| err("Missing manifest identity"))?;
        core::hex(&approved, 32)?;
        if a.next().is_some() {
            return Err(err("Unexpected arguments"));
        };
        helper(&stage, &exe, &journal, ch, pid, &approved)
    })())
}
#[derive(Default)]
pub struct UpdateState {
    pub open: bool,
    beta: bool,
    lookup: Option<mpsc::Receiver<String>>,
    message: String,
    offer: Option<Offer>,
    waiting: Option<mpsc::Receiver<io::Result<Option<Offer>>>>,
    downloading: bool,
    ready: Option<Offer>,
}
impl UpdateState {
    fn dismiss(&mut self) {
        // Drop the response channel. An already running transfer may finish in
        // its isolated stage, but it no longer has permission to close the reader.
        *self = Self {
            beta: self.beta,
            ..Default::default()
        };
    }
    fn controls(&mut self, ui: &mut egui::Ui, dirty: bool, journal: &Path) {
        if require_recovery().is_err() {
            ui.label(RECOVERY_HOLD);
            ui.label("Check the latest stable Windows release on GitHub. GitHub receives your network address. No app version, library or account details are sent. Nothing is downloaded except release information.");
            if ui.button("Check for updates").clicked() {
                let (tx, rx) = mpsc::channel();
                self.lookup = Some(rx);
                self.message = "Checking the official Windows release…".into();
                std::thread::spawn(move || { let _ = tx.send(manual::check()); });
            }
            ui.hyperlink_to("Review official releases on GitHub", manual::RELEASES);
            return;
        }
        let previous = self.beta;
        ui.radio_value(&mut self.beta, false, "Stable releases");
        ui.radio_value(&mut self.beta, true, "Beta releases");
        if self.beta != previous {
            self.offer = None;
            self.message.clear();
        }
        let channel = if self.beta {
            Channel::Beta
        } else {
            Channel::Stable
        };
        let configured = config(channel).is_ok();
        if !configured {
            ui.label(RECOVERY_HOLD);
        }
        if ui
            .add_enabled(configured, egui::Button::new("Check for updates"))
            .clicked()
        {
            if let Err(e) =
                std::env::current_exe().and_then(|exe| validate_install_path(&exe, journal))
            {
                self.message = e.to_string();
                return;
            }
            self.offer = None;
            self.message = "Checking signed release manifest…".into();
            let (tx, rx) = mpsc::channel();
            self.waiting = Some(rx);
            std::thread::spawn(move || {
                let _ = tx.send(check(channel));
            });
        }
        if let Some(offer) = &self.offer {
            ui.heading(format!("Version {}", offer.release.version));
            egui::ScrollArea::vertical()
                .max_height(140.)
                .show(ui, |ui| {
                    ui.label(&offer.release.notes);
                });
            ui.label(format!(
                "Download {:.1} MiB. Back up your library before upgrading.",
                offer.release.bytes as f64 / 1048576.
            ));
            if ui
                .add_enabled(
                    configured && !dirty,
                    egui::Button::new("Accept and upgrade"),
                )
                .clicked()
            {
                if let Some(accepted) = self.offer.take() {
                    self.message = "Downloading and verifying…".into();
                    self.downloading = true;
                    let (tx, rx) = mpsc::channel();
                    self.waiting = Some(rx);
                    std::thread::spawn(move || {
                        let _ = tx.send(get_installer(accepted).map(Some));
                    });
                }
            }
        }
    }
    pub fn ui(&mut self, ctx: &egui::Context, dirty: bool, journal: &Path) {
        if !self.open {
            if self.lookup.is_some() || self.waiting.is_some() || self.ready.is_some() || self.offer.is_some() {
                self.dismiss();
            }
            return;
        }
        if let Some(rx) = &self.lookup {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
                result => {
                    self.lookup = None;
                    self.message = result.unwrap_or_else(|_| "Version check unavailable.".into());
                }
            }
        }
        if let Some(rx) = &self.waiting {
            match rx.try_recv() {
                Ok(Ok(Some(o))) => {
                    if self.downloading {
                        self.ready = Some(o);
                        self.message =
                            "Verified installer ready. Save any open edits to continue.".into();
                    } else {
                        self.offer = Some(o);
                        self.message = "New signed release available.".into();
                    }
                    self.waiting = None;
                    self.downloading = false;
                }
                Ok(Ok(None)) => {
                    self.message = "No newer release.".into();
                    self.waiting = None;
                    self.downloading = false;
                }
                Ok(Err(e)) => {
                    self.message = e.to_string();
                    self.waiting = None;
                    self.downloading = false;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.message = "Update worker stopped.".into();
                    self.waiting = None;
                    self.downloading = false;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(250));
                }
            }
        }
        let mut open = self.open;
        let mut later = false;
        egui::Window::new("BibleDesk updates")
            .open(&mut open)
            .collapsible(false)
            .vscroll(true)
            .show(ctx, |ui| {
                ui.label(concat!("BibleDesk ", env!("BIBLEDESK_PRODUCT_VERSION")));
                if self.waiting.is_some() && self.downloading {
                    ui.label("Closing cancels installation. The current download may finish in the background.");
                }
                ui.add_enabled_ui(self.lookup.is_none() && self.waiting.is_none() && self.ready.is_none(), |ui| {
                    self.controls(ui, dirty, journal);
                });
                if !self.message.is_empty() {
                    ui.label(&self.message);
                }
                if dirty {
                    ui.label("Save or close your active edits before upgrading.");
                }
                later = ui.button("Later").clicked();
            });
        if !open || later {
            self.dismiss();
            return;
        }
        if let Some(o) = self.ready.take() {
            if dirty {
                self.ready = Some(o);
            } else {
                if let Err(reason) = require_recovery() {
                    self.message = reason.to_string();
                    return;
                }
                match std::env::current_exe().and_then(|exe| {
                    validate_install_path(&exe, journal)?;
                    let mut p = PENDING
                        .lock()
                        .map_err(|_| err("Update state unavailable"))?;
                    *p = Some(Pending {
                        offer: o,
                        exe,
                        journal: journal.to_owned(),
                    });
                    Ok(())
                }) {
                    Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                    Err(e) => self.message = e.to_string(),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore]
    fn child_fixture() {
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    #[test]
    #[cfg(windows)]
    fn real_child_exit_and_no_implicit_rollback() {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "updater::tests::child_fixture"])
            .spawn()
            .unwrap();
        wait_for_parent(child.id()).unwrap();
        assert!(child.wait().unwrap().success());
        let stage = std::env::temp_dir().join(format!(
            "bd-fake-update-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&stage).unwrap();
        let profile = stage.join("fictional-note");
        fs::write(&profile, b"untouched").unwrap();
        let exe = stage.join("new.exe");
        let old = stage.join("old.exe");
        fs::write(&exe, b"new candidate").unwrap();
        fs::write(&old, b"old candidate").unwrap();
        assert!(restart_after_setup(true, true, &exe, &profile).is_err());
        assert!(restart_after_setup(false, true, &exe, &profile).is_err());
        assert!(restart_after_setup(true, false, &exe, &profile).is_err());
        assert_eq!(fs::read(old).unwrap(), b"old candidate");
        assert_eq!(fs::read(profile).unwrap(), b"untouched");
    }
}
#[cfg(test)]
mod r3_tests;

// Private internal recovery runner; protocol 1 stays blocked at every entry point.
mod transaction;
// No UI, updater endpoint, installer or automatic discovery calls this API.
// An explicit trusted disposable root and authenticated reviewed receipt are required.
#[allow(unused_imports)]
pub(crate) use transaction::{draft_private_manifest, prepare_reviewed_private, run_reviewed_private, PrivateManifestRequest, PrivateReview, PrivateRunRequest};
