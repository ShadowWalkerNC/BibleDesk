//! Persistent, verified, atomic, LRU-bounded local audio cache for BibleDesk Kokoro narration.
//!
//! Reuses the canonical `bibledesk.kokoro-cache-key.v1` schema and golden digest verified
//! across Python, Rust, and Node 24. Dependencies: `serde`, `serde_json`, `sha2` only.
//! Zero `unsafe`, zero `std::env::var`, zero autoplay, zero fake word timings.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub const CACHE_KEY_SCHEMA: &str = "bibledesk.kokoro-cache-key.v1";
pub const CACHE_META_SCHEMA: &str = "bibledesk.kokoro-cache-meta.v1";

pub const DEFAULT_MODEL_FILE: &str = "kokoro-v1.0.int8.onnx";
pub const DEFAULT_MODEL_SHA256: &str =
    "ae315a79b623f244700e4afb9246c46a26066782e049ba174bf3ba433970ee9c";
#[allow(dead_code)]
pub const DEFAULT_VOICES_FILE: &str = "voices-v1.0.bin";
#[allow(dead_code)]
pub const DEFAULT_VOICES_SHA256: &str =
    "bca610b8308e8d99f32e6fe4197e7ec01679264efed0cac9140fe9c29f1fbf7d";
pub const DEFAULT_QUANTIZATION: &str = "int8";
pub const DEFAULT_SAMPLE_RATE_HZ: u32 = 24_000;

/// Default bounded cache size (256 MiB / 512 entries) for local Scripture narration.
pub const DEFAULT_MAX_BYTES: u64 = 256 * 1024 * 1024;
pub const DEFAULT_MAX_ENTRIES: usize = 512;

pub const WAV_HEADER_BYTES: usize = 44;
pub const WAV_SAMPLE_RATE_HZ: u32 = 24_000;
pub const WAV_CHANNELS: u16 = 1;
pub const WAV_BITS_PER_SAMPLE: u16 = 16;
pub const WAV_BLOCK_ALIGN: u16 = 2;
pub const WAV_BYTE_RATE: u32 = 48_000;
pub const MAX_WAV_BYTES: usize = 28_800_044;

/// Shared golden SHA-256 verified across Python, Rust, and Node 24.
#[allow(dead_code)]
pub const GOLDEN_CACHE_KEY_SHA256: &str =
    "2944cb80b6945cdc525ed2a58e64e8d255dd64412883b78feddc755731ed6fa9";

static PART_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheError {
    InvalidInput(String),
    InvalidWav(String),
    InvalidTiming(String),
    #[allow(dead_code)]
    PolicyDenied(String),
    Io(String),
}

impl fmt::Display for CacheError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CacheError::InvalidInput(msg) => write!(f, "invalid input: {msg}"),
            CacheError::InvalidWav(msg) => write!(f, "invalid wav: {msg}"),
            CacheError::InvalidTiming(msg) => write!(f, "invalid timing: {msg}"),
            CacheError::PolicyDenied(msg) => write!(f, "policy denied: {msg}"),
            CacheError::Io(msg) => write!(f, "io error: {msg}"),
        }
    }
}

impl std::error::Error for CacheError {}

fn digest_to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest_to_hex(&digest)
}

/// Stream-hash an ordinary local file without loading it completely into memory.
pub fn sha256_file(path: &Path) -> Result<String, CacheError> {
    let meta = fs::symlink_metadata(path).map_err(|e| CacheError::Io(e.to_string()))?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err(CacheError::InvalidInput(
            "expected ordinary local file".to_string(),
        ));
    }
    let mut file = File::open(path).map_err(|e| CacheError::Io(e.to_string()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65_536];
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buf[..n]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(CacheError::Io(e.to_string())),
        }
    }
    Ok(digest_to_hex(&hasher.finalize()))
}

fn validate_sha256_hex(value: &str, label: &str) -> Result<String, CacheError> {
    let trimmed = value.trim();
    if trimmed.len() != 64
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(CacheError::InvalidInput(format!(
            "{label} must be lowercase 64-char hex SHA-256"
        )));
    }
    Ok(trimmed.to_string())
}

pub fn compute_text_sha256(text: &str) -> Result<String, CacheError> {
    let stripped = text.trim();
    if stripped.is_empty() {
        return Err(CacheError::InvalidInput(
            "text must not be empty after stripping whitespace".to_string(),
        ));
    }
    Ok(sha256_hex(stripped.as_bytes()))
}

pub fn format_speed(speed: f64) -> Result<String, CacheError> {
    if !speed.is_finite() || !(0.5..=2.0).contains(&speed) {
        return Err(CacheError::InvalidInput(
            "speed must be finite and within [0.50, 2.00]".to_string(),
        ));
    }
    Ok(format!("{speed:.2}"))
}

pub fn normalize_settings(settings: &str) -> Result<String, CacheError> {
    let raw = settings.trim();
    if raw.is_empty() || raw == "default" {
        return Ok("default".to_string());
    }
    let mut pairs: BTreeMap<String, String> = BTreeMap::new();
    for part in raw.split(',') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        let Some((k, v)) = p.split_once('=') else {
            return Err(CacheError::InvalidInput(format!(
                "settings entry missing '=': {p}"
            )));
        };
        let ks = k.trim();
        let vs = v.trim();
        if ks.is_empty() {
            return Err(CacheError::InvalidInput(
                "settings key must not be empty".to_string(),
            ));
        }
        if pairs.insert(ks.to_string(), vs.to_string()).is_some() {
            return Err(CacheError::InvalidInput(format!(
                "duplicate settings key: {ks}"
            )));
        }
    }
    if pairs.is_empty() {
        return Ok("default".to_string());
    }
    let joined = pairs
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(",");
    Ok(joined)
}

