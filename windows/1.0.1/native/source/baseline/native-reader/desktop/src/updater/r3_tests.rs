use super::*;
use std::path::PathBuf;

fn scratch(label: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!(
        "R3 update {label} {}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&base).unwrap();
    base
}

#[test]
fn r3_unconfigured_build_does_not_claim_an_installed_release() {
    if option_env!("BIBLEDESK_RELEASE_VERSION").is_none() {
        assert!(config(Channel::Stable).is_err());
        assert!(config(Channel::Beta).is_err());
        assert!(core::Version::parse(CURRENT).is_err());
    }
}

#[test]
fn r3_closing_the_dialog_discards_the_pending_install_intent() {
    let dir = scratch("later");
    let (_tx, rx) = mpsc::channel();
    let mut state = UpdateState {
        waiting: Some(rx),
        downloading: true,
        open: false,
        ..Default::default()
    };
    let ctx = egui::Context::default();
    ctx.run_ui(Default::default(), |ui| {
        state.ui(ui.ctx(), false, &dir.join("reading.state"))
    })
    .drop_without_applying_deltas();
    assert!(state.waiting.is_none() && !state.downloading && state.ready.is_none());
    assert!(PENDING.lock().unwrap().is_none());
}

#[test]
fn r3_installer_cannot_retarget_a_nonstandard_journal() {
    let dir = scratch("profile");
    let program = dir.join("Fictional App");
    let library = dir.join("Étude QA");
    fs::create_dir(&program).unwrap();
    fs::create_dir(&library).unwrap();
    let exe = program.join("BibleDesk.exe");
    // Non-executable sentinels. This test calls only the path validator.
    fs::write(&exe, b"fictional file").unwrap();
    assert!(validate_install_path(&exe, &library.join("reading.state")).is_err());
    fs::write(program.join("unins000.exe"), b"fixture").unwrap();
    assert!(validate_install_path(&exe, &library.join("reading.state")).is_ok());
    assert!(validate_install_path(&exe, &program.join("reading.state")).is_err());
    assert!(validate_install_path(&exe, &library.join("other.state")).is_err());
}

fn signed_fixture() -> (Offer, [u8; 32], Vec<u8>) {
    use ring::signature::{Ed25519KeyPair, KeyPair};
    let key_bytes = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).unwrap();
    let signer = Ed25519KeyPair::from_pkcs8(key_bytes.as_ref()).unwrap();
    let key = signer.public_key().as_ref().try_into().unwrap();
    let payload = b"inert fixture";
    let sign = |installed: &[u8]| {
        let body=serde_json::json!({
          "schema":1,"installer_protocol":1,"app_id":core::APP_ID,
          "channel":"beta","version":"1.0.0-beta.30","platform":"windows-x64",
          "notes":"Fictional beta","artifact_url":"https://example.invalid/fixture.exe",
          "bytes":payload.len(),"sha256":format!("{:x}",Sha256::digest(payload)),
          "installed_exe_bytes":installed.len(),"installed_exe_sha256":format!("{:x}",Sha256::digest(installed))
        }).to_string();
        let signature: String = signer
            .sign(body.as_bytes())
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        serde_json::to_vec(&serde_json::json!({"manifest":body,"signature":signature})).unwrap()
    };
    let stage = scratch("reviewed");
    let manifest = stage.join("release.json");
    let bytes = sign(b"image A");
    fs::write(&manifest, &bytes).unwrap();
    let channel = Channel::Beta;
    let release = core::verified_release(&bytes, &key, channel, "1.0.0-beta.29")
        .unwrap()
        .unwrap();
    fs::write(stage.join("fixture.payload"), payload).unwrap();
    (
        Offer {
            approved: manifest_id(&bytes),
            release,
            manifest,
            channel,
            stage,
        },
        key,
        sign(b"image B"),
    )
}

