//! Local Kokoro ONNX narrator for BibleDesk desktop.
//!
//! Strictly local Kokoro-82M ONNX only (reusing the verified local Kokoro runtime/assets).
//! Never falls back to Windows SAPI / Device Voice masquerading as Kokoro.
//! Never accepts or persists private notes/journal audio — Scripture passages only.

use bibledesk_native_reader::Passage;
use eframe::egui;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[path = "narrator_cache.rs"]
pub(crate) mod narrator_cache;
#[path = "narrator_worker.rs"]
mod worker;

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
    audio_owner: Arc<Mutex<Option<u64>>>,
    state: Arc<Mutex<SharedState>>,
    pause_requested: Arc<Mutex<bool>>,
    worker_child: worker::ChildSlot,
    prefetch: Arc<narrator_cache::PrefetchController>,
}

impl Default for Narrator {
    fn default() -> Self { Self::from_discovery(discover_runtime()) }
}
impl Narrator {
    fn from_discovery(discovery:Result<KokoroRuntime,String>) -> Self {
        let (runtime, runtime_note) = match discovery {
            Ok(rt) => (
                Some(rt),
                "Local Kokoro files found; playback is not verified until used.".into(),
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
            audio_owner: Arc::new(Mutex::new(None)),
            state: Arc::new(Mutex::new(SharedState::default())),
            pause_requested: Arc::new(Mutex::new(false)),
            worker_child: Arc::new(Mutex::new(None)),
            prefetch: Arc::new(narrator_cache::PrefetchController::new()),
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
    let worker = dir.join("kokoro_worker.py");
    if python.is_file() && script.is_file() && model.is_file() && voices.is_file() && verified_worker(&worker) {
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

fn verified_worker(path:&Path)->bool{
    use sha2::{Digest,Sha256};
    let Ok(meta)=std::fs::symlink_metadata(path) else{return false;};
    if !meta.is_file()||meta.file_type().is_symlink()||meta.len()!=3967{return false;}
    let Ok(bytes)=std::fs::read(path)else{return false;};
    bytes.len()==3967&&format!("{:x}",Sha256::digest(&bytes))=="70c5a39d3ec4705a2771bc78aa55e310f68075c89e4f293f84b58555e26b70a7"
}
const RUNTIME_MISSING:&str = "Local Kokoro voice is not installed or its reviewed continuous reader is incomplete. Run the optional BibleDesk voice setup, then refresh here. Reading still works without audio.";
fn runtime_candidates(exe:Option<&Path>,local_app:Option<&Path>)->Vec<PathBuf>{
    let mut paths=Vec::new();
    if let Some(parent)=exe.and_then(Path::parent){paths.push(parent.join("models").join("kokoro"));}
    if let Some(base)=local_app{paths.push(base.join("BibleDesk").join("models").join("kokoro"));}
    paths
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
                "Local Kokoro ONNX runtime incomplete in {}. Expected venv\\Scripts\\python.exe, kokoro_synth.py, kokoro-v1.0.int8.onnx, and voices-v1.0.bin, plus the reviewed kokoro_worker.py.",
                path.display()
            )
        });
    }

    let exe=std::env::current_exe().ok();
    let local_app=std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    for dir in runtime_candidates(exe.as_deref(),local_app.as_deref()) {
        if let Some(rt) = validate_runtime_dir(&dir) {
            return Ok(rt);
        }
    }
    Err(RUNTIME_MISSING.into())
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

    fn alias(id: u64) -> String { format!("bd_kokoro_{id}") }
    pub fn open_and_play(wav_path: &Path, id: u64) -> Result<(), String> {
        let alias = alias(id);
        let path = wav_path.to_string_lossy();
        send(&format!("open \"{path}\" type waveaudio alias {alias}"))
            .map_err(|e| format!("Audio device open failed (MCI {e})"))?;
        let result = send(&format!("set {alias} time format milliseconds"))
            .and_then(|_| send(&format!("play {alias}")));
        if let Err(e) = result {
            stop_and_close(id);
            return Err(format!("Audio playback failed (MCI {e})"));
        }
        Ok(())
    }
    pub fn mode(id: u64) -> Result<String, String> {
        send(&format!("status {} mode", alias(id))).map_err(|e| format!("Audio device status failed (MCI {e})"))
    }
    pub fn pause(id: u64) -> Result<(), String> {
        send(&format!("pause {}",alias(id))).map(|_| ()).map_err(|e| format!("Audio pause failed (MCI {e})"))
    }
    pub fn resume(id: u64) -> Result<(), String> {
        send(&format!("resume {}",alias(id))).map(|_| ()).map_err(|e| format!("Audio resume failed (MCI {e})"))
    }
    pub fn stop_and_close(id: u64) {
        let alias=alias(id);
        let _ = send(&format!("stop {alias}"));
        let _ = send(&format!("close {alias}"));
    }
}

#[cfg(not(windows))]
mod win_audio {
    use std::path::Path;
    pub fn open_and_play(_wav_path: &Path, _id: u64) -> Result<(), String> {
        Err("Local WAV playback is configured for Windows.".into())
    }
    pub fn mode(_id: u64) -> Result<String,String> { Err("Local WAV playback is configured for Windows.".into()) }
    pub fn pause(_id: u64) -> Result<(),String> { Err("Local WAV playback is configured for Windows.".into()) }
    pub fn resume(_id: u64) -> Result<(),String> { Err("Local WAV playback is configured for Windows.".into()) }
    pub fn stop_and_close(_id: u64) {}
}

impl Narrator {
    #[cfg(test)]
    pub(crate) fn unavailable_for_test()->Self{Self::from_discovery(Err(RUNTIME_MISSING.into()))}
    pub(crate) fn available(&self) -> bool {
        self.runtime.is_some()
    }

