//! Local Kokoro ONNX narrator for BibleDesk desktop.
//!
//! Strictly local Kokoro-82M ONNX only (reusing the verified local Kokoro runtime/assets).
//! Never falls back to Windows SAPI / Device Voice masquerading as Kokoro.
//! Never accepts or persists private notes/journal audio — Scripture passages only.

use bibledesk_native_reader::Passage;
use eframe::egui;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

pub(crate) const KOKORO_VOICES: [(&str, &str); 6] = [
    ("af_heart", "Kokoro · Heart (Warm Female)"),
    ("af_bella", "Kokoro · Bella (Clear Female)"),
    ("af_nicole", "Kokoro · Nicole (Soft Female)"),
    ("am_michael", "Kokoro · Michael (Warm Male)"),
    ("bf_emma", "Kokoro · Emma (British Female)"),
    ("bm_george", "Kokoro · George (British Male)"),
];

pub(crate) const RATE_PRESETS: [f32; 5] = [0.80, 0.90, 1.00, 1.15, 1.30];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KokoroRuntime {
    pub(crate) dir: PathBuf,
    pub(crate) python: PathBuf,
    pub(crate) script: PathBuf,
    pub(crate) model: PathBuf,
    pub(crate) voices: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlaybackState {
    Idle,
    Synthesizing,
    Playing,
    Paused,
}

#[derive(Clone, Debug)]
struct SharedState {
    playback: PlaybackState,
    active_verse: Option<Passage>,
    status: String,
    last_wav_bytes: usize,
    last_duration_ms: u64,
}

impl Default for SharedState {
    fn default() -> Self {
        Self {
            playback: PlaybackState::Idle,
            active_verse: None,
            status: String::new(),
            last_wav_bytes: 0,
            last_duration_ms: 0,
        }
    }
}

pub(crate) struct Narrator {
    pub(crate) panel_open: bool,
    pub(crate) voice_idx: usize,
    pub(crate) speed: f32,
    runtime: Option<KokoroRuntime>,
    runtime_note: String,
    generation: Arc<AtomicU64>,
    audio_active: Arc<AtomicBool>,
    state: Arc<Mutex<SharedState>>,
    pause_requested: Arc<Mutex<bool>>,
    child_pid: Arc<Mutex<Option<u32>>>,
}

impl Default for Narrator {
    fn default() -> Self {
        let (runtime, runtime_note) = match discover_runtime() {
            Ok(rt) => (
                Some(rt),
                "Local Kokoro ONNX ready (offline, no cloud text transfer).".into(),
            ),
            Err(msg) => (None, msg),
        };
        Self {
            panel_open: false,
            voice_idx: 0,
            speed: 1.0,
            runtime,
            runtime_note,
            generation: Arc::new(AtomicU64::new(0)),
            audio_active: Arc::new(AtomicBool::new(false)),
            state: Arc::new(Mutex::new(SharedState::default())),
            pause_requested: Arc::new(Mutex::new(false)),
            child_pid: Arc::new(Mutex::new(None)),
        }
    }
}

impl Drop for Narrator {
    fn drop(&mut self) {
        self.stop();
    }
}

pub(crate) fn validate_runtime_dir(dir: &Path) -> Option<KokoroRuntime> {
    let python = dir.join("venv").join("Scripts").join("python.exe");
    let script = dir.join("kokoro_synth.py");
    let model = dir.join("kokoro-v1.0.int8.onnx");
    let voices = dir.join("voices-v1.0.bin");
    if python.is_file() && script.is_file() && model.is_file() && voices.is_file() {
        Some(KokoroRuntime {
            dir: dir.to_path_buf(),
            python,
            script,
            model,
            voices,
        })
    } else {
        None
    }
}

pub(crate) fn discover_runtime() -> Result<KokoroRuntime, String> {
    if let Ok(override_dir) = std::env::var("BIBLEDESK_KOKORO_DIR") {
        let trimmed = override_dir.trim();
        if trimmed.is_empty() {
            return Err("Local Kokoro ONNX runtime not configured (BIBLEDESK_KOKORO_DIR is empty). Offline reading continues without audio.".into());
        }
        let path = PathBuf::from(trimmed);
        return validate_runtime_dir(&path).ok_or_else(|| {
            format!(
                "Local Kokoro ONNX runtime incomplete in {}. Expected venv\\Scripts\\python.exe, kokoro_synth.py, kokoro-v1.0.int8.onnx, and voices-v1.0.bin.",
                path.display()
            )
        });
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            candidates.push(parent.join("models").join("kokoro"));
        }
    }
    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        let base = PathBuf::from(local_app);
        candidates.push(base.join("BibleDesk").join("models").join("kokoro"));
        candidates.push(base.join("PageMasterStudio").join("models").join("kokoro"));
    }
    for dir in candidates {
        if let Some(rt) = validate_runtime_dir(&dir) {
            return Ok(rt);
        }
    }
    Err("Local Kokoro ONNX runtime not found. Place verified Kokoro ONNX assets in models\\kokoro (or %LOCALAPPDATA%\\PageMasterStudio\\models\\kokoro). Offline reading continues without audio.".into())
}