#[test]
fn r3_consent_is_bound_to_the_entire_signed_release() {
    let (offer, key, replacement) = signed_fixture();
    let current = "1.0.0-beta.29";
    let bytes = read_manifest(&offer.manifest).unwrap();
    let accepted = approved_release(&bytes, &key, offer.channel, current, &offer.approved).unwrap();
    core::verify_artifact(&offer.stage.join("fixture.payload"), &accepted).unwrap();
    assert!(approved_release(&bytes, &key, Channel::Stable, current, &offer.approved).is_err());
    let other = core::verified_release(&replacement, &key, offer.channel, current)
        .unwrap()
        .unwrap();
    assert_eq!(other.version, accepted.version);
    assert_eq!(other.sha256, accepted.sha256);
    assert_ne!(other.installed_exe_sha256, accepted.installed_exe_sha256);
    assert!(approved_release(&replacement, &key, offer.channel, current, &offer.approved).is_err());
}

#[test]
fn r3_settings_action_and_dirty_edits_hold_ready_update_until_dismissed() {
    let dir = scratch("settings");
    let path = dir.join("reading.state");
    let mut reader = crate::Reader::open(path.clone()).unwrap();
    let before = fs::read(&path).unwrap();
    reader.preferences.begin();
    let ctx = egui::Context::default();
    let click = crate::test_clicks(ctx.clone(), std::cell::Cell::new(true));
    click(&mut reader, "Software updates");
    assert!(reader.updater.open);
    reader.preferences.draft.as_mut().unwrap().night = !reader.preferences.active.night;
    let dirty = reader.nav_locked();
    assert!(dirty);
    reader.updater.ready = Some(signed_fixture().0);
    ctx.run_ui(Default::default(), |ui| {
        reader.updater.ui(ui.ctx(), dirty, &path)
    })
    .drop_without_applying_deltas();
    assert!(reader.updater.ready.is_some());
    assert!(PENDING.lock().unwrap().is_none());
    reader.updater.open = false;
    reader.preferences.draft = None;
    assert!(!reader.nav_locked());
    ctx.run_ui(Default::default(), |ui| {
        reader.updater.ui(ui.ctx(), false, &path)
    })
    .drop_without_applying_deltas();
    assert!(reader.updater.ready.is_none());
    assert!(PENDING.lock().unwrap().is_none());
    assert_eq!(fs::read(path).unwrap(), before);
}

#[test]
fn r3_recovery_blocks_both_channels_and_direct_helper() {
    let stage = scratch("hold");
    for channel in [Channel::Stable, Channel::Beta] {
        assert_eq!(
            config(channel).unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
        let result = helper(
            &stage,
            &stage.join("inert.bin"),
            &stage.join("reading.state"),
            channel,
            0,
            "unapproved",
        );
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Unsupported);
    }
    assert_eq!(fs::read_dir(stage).unwrap().count(), 0);
    assert!(PENDING.lock().unwrap().is_none());
}

#[test]
fn r3_recovery_retained_copy_is_byte_verified_and_never_replaced() {
    let stage = scratch("retain");
    let original = stage.join("before.bin");
    let retained = stage.join("retained.bin");
    fs::write(&original, b"inert old image").unwrap();
    retain_verified(&original, &retained).unwrap();
    assert_eq!(
        core::sha_file(&original, 100).unwrap(),
        core::sha_file(&retained, 100).unwrap()
    );
    fs::write(&original, b"partial").unwrap();
    assert_eq!(
        retain_verified(&original, &retained).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(&retained).unwrap(), b"inert old image");
    let empty = stage.join("empty.bin");
    let never = stage.join("never.bin");
    fs::write(&empty, b"").unwrap();
    assert!(retain_verified(&empty, &never).is_err());
    assert!(!never.exists());
}