    pub(crate) fn refresh_runtime(&mut self) {
        if self.is_busy(){return;}
        match discover_runtime(){
            Ok(rt)=>{self.runtime=Some(rt);self.runtime_note="Reviewed local continuous worker found. Playback is not verified until used.".into();}
            Err(e)=>{self.runtime=None;self.runtime_note=e;}
        }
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
    pub(crate) fn start_verses(&mut self, mut queue: Vec<(Passage, String)>, ctx: egui::Context) {
        self.stop();
        let Some(rt) = self.runtime.clone().and_then(|rt|validate_runtime_dir(&rt.dir)) else {
            self.runtime=None;
            self.runtime_note=RUNTIME_MISSING.into();
            if let Ok(mut s) = self.state.lock() { s.status.clear(); }
            return;
        };
        let originally = queue.len();
        queue.retain(|(_, text)| !text.trim().is_empty());
        let omitted = originally - queue.len();
        if queue.is_empty() {
            if let Ok(mut s) = self.state.lock() { s.status="No Scripture text to read at this selection.".into(); }
            return;
        }
        let id = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let generation = Arc::clone(&self.generation);
        let owner = Arc::clone(&self.audio_owner);
        let state = Arc::clone(&self.state);
        let pause_requested = Arc::clone(&self.pause_requested);
        let child_slot = Arc::clone(&self.worker_child);
        let prefetch = Arc::clone(&self.prefetch);
        let voice = self.voice_id().to_string();
        let speed = clamp_speed(self.speed);
        if let Ok(mut s) = state.lock() {
            s.playback = PlaybackState::Synthesizing;
            s.active_verse = None;
            s.status = if queue.len()>1 { "Preparing chapter audio. Local generation can take several minutes. Stop at any time.".into() } else { "Preparing verse audio. Local generation can be slower than reading. Stop at any time.".into() };
        }
        std::thread::spawn(move || {
            let update = |action: &dyn Fn(&mut SharedState)| {
                if let Ok(mut s) = state.lock() {
                    if generation.load(Ordering::SeqCst)==id { action(&mut s); }
                }
                ctx.request_repaint();
            };
            let close_owned = || {
                if let Ok(mut active)=owner.lock() {
                    if *active==Some(id) { win_audio::stop_and_close(id); *active=None; }
                }
            };
            let current = || generation.load(Ordering::SeqCst)==id;
            let result=(|| -> Result<(),String> {
                let cache_root = std::env::var_os("LOCALAPPDATA")
                    .map(PathBuf::from)
                    .unwrap_or_else(std::env::temp_dir)
                    .join("BibleDesk")
                    .join("audio-cache");
                let mut cache = narrator_cache::KokoroLocalCache::new(
                    cache_root,
                    narrator_cache::DEFAULT_MAX_BYTES,
                    narrator_cache::DEFAULT_MAX_ENTRIES,
                )
                .ok();
                let model_file = rt
                    .model
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(narrator_cache::DEFAULT_MODEL_FILE);
                let model_sha = narrator_cache::sha256_file(&rt.model).ok();
                let mut prepared: Vec<Option<(PathBuf, usize, u64, bool)>> = vec![None; queue.len()];
                let mut miss_keys: Vec<Option<narrator_cache::KokoroCacheKey>> = vec![None; queue.len()];
                let mut total_bytes = 0usize;
                let mut cache_hits = 0usize;
                const MAX_CHAPTER_AUDIO: usize = 128 * 1024 * 1024;
                for (idx,(passage,text)) in queue.iter().enumerate() {
                    if !current() { return Err("Narration cancelled.".into()); }
                    let key_opt = model_sha.as_deref().and_then(|sha| {
                        narrator_cache::KokoroCacheKey::from_text(
                            text,
                            &passage.edition,
                            &passage.book,
                            u32::from(passage.chapter),
                            u32::from(passage.verse),
                            model_file,
                            sha,
                            &voice,
                            narrator_cache::DEFAULT_QUANTIZATION,
                            "lang=en-us",
                            f64::from(speed),
                            narrator_cache::DEFAULT_SAMPLE_RATE_HZ,
                        )
                        .ok()
                    });
                    if let (Some(c), Some(key)) = (cache.as_mut(), key_opt.as_ref()) {
                        if let Some(entry) = c.get_verified(key) {
                            total_bytes = total_bytes.checked_add(entry.meta.audio_bytes).ok_or("Prepared chapter audio is too large.")?;
                            if total_bytes > MAX_CHAPTER_AUDIO { return Err("Chapter audio exceeds the 128 MiB temporary limit. Try a shorter selection.".into()); }
                            cache_hits += 1;
                            prepared[idx] = Some((entry.wav_path, entry.meta.audio_bytes, entry.meta.duration_ms, true));
                            continue;
                        }
                    }
                    miss_keys[idx] = key_opt;
                }
                let need_worker_indices: Vec<usize> = prepared
                    .iter()
                    .enumerate()
                    .filter_map(|(i, item)| item.is_none().then_some(i))
                    .collect();
                let mut worker = if need_worker_indices.is_empty() {
                    None
                } else {
                    Some(worker::Worker::start(&rt,&voice,speed,id,need_worker_indices.len(),Arc::clone(&child_slot),Arc::clone(&generation))?)
                };
                let playback_result=(|| -> Result<(),String> {
                // CPU synthesis is slower than real time. Exact cache hits skip the worker
                // completely; only missing/evicted verses are synthesized and persisted.
                if let Some(worker) = worker.as_mut() {
                    for (worker_idx, &queue_idx) in need_worker_indices.iter().enumerate() {
                        if !current() { return Err("Narration cancelled.".into()); }
                        let (passage, text) = &queue[queue_idx];
                        let prefetch_tok = if worker_idx > 0 {
                            prefetch.begin_prefetch(worker_idx as u32 - 1, worker_idx as u32).ok()
                        } else {
                            None
                        };
                        if let Some(tok) = prefetch_tok.as_ref() {
                            if !prefetch.is_token_current(tok) { return Err("Narration cancelled.".into()); }
                        }
                        update(&|s| {
                            s.playback=PlaybackState::Synthesizing; s.active_verse=None;
                            s.status=format!("Preparing {} {}:{} ({}/{}). Playback starts after preparation; Stop cancels.",passage.book,passage.chapter,passage.verse,queue_idx+1,queue.len());
                        });
                        worker.submit(worker_idx, text)?;
                        let (worker_wav, wav_bytes, duration_ms) = worker.receive(worker_idx)?;
                        let mut chosen = (worker_wav.clone(), wav_bytes, duration_ms, false);
                        if let (Some(c), Some(key)) = (cache.as_mut(), miss_keys[queue_idx].as_ref()) {
                            if let Ok(bytes) = std::fs::read(&worker_wav) {
                                if let Ok(entry) = c.put_atomic(key, &bytes, narrator_cache::TimingSource::None, Vec::new()) {
                                    worker.remove_played(&worker_wav);
                                    chosen = (entry.wav_path, entry.meta.audio_bytes, entry.meta.duration_ms, true);
                                }
                            }
                        }
                        total_bytes=total_bytes.checked_add(chosen.1).ok_or("Prepared chapter audio is too large.")?;
                        if total_bytes>MAX_CHAPTER_AUDIO { return Err("Chapter audio exceeds the 128 MiB temporary limit. Try a shorter selection.".into()); }
                        prepared[queue_idx] = Some(chosen);
                    }
                }
                // No active verse highlight until the audio device actually starts.
                for ((passage,_), audio_opt) in queue.iter().zip(prepared) {
                    let Some((wav_path,wav_bytes,duration_ms,is_cached)) = audio_opt else {
                        return Err("Prepared narration audio missing.".into());
                    };
                    if !current() { return Err("Narration cancelled.".into()); }
                    {
                        let mut active=owner.lock().map_err(|_| "Cannot own audio playback.".to_string())?;
                        if !current() { return Err("Narration cancelled.".into()); }
                        if active.is_some() { return Err("Previous audio has not stopped.".into()); }
                        win_audio::open_and_play(&wav_path,id)?;
                        *active=Some(id);
                    }
                    let origin = if is_cached && cache_hits == queue.len() { "cached Kokoro" } else if is_cached { "local Kokoro · cached" } else { "local Kokoro" };
                    update(&|s| {
                        s.playback=PlaybackState::Playing; s.active_verse=Some(passage.clone());
                        s.last_wav_bytes=wav_bytes; s.last_duration_ms=duration_ms;
                        s.status=format!("Reading {} {}:{} ({:.1}s, {origin})",passage.book,passage.chapter,passage.verse,duration_ms as f64/1000.0);
                    });
                    let max_wait=Duration::from_millis(duration_ms.saturating_add(15_000));
                    let mut played=Duration::ZERO;
                    let mut last=Instant::now();
                    let mut paused=false;
                    loop {
                        if !current() { return Err("Narration cancelled.".into()); }
                        let want_pause=pause_requested.lock().map(|p| *p).unwrap_or(false);
                        {
                            let active=owner.lock().map_err(|_| "Cannot own audio playback.".to_string())?;
                            if !current() || *active!=Some(id) { return Err("Narration cancelled.".into()); }
                            let now=Instant::now();
                            if !paused { played=played.saturating_add(now.duration_since(last)); }
                            last=now;
                            if want_pause && !paused {
                                win_audio::pause(id)?; paused=true;
                                update(&|s| { s.playback=PlaybackState::Paused; s.status=format!("Paused at {} {}:{}",passage.book,passage.chapter,passage.verse); });
                            } else if !want_pause && paused {
                                win_audio::resume(id)?; paused=false;
                                update(&|s| { s.playback=PlaybackState::Playing; s.status=format!("Reading {} {}:{} ({origin})",passage.book,passage.chapter,passage.verse); });
                            }
                            if !paused {
                                let mode=win_audio::mode(id)?;
                                if mode.eq_ignore_ascii_case("stopped") { break; }
                                if !mode.eq_ignore_ascii_case("playing") { return Err("Audio device did not report playback.".into()); }
                                if played>max_wait { return Err("Local audio playback timed out.".into()); }
                            }
                        }
                        std::thread::sleep(Duration::from_millis(80));
                    }
                    close_owned();
                    if !is_cached {
                        if let Some(worker) = worker.as_ref() {
                            worker.remove_played(&wav_path);
                        }
                    }
                }
                Ok(())
                })();
                // Close the owned audio before the worker's temporary directory is removed.
                close_owned();
                playback_result
            })();
            close_owned();
            update(&|s| {
                s.playback=PlaybackState::Idle; s.active_verse=None;
                s.status=match &result {
                    Ok(()) if omitted>0 => format!("Finished reading. {omitted} empty source verse(s) skipped."),
                    Ok(()) => "Finished reading.".into(),
                    Err(e) => e.clone(),
                };
            });
        });
    }

    pub(crate) fn toggle_pause(&mut self) {
        if let Ok(mut p) = self.pause_requested.lock() {
            *p = !*p;
        }
    }

    pub(crate) fn stop(&mut self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.prefetch.cancel();
        if let Ok(mut p)=self.pause_requested.lock() { *p=false; }
        if let Ok(mut active)=self.audio_owner.lock() {
            if let Some(id)=active.take() { win_audio::stop_and_close(id); }
        }
        worker::kill_owned(&self.worker_child,None);
        if let Ok(mut s)=self.state.lock() {
            s.playback=PlaybackState::Idle; s.active_verse=None;
            if !s.status.is_empty() { s.status="Stopped.".into(); }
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
    fn runtime_candidates_are_bibledesk_owned_and_missing_stays_idle(){
        let base=std::env::temp_dir().join("bd-test-local-data");
        let exe=base.join("program").join("BibleDesk.exe");
        assert_eq!(runtime_candidates(Some(&exe),Some(&base)),vec![
            base.join("program").join("models").join("kokoro"),
            base.join("BibleDesk").join("models").join("kokoro")]);
        assert!(!RUNTIME_MISSING.contains("PageMaster"));
        let mut r=Narrator::unavailable_for_test();
        assert!(!r.available());
        r.start_verses(vec![(Passage::new("Genesis",1,1,"ASV").unwrap(),"Synthetic QA passage".into())],egui::Context::default());
        assert!(!r.available());
        assert_eq!(r.playback_state(),PlaybackState::Idle);
        assert!(r.active_verse().is_none() && r.status_text().is_empty());
    }

    #[test]
    fn rejects_missing_or_tampered_continuous_worker_without_launch(){
        let root=std::env::temp_dir().join(format!("bd-worker-held-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(root.join("venv/Scripts")).unwrap();
        for path in ["venv/Scripts/python.exe","kokoro_synth.py","kokoro-v1.0.int8.onnx","voices-v1.0.bin"]{std::fs::write(root.join(path),b"synthetic, never execute").unwrap();}
        assert!(validate_runtime_dir(&root).is_none());
        std::fs::write(root.join("kokoro_worker.py"),vec![0u8;3967]).unwrap();
        assert!(validate_runtime_dir(&root).is_none());
        std::fs::remove_dir_all(root).unwrap();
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