pub(crate) fn clamp_speed(speed: f32) -> f32 {
    if speed.is_finite() {
        speed.clamp(0.5, 2.0)
    } else {
        1.0
    }
}

pub(crate) fn validate_voice(voice_id: &str) -> Option<&'static str> {
    KOKORO_VOICES
        .iter()
        .find(|(id, _)| *id == voice_id)
        .map(|(id, _)| *id)
}

/// Synthesize a single Scripture passage into a PCM_16 WAV file using the verified local Kokoro ONNX runner.
pub(crate) fn synthesize_scripture_wav(
    rt: &KokoroRuntime,
    scripture_text: &str,
    voice_id: &str,
    speed: f32,
    out_wav: &Path,
    child_pid_slot: Option<&Arc<Mutex<Option<u32>>>>,
) -> Result<(usize, u64), String> {
    let trimmed = scripture_text.trim();
    if trimmed.is_empty() {
        return Err("Scripture passage text is empty.".into());
    }
    let voice = validate_voice(voice_id).ok_or_else(|| format!("Unsupported Kokoro voice: {voice_id}"))?;
    let clamped = clamp_speed(speed);

    let work_dir = out_wav
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| std::env::temp_dir().join("bibledesk-kokoro-audio"));
    std::fs::create_dir_all(&work_dir)
        .map_err(|e| format!("Could not prepare temporary audio directory: {e}"))?;

    let text_file = out_wav.with_extension("txt");
    std::fs::write(&text_file, trimmed.as_bytes())
        .map_err(|e| format!("Could not write temporary Scripture text: {e}"))?;

    let mut cmd = Command::new(&rt.python);
    cmd.args(["-P", "-B"])
        .arg(&rt.script)
        .env("PAGEMASTER_KOKORO_MODEL", &rt.model)
        .env("PAGEMASTER_KOKORO_VOICES", &rt.voices)
        .env("PAGEMASTER_TTS_TEXT_FILE", &text_file)
        .env("PAGEMASTER_TTS_OUT_FILE", out_wav)
        .env("PAGEMASTER_TTS_VOICE", voice)
        .env("PAGEMASTER_TTS_SPEED", format!("{clamped:.2}"))
        .env("ONNX_PROVIDER", "CPUExecutionProvider")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let child = cmd
        .spawn()
        .map_err(|e| format!("Could not start local Kokoro ONNX runner: {e}"))?;
    if let Some(slot) = child_pid_slot {
        if let Ok(mut guard) = slot.lock() {
            *guard = Some(child.id());
        }
    }
    let output = child.wait_with_output();
    if let Some(slot) = child_pid_slot {
        if let Ok(mut guard) = slot.lock() {
            *guard = None;
        }
    }
    let _ = std::fs::remove_file(&text_file);

    let output = output.map_err(|e| format!("Local Kokoro ONNX runner failed: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Kokoro synthesis failed: {}", stderr.trim()));
    }
    let wav_bytes = std::fs::read(out_wav)
        .map_err(|e| format!("Kokoro WAV output missing: {e}"))?;
    let duration_ms = parse_wav_duration_ms(&wav_bytes)?;
    Ok((wav_bytes.len(), duration_ms))
}