#[test]
fn r3_recovery_no_restart_or_rollback_on_partial_or_migrated_profile() {
    let stage = scratch("Étude recovery QA");
    let library = stage.join("My Library");
    fs::create_dir(&library).unwrap();
    let path = library.join("reading.state");
    let notes = library.join("fictional-notes");
    let installed = stage.join("current.bin");
    let retained = stage.join("retained.bin");
    fs::write(&notes, b"never rewrite").unwrap();
    fs::write(&installed, b"inert original").unwrap();
    retain_verified(&installed, &retained).unwrap();
    for profile in ["original format", "future incompatible format"] {
        fs::write(&path, profile).unwrap();
        for (setup_ok, installed_ok) in [(false, false), (false, true), (true, false), (true, true)]
        {
            fs::write(
                &installed,
                if installed_ok {
                    "fictional new"
                } else {
                    "partial"
                },
            )
            .unwrap();
            let failure =
                restart_after_setup(setup_ok, installed_ok, &installed, &path).unwrap_err();
            if setup_ok && installed_ok {
                assert_eq!(failure.kind(), io::ErrorKind::Unsupported);
            } else {
                assert!(failure.to_string().contains("incomplete"));
            }
            assert_eq!(fs::read_to_string(&path).unwrap(), profile);
            assert_eq!(fs::read(&notes).unwrap(), b"never rewrite");
            assert_eq!(fs::read(&retained).unwrap(), b"inert original");
        }
    }
}

#[test]
fn r3_recovery_dialog_explains_hold_without_starting_work() {
    let stage = scratch("dialog");
    let ctx = egui::Context::default();
    let mut state = UpdateState {
        open: true,
        ..Default::default()
    };
    let mut seen = false;
    for _ in 0..4 {
        let output = ctx.run_ui(Default::default(), |ui| {
            state.ui(ui.ctx(), false, &stage.join("reading.state"))
        });
        seen |= output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==RECOVERY_HOLD));
        output.drop_without_applying_deltas();
    }
    assert!(seen);
    assert!(state.lookup.is_none());
    assert!(state.waiting.is_none() && state.offer.is_none() && state.ready.is_none());
    assert!(PENDING.lock().unwrap().is_none());
    assert_eq!(fs::read_dir(stage).unwrap().count(), 0);
}

#[test]
fn r3_settings_later_rejects_a_late_download_result() {
    let dir = scratch("later button");
    let path = dir.join("reading.state");
    let (tx, rx) = mpsc::channel();
    let mut state = UpdateState {
        open: true,
        beta: true,
        waiting: Some(rx),
        downloading: true,
        ..Default::default()
    };
    let ctx = egui::Context::default();
    let mut frame = |events| {
        ctx.run_ui(
            egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1024., 576.),
                )),
                ..Default::default()
            },
            |ui| state.ui(ui.ctx(), false, &path),
        )
    };
    for _ in 0..3 {
        frame(vec![]).drop_without_applying_deltas();
    }
    let output = frame(vec![]);
    let pos = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "Later" => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            _ => None,
        })
        .expect("Later is visible");
    assert!(pos.x > 0. && pos.x < 1024. && pos.y > 0. && pos.y < 576.);
    output.drop_without_applying_deltas();
    for pressed in [true, false] {
        frame(vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ])
        .drop_without_applying_deltas();
    }
    assert!(!state.open && state.beta && !state.downloading);
    assert!(tx.send(Ok(Some(signed_fixture().0))).is_err());
    assert!(PENDING.lock().unwrap().is_none());
    assert!(!path.exists());
}

#[test]
fn manual_metadata_is_never_an_install_offer() {
    let ctx = egui::Context::default();
    let (tx, rx) = mpsc::channel();
    let mut state = UpdateState { open: true, lookup: Some(rx), ..Default::default() };
    tx.send("New version".to_string()).unwrap();
    ctx.run_ui(Default::default(), |ui| state.ui(ui.ctx(), false, Path::new("unused")))
        .drop_without_applying_deltas();
    assert_eq!(state.message, "New version");
    assert!(state.lookup.is_none() && state.waiting.is_none() && state.offer.is_none() && state.ready.is_none());
    let (tx, rx) = mpsc::channel();
    state.lookup = Some(rx);
    state.dismiss();
    assert!(tx.send("Late result".to_string()).is_err());
    assert!(require_recovery().is_err());
}
