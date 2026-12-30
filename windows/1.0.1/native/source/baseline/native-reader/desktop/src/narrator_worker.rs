//! One private Kokoro child per listening generation. No network or service.
use super::narrator_cache::validate_pcm16_24khz_wav;
use super::KokoroRuntime;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{atomic::{AtomicU64, Ordering}, mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
#[cfg(windows)]
use std::os::windows::process::CommandExt;

pub(super) type ChildSlot = Arc<Mutex<Option<(u64, Child)>>>;
const MAX_JOBS: usize = 256;
const MAX_TEXT: usize = 32_768;
const MAX_WAV: u64 = 28_800_044;
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(120);

pub(super) fn kill_owned(slot: &ChildSlot, generation: Option<u64>) {
    if let Ok(mut guard) = slot.lock() {
        if guard.as_ref().map(|(g, _)| generation.is_none() || Some(*g) == generation).unwrap_or(false) {
            if let Some((_, mut child)) = guard.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

struct WorkDir { path: PathBuf, jobs: usize }
impl WorkDir {
    fn new(generation: u64, jobs: usize) -> Result<Self, String> {
        if jobs == 0 || jobs > MAX_JOBS { return Err("Too many verses in one listening request.".into()); }
        let parent = std::env::temp_dir().join("bibledesk-kokoro-audio");
        fs::create_dir_all(&parent).map_err(|_| "Cannot prepare local audio folder.".to_string())?;
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_| "Cannot identify local audio folder.".to_string())?.as_nanos();
        let path = parent.join(format!("bd-worker-{}-{generation}-{stamp}", std::process::id()));
        fs::create_dir(&path).map_err(|_| "Cannot create a private audio folder.".to_string())?;
        Ok(Self { path, jobs })
    }
    fn input(&self, idx: usize) -> PathBuf { self.path.join(format!("verse-{idx}.txt")) }
    fn output(&self, idx: usize) -> PathBuf { self.path.join(format!("verse-{idx}.wav")) }
    fn partial(&self, idx: usize) -> PathBuf { self.path.join(format!("verse-{idx}.part")) }
}
impl Drop for WorkDir {
    fn drop(&mut self) {
        for idx in 0..self.jobs {
            for f in [self.input(idx), self.output(idx), self.partial(idx)] { let _ = fs::remove_file(f); }
        }
        let _ = fs::remove_dir(&self.path);
    }
}
fn response_line(reader: &mut impl Read) -> Result<Option<String>, String> {
    let mut line = Vec::new();
    loop {
        let mut byte = [0];
        match reader.read(&mut byte) {
            Ok(0) if line.is_empty() => return Ok(None),
            Ok(0) => return Err("Incomplete local narration response.".into()),
            Ok(_) if byte[0] == b'\n' => break,
            Ok(_) if line.len() < 48 && (byte[0].is_ascii_graphic() || byte[0] == b' ') => line.push(byte[0]),
            Ok(_) => return Err("Invalid local narration response.".into()),
            Err(_) => return Err("Cannot read local narration response.".into()),
        }
    }
    String::from_utf8(line).map(Some).map_err(|_| "Invalid local narration response.".into())
}
fn response_matches(line: &str, index: Option<usize>) -> bool {
    match index { None => line == "READY 1", Some(i) => line == format!("OK {i}") }
}

pub(super) struct Worker {
    id: u64,
    slot: ChildSlot,
    generation: Arc<AtomicU64>,
    input: Option<ChildStdin>,
    responses: mpsc::Receiver<Result<String, String>>,
    reader: Option<JoinHandle<()>>,
    dir: WorkDir,
    next: usize,
    pending: Option<usize>,
}
impl Worker {
    pub(super) fn start(rt: &KokoroRuntime, voice: &str, speed: f32, id: u64, count: usize,
        slot: ChildSlot, generation: Arc<AtomicU64>) -> Result<Self, String> {
        let dir = WorkDir::new(id, count)?;
        let script = rt.dir.join("kokoro_worker.py");
        if !script.is_file() { return Err("The local Kokoro continuous-reader component is missing. Update the private runtime before reading.".into()); }
        let mut cmd = Command::new(&rt.python);
        cmd.args(["-I","-B"]).arg(script)
            .env("PAGEMASTER_KOKORO_MODEL", &rt.model).env("PAGEMASTER_KOKORO_VOICES", &rt.voices)
            .env("PAGEMASTER_TTS_VOICE", voice).env("PAGEMASTER_TTS_SPEED", format!("{speed:.2}"))
            .env("BIBLEDESK_KOKORO_JOB_DIR", &dir.path).env("BIBLEDESK_KOKORO_JOBS", count.to_string())
            .env("ONNX_PROVIDER", "CPUExecutionProvider")
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000);
        let (input, stdout) = {
            let mut guard = slot.lock().map_err(|_| "Cannot own local narration process.".to_string())?;
            if generation.load(Ordering::SeqCst) != id || guard.is_some() { return Err("Narration cancelled.".into()); }
            let mut child = cmd.spawn().map_err(|_| "Cannot start local Kokoro worker.".to_string())?;
            let input = child.stdin.take();
            let stdout = child.stdout.take();
            match (input, stdout) {
                (Some(i), Some(o)) => { *guard = Some((id, child)); (i,o) }
                _ => { let _ = child.kill(); let _ = child.wait(); return Err("Cannot connect local Kokoro worker.".into()); }
            }
        };
        let (sender, responses) = mpsc::sync_channel(2);
        let reader = std::thread::spawn(move || {
            let mut stdout = std::io::BufReader::new(stdout);
            loop {
                match response_line(&mut stdout) {
                    Ok(Some(s)) => { if sender.send(Ok(s)).is_err() { break; } }
                    Ok(None) => break,
                    Err(e) => { let _ = sender.send(Err(e)); break; }
                }
            }
        });
        let mut worker = Self { id, slot, generation, input: Some(input), responses, reader: Some(reader), dir, next: 0, pending: None };
        worker.expect(None)?;
        Ok(worker)
    }
    fn expect(&mut self, index: Option<usize>) -> Result<(), String> {
        let started = Instant::now();
        loop {
            if self.generation.load(Ordering::SeqCst) != self.id { return Err("Narration cancelled.".into()); }
            if started.elapsed() >= RESPONSE_TIMEOUT { return Err("Local Kokoro did not respond in time.".into()); }
            match self.responses.recv_timeout(Duration::from_millis(100)) {
                Ok(Ok(line)) if response_matches(&line,index) => return Ok(()),
                Ok(Ok(_)) | Ok(Err(_)) => return Err("Local Kokoro rejected the narration request.".into()),
                Err(mpsc::RecvTimeoutError::Timeout) => (),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err("Local Kokoro exited before the audio was ready.".into()),
            }
        }
    }
    pub(super) fn submit(&mut self, idx: usize, text: &str) -> Result<(), String> {
        if self.pending.is_some() || idx != self.next || idx >= self.dir.jobs || text.trim().is_empty() || text.len() > MAX_TEXT || self.generation.load(Ordering::SeqCst) != self.id {
            return Err("Invalid or cancelled local narration request.".into());
        }
        let mut f = OpenOptions::new().write(true).create_new(true).open(self.dir.input(idx)).map_err(|_| "Cannot prepare Scripture audio.".to_string())?;
        f.write_all(text.trim().as_bytes()).map_err(|_| "Cannot prepare Scripture audio.".to_string())?;
        drop(f);
        let input = self.input.as_mut().ok_or("Local Kokoro worker is closed.")?;
        writeln!(input, "{idx}").and_then(|_| input.flush()).map_err(|_| "Cannot submit local audio job.".to_string())?;
        self.pending = Some(idx);
        self.next += 1;
        Ok(())
    }
    pub(super) fn receive(&mut self, idx: usize) -> Result<(PathBuf, usize,u64), String> {
        if self.pending != Some(idx) { return Err("Out-of-order local audio request.".into()); }
        self.expect(Some(idx))?;
        self.pending = None;
        let _ = fs::remove_file(self.dir.input(idx));
        let path = self.dir.output(idx);
        let meta = fs::symlink_metadata(&path).map_err(|_| "Local Kokoro audio is missing.".to_string())?;
        if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > MAX_WAV || meta.len()<44 { return Err("Invalid local Kokoro audio file.".into()); }
        let mut f = fs::File::open(&path).map_err(|_| "Cannot read local Kokoro audio.".to_string())?;
        let mut bytes = Vec::new();
        Read::by_ref(&mut f).take(MAX_WAV+1).read_to_end(&mut bytes).map_err(|_| "Cannot read local Kokoro audio.".to_string())?;
        if bytes.len() as u64 != meta.len() { return Err("Invalid local Kokoro audio length.".into()); }
        // Reuse canonical 44-byte mono 24 kHz PCM16 validator from narrator_cache.
        let wav_info = validate_pcm16_24khz_wav(&bytes)
            .map_err(|_| "Invalid local Kokoro PCM header.".to_string())?;
        Ok((path, bytes.len(), wav_info.duration_ms))
    }
    pub(super) fn remove_played(&self, path: &Path) { if path.parent()==Some(self.dir.path.as_path()) { let _=fs::remove_file(path); } }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.input.take();
        kill_owned(&self.slot, Some(self.id));
        // Reader sends at most two lines; disconnect the receiver before joining.
        let (_, dead) = mpsc::channel();
        drop(std::mem::replace(&mut self.responses,dead));
        if let Some(reader) = self.reader.take() { let _ = reader.join(); }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn worker_directory_only_cleans_its_own_jobs() {
        let first=WorkDir::new(41,2).unwrap();
        let second=WorkDir::new(42,1).unwrap();
        let first_dir=first.path.clone();
        let second_file=second.input(0);
        fs::write(first.input(0), b"fictional").unwrap();
        fs::write(first.output(0), b"fictional").unwrap();
        fs::write(first.partial(1), b"fictional").unwrap();
        fs::write(&second_file, b"other_generation").unwrap();
        drop(first);
        assert!(!first_dir.exists());
        assert_eq!(fs::read(second_file).unwrap(), b"other_generation");
        drop(second);
        assert!(WorkDir::new(43,257).is_err());
    }
    #[test]
    fn worker_protocol_is_bounded_and_exact() {
        assert_eq!(response_line(&mut &b"READY 1\n"[..]).unwrap(),Some("READY 1".into()));
        assert!(response_matches("READY 1",None));
        assert!(!response_matches("READY 1",Some(0)));
        assert!(response_matches("OK 7",Some(7)));
        assert!(!response_matches("OK 07",Some(7)));
        assert!(!response_matches("OK 7 extra",Some(7)));
        assert!(response_line(&mut &b"OK 1"[..]).is_err());
        assert!(response_line(&mut &b"OK\x00 1\n"[..]).is_err());
        let too_long = [b'a';49];
        assert!(response_line(&mut &too_long[..]).is_err());
    }
}