/// Escapes a string identically to Python `json.dumps(..., ensure_ascii=True)`.
fn push_json_ascii_string(out: &mut String, s: &str) {
    use std::fmt::Write as _;
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c if c.is_ascii() => out.push(c),
            c => {
                let mut utf16 = [0u16; 2];
                for unit in c.encode_utf16(&mut utf16) {
                    let _ = write!(out, "\\u{unit:04x}");
                }
            }
        }
    }
    out.push('"');
}

/// Canonical cache key (`bibledesk.kokoro-cache-key.v1`) matching Python/Node byte-exact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KokoroCacheKey {
    pub schema: String,
    pub text_sha256: String,
    pub edition: String,
    pub book: String,
    pub chapter: u32,
    pub page: u32,
    pub model_file: String,
    pub model_sha256: String,
    pub voice: String,
    pub quantization: String,
    pub settings: String,
    pub speed: String,
    pub sample_rate_hz: u32,
}

impl KokoroCacheKey {
    #[allow(clippy::too_many_arguments)]
    pub fn from_text(
        text: &str,
        edition: &str,
        book: &str,
        chapter: u32,
        page: u32,
        model_file: &str,
        model_sha256: &str,
        voice: &str,
        quantization: &str,
        settings: &str,
        speed: f64,
        sample_rate_hz: u32,
    ) -> Result<Self, CacheError> {
        let edition = edition.trim();
        let book = book.trim();
        let model_file = model_file.trim();
        let voice = voice.trim();
        let quantization = quantization.trim();
        if edition.is_empty()
            || book.is_empty()
            || model_file.is_empty()
            || voice.is_empty()
            || quantization.is_empty()
        {
            return Err(CacheError::InvalidInput(
                "string key fields must not be empty".to_string(),
            ));
        }
        if sample_rate_hz == 0 {
            return Err(CacheError::InvalidInput(
                "sampleRateHz must be positive".to_string(),
            ));
        }
        Ok(Self {
            schema: CACHE_KEY_SCHEMA.to_string(),
            text_sha256: compute_text_sha256(text)?,
            edition: edition.to_string(),
            book: book.to_string(),
            chapter,
            page,
            model_file: model_file.to_string(),
            model_sha256: validate_sha256_hex(model_sha256, "modelSha256")?,
            voice: voice.to_string(),
            quantization: quantization.to_string(),
            settings: normalize_settings(settings)?,
            speed: format_speed(speed)?,
            sample_rate_hz,
        })
    }

    #[cfg(test)]
    pub fn golden() -> Self {
        Self::from_text(
            "In the beginning was the Word.",
            "WEB",
            "John",
            1,
            1,
            DEFAULT_MODEL_FILE,
            DEFAULT_MODEL_SHA256,
            "af_heart",
            DEFAULT_QUANTIZATION,
            "lang=en-us",
            1.0,
            DEFAULT_SAMPLE_RATE_HZ,
        )
        .expect("golden cache key must be valid")
    }

    /// Compact ASCII-escaped JSON with exact fixed field order matching Python/Node.
    pub fn canonical_json(&self) -> String {
        use std::fmt::Write as _;
        let mut out = String::with_capacity(384);
        out.push_str("{\"schema\":");
        push_json_ascii_string(&mut out, &self.schema);
        out.push_str(",\"textSha256\":");
        push_json_ascii_string(&mut out, &self.text_sha256);
        out.push_str(",\"edition\":");
        push_json_ascii_string(&mut out, &self.edition);
        out.push_str(",\"book\":");
        push_json_ascii_string(&mut out, &self.book);
        let _ = write!(
            out,
            ",\"chapter\":{},\"page\":{},\"modelFile\":",
            self.chapter, self.page
        );
        push_json_ascii_string(&mut out, &self.model_file);
        out.push_str(",\"modelSha256\":");
        push_json_ascii_string(&mut out, &self.model_sha256);
        out.push_str(",\"voice\":");
        push_json_ascii_string(&mut out, &self.voice);
        out.push_str(",\"quantization\":");
        push_json_ascii_string(&mut out, &self.quantization);
        out.push_str(",\"settings\":");
        push_json_ascii_string(&mut out, &self.settings);
        out.push_str(",\"speed\":");
        push_json_ascii_string(&mut out, &self.speed);
        let _ = write!(out, ",\"sampleRateHz\":{}}}", self.sample_rate_hz);
        out
    }