/// Validate RIFF/WAVE header and compute exact PCM duration in milliseconds.
pub(crate) fn parse_wav_duration_ms(bytes: &[u8]) -> Result<u64, String> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("Invalid WAV header from Kokoro synthesis.".into());
    }
    let mut pos = 12usize;
    let mut byte_rate: u32 = 0;
    let mut data_len: u32 = 0;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]]);
        let chunk_start = pos + 8;
        if id == b"fmt " && chunk_start + 16 <= bytes.len() {
            byte_rate = u32::from_le_bytes([
                bytes[chunk_start + 8],
                bytes[chunk_start + 9],
                bytes[chunk_start + 10],
                bytes[chunk_start + 11],
            ]);
        } else if id == b"data" {
            data_len = size;
        }
        let step = 8usize.saturating_add(size as usize + (size as usize % 2));
        if step == 0 {
            break;
        }
        pos = pos.saturating_add(step);
    }
    if byte_rate == 0 || data_len == 0 {
        return Err("WAV audio contains no PCM samples.".into());
    }
    Ok((data_len as u64).saturating_mul(1000) / (byte_rate as u64))
}

#[cfg(windows)]
mod win_audio {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    #[link(name = "winmm")]
    extern "system" {
        fn mciSendStringW(
            lpsz_command: *const u16,
            lpsz_return_string: *mut u16,
            cch_return: u32,
            hwnd_callback: isize,
        ) -> u32;
    }

    fn send(cmd: &str) -> Result<String, u32> {
        let wide: Vec<u16> = OsStr::new(cmd).encode_wide().chain(Some(0)).collect();
        let mut buf = [0u16; 256];
        let err = unsafe { mciSendStringW(wide.as_ptr(), buf.as_mut_ptr(), buf.len() as u32, 0) };
        if err != 0 {
            return Err(err);
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Ok(String::from_utf16_lossy(&buf[..end]))
    }

    pub fn open_and_play(wav_path: &Path) -> Result<(), String> {
        let _ = send("close bd_kokoro");
        let path_str = wav_path.to_string_lossy();
        send(&format!("open \"{path_str}\" type waveaudio alias bd_kokoro"))
            .map_err(|e| format!("Audio device open failed (MCI {e})"))?;
        send("set bd_kokoro time format milliseconds")
            .map_err(|e| format!("Audio time format failed (MCI {e})"))?;
        send("play bd_kokoro")
            .map_err(|e| format!("Audio playback start failed (MCI {e})"))?;
        Ok(())
    }

    pub fn mode() -> String {
        send("status bd_kokoro mode").unwrap_or_default()
    }

    pub fn pause() {
        let _ = send("pause bd_kokoro");
    }

    pub fn resume() {
        let _ = send("resume bd_kokoro");
    }

    pub fn stop_and_close() {
        let _ = send("stop bd_kokoro");
        let _ = send("close bd_kokoro");
    }
}

#[cfg(not(windows))]
mod win_audio {
    use std::path::Path;
    pub fn open_and_play(_wav_path: &Path) -> Result<(), String> {
        Err("Local WAV playback is configured for Windows.".into())
    }
    pub fn mode() -> String { String::new() }
    pub fn pause() {}
    pub fn resume() {}
    pub fn stop_and_close() {}
}

impl Narrator {
    pub(crate) fn available(&self) -> bool {
        self.runtime.is_some()
    }

    pub(crate) fn runtime_note(&self) -> &str {
        &self.runtime_note
    }

    pub(crate) fn playback_state(&self) -> PlaybackState {
        self.state.lock().map(|s| s.playback).unwrap_or(PlaybackState::Idle)
    }

    pub(crate) fn active_verse(&self) -> Option<Passage> {
        self.state.lock().ok().and_then(|s| s.active_verse.clone())
    }

    pub(crate) fn status_text(&self) -> String {
        self.state
            .lock()
            .map(|s| s.status.clone())
            .unwrap_or_default()
    }

    pub(crate) fn voice_id(&self) -> &'static str {
        KOKORO_VOICES
            .get(self.voice_idx)
            .map(|(id, _)| *id)
            .unwrap_or("af_heart")
    }