    pub fn cache_key_sha256(&self) -> String {
        sha256_hex(self.canonical_json().as_bytes())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimingSource {
    #[allow(dead_code)]
    WorkerMeasured,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordTiming {
    pub word: String,
    pub start_ms: u64,
    pub end_ms: u64,
}

pub fn validate_word_timings(
    timing_source: TimingSource,
    word_timings: &[WordTiming],
    duration_ms: u64,
) -> Result<(), CacheError> {
    if timing_source != TimingSource::WorkerMeasured {
        if !word_timings.is_empty() {
            return Err(CacheError::InvalidTiming(
                "wordTimings forbidden when timingSource != worker_measured".to_string(),
            ));
        }
        return Ok(());
    }
    let mut prev_end = 0u64;
    for (idx, wt) in word_timings.iter().enumerate() {
        if wt.word.trim().is_empty() {
            return Err(CacheError::InvalidTiming(format!(
                "wordTimings[{idx}].word must be non-empty"
            )));
        }
        if wt.end_ms < wt.start_ms {
            return Err(CacheError::InvalidTiming(format!(
                "wordTimings[{idx}] endMs < startMs"
            )));
        }
        if wt.start_ms < prev_end {
            return Err(CacheError::InvalidTiming(format!(
                "wordTimings[{idx}] not monotonic"
            )));
        }
        if wt.end_ms > duration_ms {
            return Err(CacheError::InvalidTiming(format!(
                "wordTimings[{idx}] endMs exceeds durationMs"
            )));
        }
        prev_end = wt.end_ms;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WavInfo {
    #[allow(dead_code)]
    pub data_bytes: u32,
    #[allow(dead_code)]
    pub sample_count: u32,
    pub duration_ms: u64,
}

fn read_u16_le(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn read_u32_le(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

/// Canonical 44-byte mono 24 kHz PCM16 RIFF/WAVE validator matching `narrator_worker.rs`.
pub fn validate_pcm16_24khz_wav(data: &[u8]) -> Result<WavInfo, CacheError> {
    if data.len() < WAV_HEADER_BYTES {
        return Err(CacheError::InvalidWav(
            "WAV shorter than 44-byte canonical header".to_string(),
        ));
    }
    if data.len() > MAX_WAV_BYTES {
        return Err(CacheError::InvalidWav(
            "WAV exceeds maximum 28,800,044 bytes".to_string(),
        ));
    }
    if &data[0..4] != b"RIFF" {
        return Err(CacheError::InvalidWav("missing RIFF signature".to_string()));
    }
    let riff_size = read_u32_le(data, 4);
    if &data[8..12] != b"WAVE" {
        return Err(CacheError::InvalidWav("missing WAVE signature".to_string()));
    }
    if &data[12..16] != b"fmt " {
        return Err(CacheError::InvalidWav("missing fmt  chunk".to_string()));
    }
    let fmt_len = read_u32_le(data, 16);
    let audio_fmt = read_u16_le(data, 20);
    let channels = read_u16_le(data, 22);
    let sample_rate = read_u32_le(data, 24);
    let byte_rate = read_u32_le(data, 28);
    let block_align = read_u16_le(data, 32);
    let bits_per_sample = read_u16_le(data, 34);
    if fmt_len != 16
        || audio_fmt != 1
        || channels != WAV_CHANNELS
        || sample_rate != WAV_SAMPLE_RATE_HZ
        || byte_rate != WAV_BYTE_RATE
        || block_align != WAV_BLOCK_ALIGN
        || bits_per_sample != WAV_BITS_PER_SAMPLE
    {
        return Err(CacheError::InvalidWav(
            "WAV header does not match mono 24 kHz PCM16 contract".to_string(),
        ));
    }
    if &data[36..40] != b"data" {
        return Err(CacheError::InvalidWav(
            "missing data chunk at offset 36".to_string(),
        ));
    }
    let data_size = read_u32_le(data, 40);
    if data_size == 0 || data_size % 2 != 0 {
        return Err(CacheError::InvalidWav(
            "data chunk must be non-empty and even".to_string(),
        ));
    }
    if data.len() != WAV_HEADER_BYTES + data_size as usize {
        return Err(CacheError::InvalidWav(
            "total byte length does not match data chunk size".to_string(),
        ));
    }
    if riff_size != 36u32.saturating_add(data_size) {
        return Err(CacheError::InvalidWav(
            "RIFF chunk size does not equal 36 + data_size".to_string(),
        ));
    }
    let sample_count = data_size / 2;
    let duration_ms = (sample_count as u64 * 1000) / WAV_SAMPLE_RATE_HZ as u64;
    Ok(WavInfo {
        data_bytes: data_size,
        sample_count,
        duration_ms,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheMeta {
    pub schema: String,
    pub cache_key: String,
    pub key_spec: KokoroCacheKey,
    pub audio_sha256: String,
    pub audio_bytes: usize,
    pub duration_ms: u64,
    pub timing_source: TimingSource,
    pub word_timings: Vec<WordTiming>,
    pub created_at_ns: u128,
    pub last_access_ns: u128,
}

#[derive(Debug, Clone)]
pub struct CacheEntry {
    #[allow(dead_code)]
    pub cache_key: String,
    pub wav_path: PathBuf,
    #[allow(dead_code)]
    pub wav_bytes: Vec<u8>,
    pub meta: CacheMeta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub struct ColdVsHitTiming {
    pub cold_ns: u128,
    pub hit_ns: u128,
    pub synthesis_calls_cold: u64,
    pub synthesis_calls_hit: u64,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum CacheOutcome {
    Hit { entry: CacheEntry, elapsed_ns: u128 },
    MissSynthesized { entry: CacheEntry, elapsed_ns: u128 },
}

fn now_ns() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

fn write_atomic_fsync(target: &Path, payload: &[u8]) -> Result<(), CacheError> {
    if let Ok(meta) = fs::symlink_metadata(target) {
        if meta.file_type().is_symlink() {
            return Err(CacheError::InvalidInput(
                "refusing to overwrite symlink".to_string(),
            ));
        }
    }
    let file_name = target
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| CacheError::InvalidInput("invalid target filename".to_string()))?;
    let seq = PART_SEQ.fetch_add(1, Ordering::Relaxed);
    let part_path = target.with_file_name(format!("{file_name}.{}.{seq}.part", std::process::id()));
    if let Ok(meta) = fs::symlink_metadata(&part_path) {
        if meta.file_type().is_symlink() {
            let _ = fs::remove_file(&part_path);
        }
    }
    let write_res = (|| -> Result<(), CacheError> {
        let mut file = File::create(&part_path).map_err(|e| CacheError::Io(e.to_string()))?;
        file.write_all(payload)
            .map_err(|e| CacheError::Io(e.to_string()))?;
        file.flush().map_err(|e| CacheError::Io(e.to_string()))?;
        file.sync_all().map_err(|e| CacheError::Io(e.to_string()))?;
        drop(file);
        fs::rename(&part_path, target).map_err(|e| CacheError::Io(e.to_string()))
    })();
    if write_res.is_err() {
        let _ = fs::remove_file(&part_path);
    }
    write_res
}

pub struct KokoroLocalCache {
    root: PathBuf,
    max_bytes: u64,
    max_entries: usize,
    last_clock_ns: u128,
    pub synthesis_calls: u64,
    pub hits: u64,
    pub misses: u64,
    pub corrupt_evictions: u64,
    pub lru_evictions: u64,
    pub total_cold_ns: u128,
    pub total_hit_ns: u128,
}

impl KokoroLocalCache {
    pub fn new(
        root: impl Into<PathBuf>,
        max_bytes: u64,
        max_entries: usize,
    ) -> Result<Self, CacheError> {
        if max_bytes == 0 || max_entries == 0 {
            return Err(CacheError::InvalidInput(
                "max_bytes and max_entries must be positive".to_string(),
            ));
        }
        let root = root.into();
        if let Ok(meta) = fs::symlink_metadata(&root) {
            if meta.file_type().is_symlink() {
                return Err(CacheError::InvalidInput(
                    "cache root must not be a symlink".to_string(),
                ));
            }
        }
        fs::create_dir_all(&root).map_err(|e| CacheError::Io(e.to_string()))?;
        Ok(Self {
            root,
            max_bytes,
            max_entries,
            last_clock_ns: 0,
            synthesis_calls: 0,
            hits: 0,
            misses: 0,
            corrupt_evictions: 0,
            lru_evictions: 0,
            total_cold_ns: 0,
            total_hit_ns: 0,
        })
    }

    fn next_access_ns(&mut self) -> u128 {
        let ts = now_ns().max(self.last_clock_ns.saturating_add(1));
        self.last_clock_ns = ts;
        ts
    }

    fn entry_paths(&self, cache_key: &str) -> Result<(PathBuf, PathBuf), CacheError> {
        let digest = validate_sha256_hex(cache_key, "cacheKey")?;
        Ok((
            self.root.join(format!("{digest}.wav")),
            self.root.join(format!("{digest}.meta.json")),
        ))
    }

    fn remove_entry_files(&self, cache_key: &str) {
        if let Ok((wav_path, meta_path)) = self.entry_paths(cache_key) {
            let wav_part = self.root.join(format!("{cache_key}.wav.part"));
            let meta_part = self.root.join(format!("{cache_key}.meta.json.part"));
            for path in [wav_path, meta_path, wav_part, meta_part] {
                let _ = fs::remove_file(path);
            }
            if let Ok(entries) = fs::read_dir(&self.root) {
                let wav_prefix = format!("{cache_key}.wav.");
                let meta_prefix = format!("{cache_key}.meta.json.");
                for entry in entries.flatten() {
                    let name = entry.file_name();
                    if let Some(s) = name.to_str() {
                        if s.ends_with(".part")
                            && (s.starts_with(&wav_prefix) || s.starts_with(&meta_prefix))
                        {
                            let _ = fs::remove_file(entry.path());
                        }
                    }
                }
            }
        }
    }

    fn validate_meta(&self, expected_key: &str, meta: &CacheMeta) -> Result<(), CacheError> {
        if meta.schema != CACHE_META_SCHEMA || meta.cache_key != expected_key {
            return Err(CacheError::InvalidInput(
                "meta schema or cacheKey mismatch".to_string(),
            ));
        }
        validate_sha256_hex(&meta.audio_sha256, "audioSha256")?;
        if meta.audio_bytes < WAV_HEADER_BYTES || meta.audio_bytes > MAX_WAV_BYTES {
            return Err(CacheError::InvalidWav(
                "meta audioBytes out of range".to_string(),
            ));
        }
        validate_word_timings(meta.timing_source, &meta.word_timings, meta.duration_ms)
    }

    pub fn get_verified(&mut self, key: &KokoroCacheKey) -> Option<CacheEntry> {
        let started = Instant::now();
        let cache_key = key.cache_key_sha256();
        let (wav_path, meta_path) = self.entry_paths(&cache_key).ok()?;
        let wav_meta = fs::symlink_metadata(&wav_path);
        let meta_meta = fs::symlink_metadata(&meta_path);

        if let Ok(m) = &wav_meta {
            if m.file_type().is_symlink() {
                self.remove_entry_files(&cache_key);
                self.corrupt_evictions += 1;
                self.misses += 1;
                return None;
            }
        }
        if let Ok(m) = &meta_meta {
            if m.file_type().is_symlink() {
                self.remove_entry_files(&cache_key);
                self.corrupt_evictions += 1;
                self.misses += 1;
                return None;
            }
        }
        match (wav_meta.is_ok(), meta_meta.is_ok()) {
            (false, false) => {
                self.misses += 1;
                return None;
            }
            (true, false) | (false, true) => {
                self.remove_entry_files(&cache_key);
                self.corrupt_evictions += 1;
                self.misses += 1;
                return None;
            }
            (true, true) => {}
        }

        let access_ts = self.next_access_ns();
        let result: Result<(Vec<u8>, CacheMeta), CacheError> = (|| {
            let meta_bytes = fs::read(&meta_path).map_err(|e| CacheError::Io(e.to_string()))?;
            let mut meta: CacheMeta = serde_json::from_slice(&meta_bytes)
                .map_err(|e| CacheError::InvalidInput(e.to_string()))?;
            self.validate_meta(&cache_key, &meta)?;
            let wav_bytes = fs::read(&wav_path).map_err(|e| CacheError::Io(e.to_string()))?;
            if wav_bytes.len() != meta.audio_bytes {
                return Err(CacheError::InvalidWav("WAV length mismatch".to_string()));
            }
            let wav_info = validate_pcm16_24khz_wav(&wav_bytes)?;
            if wav_info.duration_ms != meta.duration_ms {
                return Err(CacheError::InvalidWav(
                    "WAV durationMs mismatch".to_string(),
                ));
            }
            if sha256_hex(&wav_bytes) != meta.audio_sha256 {
                return Err(CacheError::InvalidWav("WAV SHA-256 mismatch".to_string()));
            }
            meta.last_access_ns = access_ts.max(meta.last_access_ns.saturating_add(1));
            self.last_clock_ns = self.last_clock_ns.max(meta.last_access_ns);
            let updated =
                serde_json::to_vec(&meta).map_err(|e| CacheError::InvalidInput(e.to_string()))?;
            write_atomic_fsync(&meta_path, &updated)?;
            Ok((wav_bytes, meta))
        })();

        match result {
            Ok((wav_bytes, meta)) => {
                self.hits += 1;
                self.total_hit_ns = self
                    .total_hit_ns
                    .saturating_add(started.elapsed().as_nanos());
                Some(CacheEntry {
                    cache_key,
                    wav_path,
                    wav_bytes,
                    meta,
                })
            }
            Err(_) => {
                self.remove_entry_files(&cache_key);
                self.corrupt_evictions += 1;
                self.misses += 1;
                None
            }
        }
    }

    pub fn put_atomic(
        &mut self,
        key: &KokoroCacheKey,
        wav_bytes: &[u8],
        timing_source: TimingSource,
        word_timings: Vec<WordTiming>,
    ) -> Result<CacheEntry, CacheError> {
        let wav_info = validate_pcm16_24khz_wav(wav_bytes)?;
        validate_word_timings(timing_source, &word_timings, wav_info.duration_ms)?;
        let cache_key = key.cache_key_sha256();
        let (wav_path, meta_path) = self.entry_paths(&cache_key)?;
        let ts = self.next_access_ns();
        let meta = CacheMeta {
            schema: CACHE_META_SCHEMA.to_string(),
            cache_key: cache_key.clone(),
            key_spec: key.clone(),
            audio_sha256: sha256_hex(wav_bytes),
            audio_bytes: wav_bytes.len(),
            duration_ms: wav_info.duration_ms,
            timing_source,
            word_timings,
            created_at_ns: ts,
            last_access_ns: ts,
        };
        let meta_bytes =
            serde_json::to_vec(&meta).map_err(|e| CacheError::InvalidInput(e.to_string()))?;
        write_atomic_fsync(&wav_path, wav_bytes)?;
        write_atomic_fsync(&meta_path, &meta_bytes)?;
        self.evict_if_needed()?;
        Ok(CacheEntry {
            cache_key,
            wav_path,
            wav_bytes: wav_bytes.to_vec(),
            meta,
        })
    }

    /// Return verified cached audio on hit without invoking `synthesize`, or synthesize
    /// once, validate, atomically persist, and track cold-vs-hit elapsed timing metrics.
    #[allow(dead_code)]
    pub fn fetch_or_synthesize<F>(
        &mut self,
        key: &KokoroCacheKey,
        synthesize: F,
    ) -> Result<CacheOutcome, CacheError>
    where
        F: FnOnce() -> Result<(Vec<u8>, TimingSource, Vec<WordTiming>), CacheError>,
    {
        let started = Instant::now();
        if let Some(entry) = self.get_verified(key) {
            return Ok(CacheOutcome::Hit {
                entry,
                elapsed_ns: started.elapsed().as_nanos(),
            });
        }
        self.synthesis_calls += 1;
        let (wav_bytes, timing_source, word_timings) = synthesize()?;
        let entry = self.put_atomic(key, &wav_bytes, timing_source, word_timings)?;
        let elapsed_ns = started.elapsed().as_nanos();
        self.total_cold_ns = self.total_cold_ns.saturating_add(elapsed_ns);
        Ok(CacheOutcome::MissSynthesized { entry, elapsed_ns })
    }

    pub fn evict_if_needed(&mut self) -> Result<Vec<String>, CacheError> {
        let mut items: Vec<(u128, String, u64)> = Vec::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for entry in fs::read_dir(&self.root).map_err(|e| CacheError::Io(e.to_string()))? {
            let entry = entry.map_err(|e| CacheError::Io(e.to_string()))?;
            let fname = entry.file_name();
            let Some(name) = fname.to_str() else {
                continue;
            };
            let candidate = if let Some(stem) = name.strip_suffix(".meta.json") {
                stem
            } else if let Some(stem) = name.strip_suffix(".wav") {
                stem
            } else {
                continue;
            };
            if validate_sha256_hex(candidate, "entry").is_err()
                || !seen.insert(candidate.to_string())
            {
                continue;
            }
            let (wav_path, meta_path) = self.entry_paths(candidate)?;
            let parsed = (|| -> Result<(u128, u64), CacheError> {
                let meta_bytes = fs::read(&meta_path).map_err(|e| CacheError::Io(e.to_string()))?;
                let meta: CacheMeta = serde_json::from_slice(&meta_bytes)
                    .map_err(|e| CacheError::InvalidInput(e.to_string()))?;
                self.validate_meta(candidate, &meta)?;
                let wav_len = fs::metadata(&wav_path)
                    .map_err(|e| CacheError::Io(e.to_string()))?
                    .len();
                if wav_len != meta.audio_bytes as u64 {
                    return Err(CacheError::InvalidWav("size drift".to_string()));
                }
                Ok((meta.last_access_ns, wav_len))
            })();
            match parsed {
                Ok((last_access, wav_len)) => {
                    items.push((last_access, candidate.to_string(), wav_len))
                }
                Err(_) => {
                    self.remove_entry_files(candidate);
                    self.corrupt_evictions += 1;
                }
            }
        }
        let mut total_bytes: u64 = items.iter().map(|(_, _, sz)| *sz).sum();
        if items.len() <= self.max_entries && total_bytes <= self.max_bytes {
            return Ok(Vec::new());
        }
        items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let mut remaining = items.len();
        let mut evicted = Vec::new();
        for (_, key, sz) in items {
            if remaining <= self.max_entries && total_bytes <= self.max_bytes {
                break;
            }
            self.remove_entry_files(&key);
            remaining -= 1;
            total_bytes = total_bytes.saturating_sub(sz);
            self.lru_evictions += 1;
            evicted.push(key);
        }
        Ok(evicted)
    }
}

/// Bounded explicit next-chapter/verse prefetch controller (`max_ahead = 1`, zero autoplay).
pub struct PrefetchController {
    #[allow(dead_code)]
    max_ahead: u32,
    #[allow(dead_code)]
    max_concurrency: usize,
    generation: AtomicU64,
    cancelled: AtomicBool,
}

impl Default for PrefetchController {
    fn default() -> Self {
        Self::new()
    }
}

impl PrefetchController {
    pub fn new() -> Self {
        Self {
            max_ahead: 1,
            max_concurrency: 1,
            generation: AtomicU64::new(0),
            cancelled: AtomicBool::new(false),
        }
    }

    #[allow(dead_code)]
    pub fn max_ahead(&self) -> u32 {
        self.max_ahead
    }

    #[allow(dead_code)]
    pub fn max_concurrency(&self) -> usize {
        self.max_concurrency
    }

    #[allow(dead_code)]
    pub fn autoplay_allowed(&self) -> bool {
        false
    }

    pub fn cancel(&self) -> u64 {
        self.cancelled.store(true, Ordering::SeqCst);
        self.generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    #[allow(dead_code)]
    pub fn begin_prefetch(
        &self,
        current_index: u32,
        target_index: u32,
    ) -> Result<PrefetchToken, CacheError> {
        let distance = target_index.checked_sub(current_index).ok_or_else(|| {
            CacheError::InvalidInput(
                "target_index must be strictly ahead of current_index".to_string(),
            )
        })?;
        if distance < 1 || distance > self.max_ahead {
            return Err(CacheError::InvalidInput(format!(
                "prefetch distance {distance} outside [1, {}]",
                self.max_ahead
            )));
        }
        let gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.cancelled.store(false, Ordering::SeqCst);
        Ok(PrefetchToken { generation: gen })
    }

    #[allow(dead_code)]
    pub fn is_token_current(&self, token: &PrefetchToken) -> bool {
        !self.cancelled.load(Ordering::SeqCst)
            && self.generation.load(Ordering::SeqCst) == token.generation
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub struct PrefetchToken {
    generation: u64,
}

/// Fail-closed gate refusing cloud/server audio upload without dual verification.
#[allow(dead_code)]
pub struct ServerAudioCachePolicy;

#[allow(dead_code)]
impl ServerAudioCachePolicy {
    pub fn is_upload_allowed(lawful_public_text: bool, explicit_user_permission: bool) -> bool {
        lawful_public_text && explicit_user_permission
    }

    pub fn require_upload_allowed(
        lawful_public_text: bool,
        explicit_user_permission: bool,
    ) -> Result<(), CacheError> {
        if !lawful_public_text {
            return Err(CacheError::PolicyDenied(
                "lawful_public_text must be explicitly verified true".to_string(),
            ));
        }
        if !explicit_user_permission {
            return Err(CacheError::PolicyDenied(
                "explicit_user_permission must be explicitly verified true".to_string(),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn temp_cache_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "bd-narrator-cache-{label}-{}-{}",
            std::process::id(),
            now_ns()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp cache dir");
        dir
    }

    fn make_wav(samples: u32) -> Vec<u8> {
        let data_size = samples * 2;
        let mut out = Vec::with_capacity(WAV_HEADER_BYTES + data_size as usize);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_size).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&WAV_CHANNELS.to_le_bytes());
        out.extend_from_slice(&WAV_SAMPLE_RATE_HZ.to_le_bytes());
        out.extend_from_slice(&WAV_BYTE_RATE.to_le_bytes());
        out.extend_from_slice(&WAV_BLOCK_ALIGN.to_le_bytes());
        out.extend_from_slice(&WAV_BITS_PER_SAMPLE.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_size.to_le_bytes());
        for i in 0..samples {
            let s = ((i as i16).wrapping_mul(17)).to_le_bytes();
            out.extend_from_slice(&s);
        }
        out
    }

    fn make_key(verse: u32, text: &str) -> KokoroCacheKey {
        KokoroCacheKey::from_text(
            text,
            "WEB",
            "John",
            1,
            verse,
            DEFAULT_MODEL_FILE,
            DEFAULT_MODEL_SHA256,
            "af_heart",
            DEFAULT_QUANTIZATION,
            "lang=en-us",
            1.0,
            DEFAULT_SAMPLE_RATE_HZ,
        )
        .expect("valid key")
    }

    #[test]
    fn golden_cache_key_matches_shared_digest() {
        let key = KokoroCacheKey::golden();
        assert_eq!(key.cache_key_sha256(), GOLDEN_CACHE_KEY_SHA256);
    }

    #[test]
    fn key_normalization_and_validation_are_strict() {
        let k1 = KokoroCacheKey::from_text(
            "  In the beginning was the Word.  ",
            "WEB",
            "John",
            1,
            1,
            DEFAULT_MODEL_FILE,
            DEFAULT_MODEL_SHA256,
            "af_heart",
            DEFAULT_QUANTIZATION,
            "b=2, a=1",
            1.0,
            DEFAULT_SAMPLE_RATE_HZ,
        )
        .expect("valid normalized key");
        assert_eq!(k1.settings, "a=1,b=2");
        assert_eq!(k1.speed, "1.00");
        assert!(KokoroCacheKey::from_text(
            "   ",
            "WEB",
            "John",
            1,
            1,
            DEFAULT_MODEL_FILE,
            DEFAULT_MODEL_SHA256,
            "af_heart",
            DEFAULT_QUANTIZATION,
            "default",
            1.0,
            DEFAULT_SAMPLE_RATE_HZ,
        )
        .is_err());
        assert!(format_speed(f64::NAN).is_err());
        assert!(format_speed(2.5).is_err());
        assert!(normalize_settings("a=1,a=2").is_err());
    }

    #[test]
    fn cold_miss_atomic_write_then_warm_hit_skips_synthesis() {
        let dir = temp_cache_dir("hit-skip");
        let mut cache = KokoroLocalCache::new(&dir, DEFAULT_MAX_BYTES, DEFAULT_MAX_ENTRIES)
            .expect("open cache");
        let key = make_key(1, "In the beginning was the Word.");
        let wav = make_wav(2400);

        let cold = cache
            .fetch_or_synthesize(&key, || {
                std::thread::sleep(Duration::from_millis(25));
                Ok((wav.clone(), TimingSource::None, Vec::new()))
            })
            .expect("cold synth succeeds");
        let (cold_path, cold_ns) = match cold {
            CacheOutcome::MissSynthesized { entry, elapsed_ns } => (entry.wav_path, elapsed_ns),
            CacheOutcome::Hit { .. } => panic!("expected cold miss"),
        };
        assert!(cold_path.is_file());
        assert_eq!(cache.synthesis_calls, 1);
        assert_eq!(cache.misses, 1);
        assert_eq!(cache.hits, 0);

        // No leftover .part staging files after atomic commit.
        for ent in fs::read_dir(&dir).expect("read dir") {
            let name = ent.expect("dir entry").file_name();
            assert!(
                !name.to_string_lossy().ends_with(".part"),
                "stale part file found"
            );
        }

        let warm = cache
            .fetch_or_synthesize(&key, || {
                panic!("warm hit must skip synthesis completely");
            })
            .expect("warm hit succeeds");
        let (warm_path, warm_bytes, warm_ns) = match warm {
            CacheOutcome::Hit { entry, elapsed_ns } => {
                (entry.wav_path, entry.wav_bytes, elapsed_ns)
            }
            CacheOutcome::MissSynthesized { .. } => panic!("expected warm hit"),
        };
        assert_eq!(warm_path, cold_path);
        assert_eq!(warm_bytes, wav);
        assert_eq!(cache.synthesis_calls, 1);
        assert_eq!(cache.hits, 1);
        let timing = ColdVsHitTiming {
            cold_ns,
            hit_ns: warm_ns,
            synthesis_calls_cold: 1,
            synthesis_calls_hit: 0,
        };
        assert!(
            timing.hit_ns < timing.cold_ns,
            "expected warm hit ({}ns) faster than cold synth ({}ns)",
            timing.hit_ns,
            timing.cold_ns
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_wav_and_meta_are_evicted_and_regenerated() {
        let dir = temp_cache_dir("corrupt");
        let mut cache = KokoroLocalCache::new(&dir, DEFAULT_MAX_BYTES, DEFAULT_MAX_ENTRIES)
            .expect("open cache");
        let key = make_key(1, "In the beginning was the Word.");
        let digest = key.cache_key_sha256();
        let wav = make_wav(2400);
        cache
            .put_atomic(&key, &wav, TimingSource::None, Vec::new())
            .expect("put valid");

        // Tamper a single PCM payload byte -> SHA-256 mismatch must evict and return None.
        let wav_path = dir.join(format!("{digest}.wav"));
        let mut tampered = wav.clone();
        tampered[WAV_HEADER_BYTES + 10] ^= 0xFF;
        fs::write(&wav_path, &tampered).expect("tamper wav");
        assert!(cache.get_verified(&key).is_none());
        assert_eq!(cache.corrupt_evictions, 1);
        assert!(!wav_path.exists());
        assert!(!dir.join(format!("{digest}.meta.json")).exists());

        // Re-populate and corrupt meta JSON -> must evict both files.
        cache
            .put_atomic(&key, &wav, TimingSource::None, Vec::new())
            .expect("re-put valid");
        let meta_path = dir.join(format!("{digest}.meta.json"));
        fs::write(&meta_path, b"{not valid json").expect("corrupt meta");
        assert!(cache.get_verified(&key).is_none());
        assert_eq!(cache.corrupt_evictions, 2);
        assert!(!wav_path.exists());
        assert!(!meta_path.exists());

        // Missing meta partner -> orphan WAV evicted.
        fs::write(&wav_path, &wav).expect("orphan wav");
        assert!(cache.get_verified(&key).is_none());
        assert_eq!(cache.corrupt_evictions, 3);
        assert!(!wav_path.exists());

        // Regeneration after eviction succeeds cleanly.
        let regen = cache
            .fetch_or_synthesize(&key, || Ok((wav.clone(), TimingSource::None, Vec::new())))
            .expect("regen succeeds");
        assert!(matches!(regen, CacheOutcome::MissSynthesized { .. }));
        assert!(cache.get_verified(&key).is_some());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lru_eviction_enforces_max_entries_and_max_bytes() {
        let wav = make_wav(2400); // 4844 bytes
        let wav_len = wav.len() as u64;

        // By max_entries = 2, touching k1 makes k2 the LRU victim when k3 arrives.
        let dir_entries = temp_cache_dir("lru-entries");
        let mut c1 = KokoroLocalCache::new(&dir_entries, DEFAULT_MAX_BYTES, 2).expect("open cache");
        let k1 = make_key(1, "Verse one.");
        let k2 = make_key(2, "Verse two.");
        let k3 = make_key(3, "Verse three.");
        c1.put_atomic(&k1, &wav, TimingSource::None, Vec::new())
            .expect("put k1");
        c1.put_atomic(&k2, &wav, TimingSource::None, Vec::new())
            .expect("put k2");
        assert!(c1.get_verified(&k1).is_some()); // k1 becomes MRU; k2 is LRU
        c1.put_atomic(&k3, &wav, TimingSource::None, Vec::new())
            .expect("put k3");
        assert_eq!(c1.lru_evictions, 1);
        assert!(c1.get_verified(&k2).is_none());
        assert!(c1.get_verified(&k1).is_some());
        assert!(c1.get_verified(&k3).is_some());
        let _ = fs::remove_dir_all(&dir_entries);

        // By max_bytes = 2 * wav_len + 100 (fits at most 2 entries).
        let dir_bytes = temp_cache_dir("lru-bytes");
        let mut c2 = KokoroLocalCache::new(&dir_bytes, wav_len * 2 + 100, 100).expect("open cache");
        c2.put_atomic(&k1, &wav, TimingSource::None, Vec::new())
            .expect("put k1");
        c2.put_atomic(&k2, &wav, TimingSource::None, Vec::new())
            .expect("put k2");
        c2.put_atomic(&k3, &wav, TimingSource::None, Vec::new())
            .expect("put k3");
        assert_eq!(c2.lru_evictions, 1);
        assert!(c2.get_verified(&k1).is_none());
        assert!(c2.get_verified(&k2).is_some());
        assert!(c2.get_verified(&k3).is_some());
        let _ = fs::remove_dir_all(&dir_bytes);
    }

    #[test]
    fn wav_validator_accepts_canonical_and_rejects_tamper() {
        let wav = make_wav(2400);
        let info = validate_pcm16_24khz_wav(&wav).expect("valid wav");
        assert_eq!(info.duration_ms, 100);
        assert_eq!(info.sample_count, 2400);
        assert!(validate_pcm16_24khz_wav(&wav[..20]).is_err());
        let mut bad_rate = wav.clone();
        bad_rate[24] = 0;
        assert!(validate_pcm16_24khz_wav(&bad_rate).is_err());
        let mut bad_riff = wav.clone();
        bad_riff[4] = bad_riff[4].wrapping_add(1);
        assert!(validate_pcm16_24khz_wav(&bad_riff).is_err());
        let empty = make_wav(0);
        assert!(validate_pcm16_24khz_wav(&empty).is_err());
    }

    #[test]
    fn fake_timings_are_rejected() {
        let wt = vec![WordTiming {
            word: "In".to_string(),
            start_ms: 0,
            end_ms: 50,
        }];
        assert!(validate_word_timings(TimingSource::None, &wt, 100).is_err());
        assert!(validate_word_timings(TimingSource::WorkerMeasured, &wt, 100).is_ok());
        assert!(validate_word_timings(TimingSource::WorkerMeasured, &wt, 40).is_err());
        let non_mono = vec![
            WordTiming {
                word: "In".to_string(),
                start_ms: 0,
                end_ms: 60,
            },
            WordTiming {
                word: "the".to_string(),
                start_ms: 50,
                end_ms: 80,
            },
        ];
        assert!(validate_word_timings(TimingSource::WorkerMeasured, &non_mono, 100).is_err());
    }

    #[test]
    fn prefetch_enforces_bounds_cancel_and_no_autoplay() {
        let ctrl = PrefetchController::new();
        assert!(!ctrl.autoplay_allowed());
        assert_eq!(ctrl.max_ahead(), 1);
        assert_eq!(ctrl.max_concurrency(), 1);
        assert!(ctrl.begin_prefetch(1, 1).is_err());
        assert!(ctrl.begin_prefetch(2, 1).is_err());
        assert!(ctrl.begin_prefetch(1, 3).is_err());
        let tok1 = ctrl.begin_prefetch(1, 2).expect("distance 1 allowed");
        assert!(ctrl.is_token_current(&tok1));
        let tok2 = ctrl.begin_prefetch(2, 3).expect("new prefetch allowed");
        assert!(!ctrl.is_token_current(&tok1));
        assert!(ctrl.is_token_current(&tok2));
        ctrl.cancel();
        assert!(!ctrl.is_token_current(&tok2));
    }

    #[test]
    fn server_audio_policy_is_fail_closed() {
        assert!(!ServerAudioCachePolicy::is_upload_allowed(false, false));
        assert!(!ServerAudioCachePolicy::is_upload_allowed(true, false));
        assert!(!ServerAudioCachePolicy::is_upload_allowed(false, true));
        assert!(ServerAudioCachePolicy::is_upload_allowed(true, true));
        assert!(ServerAudioCachePolicy::require_upload_allowed(true, false).is_err());
    }

    #[test]
    fn sha256_file_matches_bytes_and_rejects_missing() {
        let dir = temp_cache_dir("sha-file");
        let p = dir.join("sample.bin");
        let payload = b"BibleDesk Kokoro cache verification payload";
        fs::write(&p, payload).expect("write sample");
        assert_eq!(sha256_file(&p).expect("hash file"), sha256_hex(payload));
        assert!(sha256_file(&dir.join("missing.bin")).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