    pub(crate) fn voice_label(&self) -> &'static str {
        KOKORO_VOICES
            .get(self.voice_idx)
            .map(|(_, label)| *label)
            .unwrap_or("Kokoro · Heart (Warm Female)")
    }

    pub(crate) fn is_busy(&self) -> bool {
        !matches!(self.playback_state(), PlaybackState::Idle)
    }

    /// Start local Kokoro ONNX read-aloud for one or more Scripture verses.
    /// Private notes are never accepted here.
    pub(crate) fn start_verses(&mut self, queue: Vec<(Passage, String)>, ctx: egui::Context) {
        self.stop();
        let Some(rt) = self.runtime.clone() else {
            if let Ok(mut s) = self.state.lock() {
                s.status = self.runtime_note.clone();
            }
            return;
        };
        if queue.is_empty() {
            return;
        }

        let my_gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let generation = Arc::clone(&self.generation);
        let audio_active = Arc::clone(&self.audio_active);
        let state = Arc::clone(&self.state);
        let pause_requested = Arc::clone(&self.pause_requested);
        let child_pid = Arc::clone(&self.child_pid);
        let voice = self.voice_id().to_string();
        let speed = clamp_speed(self.speed);
        if let Ok(mut p) = pause_requested.lock() {
            *p = false;
        }
        if let Ok(mut s) = state.lock() {
            s.playback = PlaybackState::Synthesizing;
            s.active_verse = None;
            s.status = format!("Synthesizing with {}…", self.voice_label());
        }

        std::thread::spawn(move || {
            let temp_dir = std::env::temp_dir().join("bibledesk-kokoro-audio");
            let total = queue.len();
            for (idx, (passage, verse_text)) in queue.into_iter().enumerate() {
                if generation.load(Ordering::SeqCst) != my_gen {
                    break;
                }
                if let Ok(mut s) = state.lock() {
                    s.playback = PlaybackState::Synthesizing;
                    s.status = format!(
                        "Synthesizing {} {}:{} ({}/{})…",
                        passage.book,
                        passage.chapter,
                        passage.verse,
                        idx + 1,
                        total
                    );
                }
                ctx.request_repaint();

                let wav_path = temp_dir.join(format!("bd-kokoro-{my_gen}-{idx}.wav"));
                let synth = synthesize_scripture_wav(
                    &rt,
                    &verse_text,
                    &voice,
                    speed,
                    &wav_path,
                    Some(&child_pid),
                );
                if generation.load(Ordering::SeqCst) != my_gen {
                    let _ = std::fs::remove_file(&wav_path);
                    break;
                }
                let (wav_bytes, duration_ms) = match synth {
                    Ok(meta) => meta,
                    Err(err) => {
                        let _ = std::fs::remove_file(&wav_path);
                        if let Ok(mut s) = state.lock() {
                            s.playback = PlaybackState::Idle;
                            s.active_verse = None;
                            s.status = err;
                        }
                        ctx.request_repaint();
                        return;
                    }
                };

                if let Err(err) = win_audio::open_and_play(&wav_path) {
                    let _ = std::fs::remove_file(&wav_path);
                    if let Ok(mut s) = state.lock() {
                        s.playback = PlaybackState::Idle;
                        s.active_verse = None;
                        s.status = err;
                    }
                    ctx.request_repaint();
                    return;
                }
                audio_active.store(true, Ordering::SeqCst);

                // Active verse highlighting is set ONLY once real WAV playback has started.
                if let Ok(mut s) = state.lock() {
                    s.playback = PlaybackState::Playing;
                    s.active_verse = Some(passage.clone());
                    s.last_wav_bytes = wav_bytes;
                    s.last_duration_ms = duration_ms;
                    s.status = format!(
                        "Reading {} {}:{} ({:.1}s · Kokoro ONNX)",
                        passage.book,
                        passage.chapter,
                        passage.verse,
                        duration_ms as f64 / 1000.0
                    );
                }
                ctx.request_repaint();

                let mut was_paused = false;
                let max_wait = Duration::from_millis(duration_ms.saturating_add(15_000));
                let started = Instant::now();
                loop {
                    if generation.load(Ordering::SeqCst) != my_gen {
                        win_audio::stop_and_close();
                        let _ = std::fs::remove_file(&wav_path);
                        return;
                    }
                    let want_pause = pause_requested.lock().map(|p| *p).unwrap_or(false);
                    if want_pause && !was_paused {
                        win_audio::pause();
                        was_paused = true;
                        if let Ok(mut s) = state.lock() {
                            s.playback = PlaybackState::Paused;
                            s.status = format!("Paused at {} {}:{}", passage.book, passage.chapter, passage.verse);
                        }
                        ctx.request_repaint();
                    } else if !want_pause && was_paused {
                        win_audio::resume();
                        was_paused = false;
                        if let Ok(mut s) = state.lock() {
                            s.playback = PlaybackState::Playing;
                            s.status = format!("Reading {} {}:{} (Kokoro ONNX)", passage.book, passage.chapter, passage.verse);
                        }
                        ctx.request_repaint();
                    }
                    if !was_paused {
                        let m = win_audio::mode();
                        if m.eq_ignore_ascii_case("stopped") || m.is_empty() || started.elapsed() > max_wait {
                            break;
                        }
                    }
                    std::thread::sleep(Duration::from_millis(80));
                }
                win_audio::stop_and_close();
                audio_active.store(false, Ordering::SeqCst);
                let _ = std::fs::remove_file(&wav_path);
            }

            if generation.load(Ordering::SeqCst) == my_gen {
                if let Ok(mut s) = state.lock() {
                    s.playback = PlaybackState::Idle;
                    s.active_verse = None;
                    s.status = "Finished reading.".into();
                }
                ctx.request_repaint();
            }
        });
    }

    pub(crate) fn toggle_pause(&mut self) {
        if let Ok(mut p) = self.pause_requested.lock() {
            *p = !*p;
        }
    }

    pub(crate) fn stop(&mut self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut p) = self.pause_requested.lock() {
            *p = false;
        }
        if self.audio_active.swap(false, Ordering::SeqCst) {
            win_audio::stop_and_close();
        }
        if let Ok(mut slot) = self.child_pid.lock() {
            if let Some(pid) = slot.take() {
                #[cfg(windows)]
                {
                    let mut k = Command::new("taskkill");
                    k.args(["/PID", &pid.to_string(), "/T", "/F"])
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .creation_flags(0x0800_0000);
                    let _ = k.status();
                }
                #[cfg(not(windows))]
                {
                    let _ = pid;
                }
            }
        }
        if let Ok(mut s) = self.state.lock() {
            s.playback = PlaybackState::Idle;
            s.active_verse = None;
            if !s.status.is_empty() {
                s.status = "Stopped.".into();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_kokoro_runtime_fails_closed_without_sapi_fallback() {
        let missing = std::env::temp_dir().join("bibledesk-definitely-missing-kokoro-dir");
        assert!(validate_runtime_dir(&missing).is_none());
        assert_eq!(clamp_speed(f32::NAN), 1.0);
        assert_eq!(clamp_speed(3.5), 2.0);
        assert_eq!(clamp_speed(0.1), 0.5);
        assert_eq!(validate_voice("af_heart"), Some("af_heart"));
        assert_eq!(validate_voice("Microsoft David Desktop"), None);
    }

    #[test]
    fn wav_header_validation_rejects_corrupt_and_parses_real_pcm() {
        assert!(parse_wav_duration_ms(b"not a wav").is_err());
        // Minimal valid 24kHz mono 16-bit PCM WAV (1 second = 48000 bytes)
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36u32 + 48000).to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav.extend_from_slice(&24000u32.to_le_bytes()); // sample rate
        wav.extend_from_slice(&48000u32.to_le_bytes()); // byte rate
        wav.extend_from_slice(&2u16.to_le_bytes()); // block align
        wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&48000u32.to_le_bytes());
        wav.resize(44 + 48000, 0);
        assert_eq!(parse_wav_duration_ms(&wav).unwrap(), 1000);
    }

    #[test]
    fn live_kokoro_onnx_synthesizes_real_scripture_wav_when_installed() {
        let Ok(rt) = discover_runtime() else {
            return;
        };
        let out = std::env::temp_dir().join("bibledesk-kokoro-unit-proof.wav");
        let _ = std::fs::remove_file(&out);
        let (bytes, dur_ms) = synthesize_scripture_wav(
            &rt,
            "In the beginning God created the heavens and the earth.",
            "af_heart",
            1.0,
            &out,
            None,
        )
        .expect("Local Kokoro ONNX must synthesize real WAV for Genesis 1:1");
        let _ = std::fs::remove_file(&out);
        assert!(bytes > 10_000, "Expected non-trivial PCM WAV, got {bytes} bytes");
        assert!(dur_ms > 1000, "Expected >1s spoken duration, got {dur_ms}ms");
    }
}
