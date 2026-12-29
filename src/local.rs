use crate::config::{DictationLanguage, write_atomic_private};
use crate::gemini::parse_custom_vocabulary;
use flate2::write::GzDecoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};

pub const BUNDLED_MANIFEST_JSON: &str = include_str!("../models-manifest.json");
pub const REMOTE_MANIFEST_URLS: [&str; 2] = [
    "https://raw.githubusercontent.com/OleksiyM/GnomeASR/main/models-manifest.json",
    "https://oleksiym.github.io/GnomeASR/models-manifest.json",
];
pub const RECOMMENDED_PACK_ID: &str = "en-ru-uk";
pub const UPDATE_CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;

const SILERO_VAD_FILE: &str = "silero_vad.onnx";
const TINYLID_FILE: &str = "tinylid.bin";
const TINYPAR_FILE: &str = "tinypar.tpar";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelManifest {
    pub schema_version: u32,
    pub api_version: u32,
    pub manifest_version: String,
    pub hf_rev: String,
    pub gh_rev: String,
    pub core: Vec<CoreFileSpec>,
    pub packs: Vec<PackSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoreFileSpec {
    pub id: String,
    pub filename: String,
    pub gz_filename: String,
    pub gz_size: u64,
    pub raw_size: u64,
    pub sha256: String,
    pub urls: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackSpec {
    pub id: String,
    pub name: String,
    pub filename: String,
    pub gz_filename: String,
    pub langs: Vec<String>,
    pub gz_size: u64,
    pub raw_size: u64,
    pub sha256: String,
    pub urls: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct InstalledIndex {
    pub files: HashMap<String, InstalledFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledFile {
    pub sha256: String,
    pub raw_size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModelUpdateSummary {
    pub updatable_packs: Vec<String>,
    pub core_updatable: bool,
    pub requires_app_update: bool,
    pub remote_api_version: Option<u32>,
}

impl ModelUpdateSummary {
    pub fn has_updates(&self) -> bool {
        !self.updatable_packs.is_empty() || self.core_updatable || self.requires_app_update
    }
}

#[derive(Debug, Clone)]
pub struct DownloadProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub current_file: String,
}

struct FileTarget<'a> {
    filename: &'a str,
    gz_size: u64,
    sha256: &'a str,
    urls: &'a [String],
}

struct EngineState {
    loaded_pack: Option<(String, tinyasr::Models)>,
    loaded_lid: Option<tinyasr::lid::Model>,
    generation: u64,
}

static ACTIVE_MANIFEST: OnceLock<Mutex<ModelManifest>> = OnceLock::new();
static ENGINE: OnceLock<Mutex<EngineState>> = OnceLock::new();

fn active_manifest_cell() -> &'static Mutex<ModelManifest> {
    ACTIVE_MANIFEST.get_or_init(|| {
        let parsed: ModelManifest =
            serde_json::from_str(BUNDLED_MANIFEST_JSON).expect("bundled models-manifest.json");
        Mutex::new(parsed)
    })
}

fn engine_cell() -> &'static Mutex<EngineState> {
    ENGINE.get_or_init(|| {
        Mutex::new(EngineState {
            loaded_pack: None,
            loaded_lid: None,
            generation: 0,
        })
    })
}

pub fn active_manifest() -> ModelManifest {
    active_manifest_cell()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| {
            serde_json::from_str(BUNDLED_MANIFEST_JSON).expect("bundled models-manifest.json")
        })
}

fn set_active_manifest(manifest: ModelManifest) {
    if let Ok(mut g) = active_manifest_cell().lock() {
        *g = manifest;
    }
}

pub fn models_dir() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    base.join("gnome-asr").join("models").join("tinyasr")
}

fn installed_index_path(dir: &Path) -> PathBuf {
    dir.join("installed.json")
}

pub fn load_installed_index_in(dir: &Path) -> InstalledIndex {
    let Ok(bytes) = fs::read(installed_index_path(dir)) else {
        return InstalledIndex::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

pub fn save_installed_index_in(dir: &Path, index: &InstalledIndex) -> Result<(), String> {
    let encoded = serde_json::to_vec_pretty(index)
        .map_err(|e| format!("Failed to encode installed.json: {e}"))?;
    write_atomic_private(&installed_index_path(dir), &encoded)
}

pub fn is_local_ready() -> bool {
    is_local_ready_in(&models_dir())
}

pub fn is_local_ready_in(dir: &Path) -> bool {
    if !dir.join(SILERO_VAD_FILE).is_file() {
        return false;
    }
    !installed_pack_ids_in(dir).is_empty()
}

pub fn installed_pack_ids() -> Vec<String> {
    installed_pack_ids_in(&models_dir())
}

pub fn installed_pack_ids_in(dir: &Path) -> Vec<String> {
    let manifest = active_manifest();
    manifest
        .packs
        .iter()
        .filter(|p| dir.join(&p.filename).is_file())
        .map(|p| p.id.clone())
        .collect()
}

pub fn is_pack_installed(pack_id: &str) -> bool {
    is_pack_installed_in(&models_dir(), pack_id)
}

pub fn is_pack_installed_in(dir: &Path, pack_id: &str) -> bool {
    dir.join(format!("{pack_id}.tzf")).is_file()
}

pub fn total_installed_bytes() -> u64 {
    total_installed_bytes_in(&models_dir())
}

pub fn total_installed_bytes_in(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            if meta.is_file() {
                Some(meta.len())
            } else {
                None
            }
        })
        .sum()
}

pub fn format_bytes(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * MIB;
    if bytes >= GIB as u64 {
        format!("{:.2} GB", bytes as f64 / GIB)
    } else if bytes >= MIB as u64 {
        format!("{:.0} MB", (bytes as f64 / MIB).max(1.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", (bytes as f64 / 1024.0).max(1.0))
    } else {
        format!("{bytes} B")
    }
}

pub fn total_language_count(manifest: &ModelManifest) -> usize {
    let mut langs = HashSet::new();
    for pack in &manifest.packs {
        for code in &pack.langs {
            langs.insert(code.as_str());
        }
    }
    langs.len()
}

fn sha256_hex_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex_lower(&hasher.finalize()))
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn installed_sha256_for_file(
    dir: &Path,
    index: &mut InstalledIndex,
    filename: &str,
) -> Option<(String, bool)> {
    let path = dir.join(filename);
    if !path.is_file() {
        return None;
    }
    if let Some(entry) = index.files.get(filename)
        && entry.sha256.len() == 64
    {
        return Some((entry.sha256.clone(), false));
    }
    let sha = sha256_hex_file(&path).ok()?;
    let raw_size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    index.files.insert(
        filename.to_string(),
        InstalledFile {
            sha256: sha.clone(),
            raw_size,
        },
    );
    Some((sha, true))
}

pub fn compute_updates_in(dir: &Path, manifest: &ModelManifest) -> ModelUpdateSummary {
    if manifest.api_version > tinyasr::version() {
        return ModelUpdateSummary {
            updatable_packs: Vec::new(),
            core_updatable: false,
            requires_app_update: true,
            remote_api_version: Some(manifest.api_version),
        };
    }
    if manifest.api_version != tinyasr::version() {
        return ModelUpdateSummary {
            remote_api_version: Some(manifest.api_version),
            ..ModelUpdateSummary::default()
        };
    }

    let mut index = load_installed_index_in(dir);
    let mut dirty = false;
    let mut core_updatable = false;
    let mut updatable_packs = Vec::new();

    let has_any_pack = manifest
        .packs
        .iter()
        .any(|p| dir.join(&p.filename).is_file());

    if has_any_pack {
        for core in &manifest.core {
            match installed_sha256_for_file(dir, &mut index, &core.filename) {
                Some((sha, updated)) => {
                    dirty |= updated;
                    if sha != core.sha256 {
                        core_updatable = true;
                    }
                }
                None => {
                    core_updatable = true;
                }
            }
        }
    }

    for pack in &manifest.packs {
        if let Some((sha, updated)) = installed_sha256_for_file(dir, &mut index, &pack.filename) {
            dirty |= updated;
            if sha != pack.sha256 {
                updatable_packs.push(pack.id.clone());
            }
        }
    }

    if dirty {
        let _ = save_installed_index_in(dir, &index);
    }

    ModelUpdateSummary {
        updatable_packs,
        core_updatable,
        requires_app_update: false,
        remote_api_version: Some(manifest.api_version),
    }
}

pub fn recompute_updates_against_active_manifest() -> ModelUpdateSummary {
    compute_updates_in(&models_dir(), &active_manifest())
}

fn fetch_remote_manifest() -> Option<ModelManifest> {
    for url in REMOTE_MANIFEST_URLS {
        let output = Command::new("curl")
            .args([
                "--fail",
                "--silent",
                "--location",
                "--max-time",
                "8",
                "--proto",
                "=https",
                "-A",
                concat!("GnomeASR/", env!("CARGO_PKG_VERSION")),
                url,
            ])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        if !output.status.success() {
            continue;
        }
        if let Ok(parsed) = serde_json::from_slice::<ModelManifest>(&output.stdout)
            && parsed.schema_version == 1
        {
            return Some(parsed);
        }
    }
    None
}

/// Blocking network call; invoke via `gio::spawn_blocking`.
pub fn check_model_updates() -> Result<ModelUpdateSummary, String> {
    let remote = fetch_remote_manifest()
        .ok_or_else(|| "Could not fetch model manifest from GitHub".to_string())?;
    if remote.api_version > tinyasr::version() {
        return Ok(ModelUpdateSummary {
            updatable_packs: Vec::new(),
            core_updatable: false,
            requires_app_update: true,
            remote_api_version: Some(remote.api_version),
        });
    }
    if remote.api_version != tinyasr::version() {
        return Err(format!(
            "Remote manifest targets incompatible TinyASR API v{} (app uses v{})",
            remote.api_version,
            tinyasr::version()
        ));
    }
    set_active_manifest(remote.clone());
    Ok(compute_updates_in(&models_dir(), &remote))
}

struct HashingWriter<W: Write> {
    inner: W,
    hasher: Sha256,
    written: u64,
}

impl<W: Write> HashingWriter<W> {
    fn new(inner: W) -> Self {
        Self {
            inner,
            hasher: Sha256::new(),
            written: 0,
        }
    }

    fn finish(self) -> (W, String, u64) {
        (self.inner, hex_lower(&self.hasher.finalize()), self.written)
    }
}

impl<W: Write> Write for HashingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hasher.update(&buf[..n]);
        self.written += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn download_file_with_mirrors(
    dir: &Path,
    target: &FileTarget<'_>,
    base_downloaded: u64,
    total_bytes: u64,
    cancel: &AtomicBool,
    on_progress: &impl Fn(DownloadProgress),
) -> Result<InstalledFile, String> {
    let dest_path = dir.join(target.filename);
    let tmp_path = dir.join(format!(".{}.part.{}", target.filename, std::process::id()));
    let mut last_err = String::from("No download URLs configured");

    for url in target.urls {
        if cancel.load(Ordering::Relaxed) {
            let _ = fs::remove_file(&tmp_path);
            return Err("Download cancelled".to_string());
        }

        let _ = fs::remove_file(&tmp_path);
        let mut child = match Command::new("curl")
            .args([
                "--fail",
                "--silent",
                "--show-error",
                "--location",
                "--max-time",
                "300",
                "--proto",
                "=https",
                "-A",
                concat!("GnomeASR/", env!("CARGO_PKG_VERSION")),
                url,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                last_err = format!("Failed to launch curl: {e}");
                continue;
            }
        };

        let Some(mut stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            last_err = "curl stdout unavailable".to_string();
            continue;
        };

        let file = match File::create(&tmp_path) {
            Ok(f) => f,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Failed to create {}: {e}", tmp_path.display()));
            }
        };

        let mut decoder = GzDecoder::new(HashingWriter::new(file));
        let mut buf = [0u8; 64 * 1024];
        let mut file_downloaded: u64 = 0;
        let mut stream_err: Option<String> = None;

        loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                drop(decoder);
                let _ = fs::remove_file(&tmp_path);
                return Err("Download cancelled".to_string());
            }
            match stdout.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    file_downloaded += n as u64;
                    if let Err(e) = decoder.write_all(&buf[..n]) {
                        stream_err =
                            Some(format!("Decompression error for {}: {e}", target.filename));
                        break;
                    }
                    on_progress(DownloadProgress {
                        downloaded_bytes: (base_downloaded + file_downloaded).min(total_bytes),
                        total_bytes,
                        current_file: target.filename.to_string(),
                    });
                }
                Err(e) => {
                    stream_err = Some(format!("Stream read error for {}: {e}", target.filename));
                    break;
                }
            }
        }

        let status = if stream_err.is_some() {
            let _ = child.kill();
            child.wait()
        } else {
            child.wait()
        };

        if let Some(err) = stream_err {
            drop(decoder);
            let _ = fs::remove_file(&tmp_path);
            last_err = err;
            continue;
        }

        match status {
            Ok(s) if s.success() => {}
            Ok(s) => {
                let mut stderr_msg = String::new();
                if let Some(mut se) = child.stderr.take() {
                    let _ = se.read_to_string(&mut stderr_msg);
                }
                drop(decoder);
                let _ = fs::remove_file(&tmp_path);
                let trimmed = stderr_msg.trim();
                last_err = if trimmed.is_empty() {
                    format!("curl failed ({s}) for {url}")
                } else {
                    format!("Download failed: {trimmed}")
                };
                continue;
            }
            Err(e) => {
                drop(decoder);
                let _ = fs::remove_file(&tmp_path);
                last_err = format!("Failed waiting for curl: {e}");
                continue;
            }
        }

        let hashing_writer = match decoder.finish() {
            Ok(w) => w,
            Err(e) => {
                let _ = fs::remove_file(&tmp_path);
                last_err = format!("Corrupt gzip stream for {}: {e}", target.filename);
                continue;
            }
        };

        let (out_file, computed_sha, raw_size) = hashing_writer.finish();
        if let Err(e) = out_file.sync_all() {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("Failed syncing {}: {e}", tmp_path.display()));
        }
        drop(out_file);

        if computed_sha != target.sha256 {
            let _ = fs::remove_file(&tmp_path);
            last_err = format!(
                "SHA-256 mismatch for {} (expected {}, got {})",
                target.filename, target.sha256, computed_sha
            );
            continue;
        }

        fs::rename(&tmp_path, &dest_path).map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            format!("Failed installing {}: {e}", dest_path.display())
        })?;

        on_progress(DownloadProgress {
            downloaded_bytes: (base_downloaded + target.gz_size).min(total_bytes),
            total_bytes,
            current_file: target.filename.to_string(),
        });

        return Ok(InstalledFile {
            sha256: computed_sha,
            raw_size,
        });
    }

    Err(last_err)
}

/// Blocking download & SHA-256 verified unpack of `pack_id` (and missing/outdated core files).
pub fn download_pack(
    pack_id: &str,
    cancel: Arc<AtomicBool>,
    on_progress: impl Fn(DownloadProgress),
) -> Result<(), String> {
    let manifest = active_manifest();
    let pack = manifest
        .packs
        .iter()
        .find(|p| p.id == pack_id)
        .ok_or_else(|| format!("Unknown language pack: {pack_id}"))?;

    let dir = models_dir();
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed creating models directory {}: {e}", dir.display()))?;

    let mut index = load_installed_index_in(&dir);
    let mut queue: Vec<FileTarget<'_>> = Vec::new();
    let mut core_updated = false;

    for core in &manifest.core {
        let up_to_date = matches!(
            installed_sha256_for_file(&dir, &mut index, &core.filename),
            Some((sha, _)) if sha == core.sha256
        );
        if !up_to_date {
            queue.push(FileTarget {
                filename: &core.filename,
                gz_size: core.gz_size,
                sha256: &core.sha256,
                urls: &core.urls,
            });
            core_updated = true;
        }
    }

    let pack_up_to_date = matches!(
        installed_sha256_for_file(&dir, &mut index, &pack.filename),
        Some((sha, _)) if sha == pack.sha256
    );
    if !pack_up_to_date {
        queue.push(FileTarget {
            filename: &pack.filename,
            gz_size: pack.gz_size,
            sha256: &pack.sha256,
            urls: &pack.urls,
        });
    }

    if queue.is_empty() {
        return Ok(());
    }

    let total_bytes: u64 = queue.iter().map(|t| t.gz_size).sum::<u64>().max(1);
    let mut base_downloaded: u64 = 0;

    for target in &queue {
        let installed = download_file_with_mirrors(
            &dir,
            target,
            base_downloaded,
            total_bytes,
            &cancel,
            &on_progress,
        )?;
        base_downloaded += target.gz_size;
        index.files.insert(target.filename.to_string(), installed);
        save_installed_index_in(&dir, &index)?;
    }

    if core_updated {
        unload_now();
    } else {
        unload_pack_if_loaded(pack_id);
    }

    Ok(())
}

pub fn remove_pack(pack_id: &str) -> Result<(), String> {
    unload_pack_if_loaded(pack_id);
    let dir = models_dir();
    let filename = format!("{pack_id}.tzf");
    let path = dir.join(&filename);
    if path.exists() {
        fs::remove_file(&path).map_err(|e| format!("Failed to remove {}: {e}", path.display()))?;
    }

    let mut index = load_installed_index_in(&dir);
    index.files.remove(&filename);

    if installed_pack_ids_in(&dir).is_empty() {
        unload_now();
        for core_file in [SILERO_VAD_FILE, TINYLID_FILE, TINYPAR_FILE] {
            let cp = dir.join(core_file);
            if cp.exists() {
                let _ = fs::remove_file(&cp);
            }
            index.files.remove(core_file);
        }
    }

    let _ = save_installed_index_in(&dir, &index);
    Ok(())
}

type WorkerJob = Box<dyn FnOnce() + Send>;

static WORKER_TX: OnceLock<Mutex<mpsc::Sender<WorkerJob>>> = OnceLock::new();

fn worker_sender() -> &'static Mutex<mpsc::Sender<WorkerJob>> {
    WORKER_TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<WorkerJob>();
        std::thread::Builder::new()
            .name("gnome-asr-local".to_string())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    job();
                }
            })
            .expect("spawn gnome-asr-local worker thread");
        Mutex::new(tx)
    })
}

/// Runs a blocking TinyASR operation on a single lazy dedicated worker thread so glibc
/// does not allocate 64 MiB per-thread malloc arenas across rotating GLib pool threads.
pub fn run_blocking_on_worker<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    let (reply_tx, reply_rx) = mpsc::sync_channel::<T>(1);
    let job: WorkerJob = Box::new(move || {
        let _ = reply_tx.send(f());
    });
    worker_sender()
        .lock()
        .map_err(|_| "Local worker sender mutex poisoned".to_string())?
        .send(job)
        .map_err(|_| "Local worker thread stopped".to_string())?;
    reply_rx
        .recv()
        .map_err(|_| "Local worker thread panicked".to_string())
}

fn reclaim_heap_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe {
        // Return freed pages across all glibc malloc arenas (main + per-thread) back to the OS.
        libc::malloc_trim(0);
    }
}

fn default_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2)
        .clamp(1, 4)
}

pub fn is_loaded() -> bool {
    engine_cell()
        .lock()
        .map(|g| g.loaded_pack.is_some() || g.loaded_lid.is_some())
        .unwrap_or(false)
}

pub fn current_generation() -> u64 {
    engine_cell().lock().map(|g| g.generation).unwrap_or(0)
}

pub fn unload_now() -> bool {
    let (pack, lid) = {
        let Ok(mut g) = engine_cell().lock() else {
            return false;
        };
        let pack = g.loaded_pack.take();
        let lid = g.loaded_lid.take();
        if pack.is_some() || lid.is_some() {
            g.generation = g.generation.wrapping_add(1);
        }
        (pack, lid)
    };
    let had = pack.is_some() || lid.is_some();
    drop(pack);
    drop(lid);
    if had {
        reclaim_heap_memory();
    }
    had
}

fn unload_pack_if_loaded(pack_id: &str) {
    let removed = {
        let Ok(mut g) = engine_cell().lock() else {
            return;
        };
        if g.loaded_pack.as_ref().is_some_and(|(id, _)| id == pack_id) {
            g.generation = g.generation.wrapping_add(1);
            g.loaded_pack.take()
        } else {
            None
        }
    };
    let had = removed.is_some();
    drop(removed);
    if had {
        reclaim_heap_memory();
    }
}

pub fn unload_if_generation(expected: u64) -> bool {
    let (pack, lid) = {
        let Ok(mut g) = engine_cell().lock() else {
            return false;
        };
        if g.generation != expected {
            return false;
        }
        let pack = g.loaded_pack.take();
        let lid = g.loaded_lid.take();
        if pack.is_some() || lid.is_some() {
            g.generation = g.generation.wrapping_add(1);
        }
        (pack, lid)
    };
    let had = pack.is_some() || lid.is_some();
    drop(pack);
    drop(lid);
    if had {
        reclaim_heap_memory();
    }
    had
}

fn load_models_from_dir(dir: &Path, pack_id: &str) -> Result<tinyasr::Models, String> {
    let pack_path = dir.join(format!("{pack_id}.tzf"));
    let vad_path = dir.join(SILERO_VAD_FILE);
    if !pack_path.is_file() {
        return Err(format!("Local model pack '{pack_id}' is not installed"));
    }
    if !vad_path.is_file() {
        return Err("Silero VAD model file is missing; reinstall a local pack".to_string());
    }
    let mut models = tinyasr::Models::load_file(&pack_path, &vad_path)
        .map_err(|e| format!("Failed to load TinyASR model '{pack_id}': {e}"))?;
    let para_path = dir.join(TINYPAR_FILE);
    if para_path.is_file() {
        let _ = models.set_para_file(Some(&para_path));
    }
    models.set_threads(default_threads());
    Ok(models)
}

fn load_lid_from_dir(dir: &Path) -> Result<tinyasr::lid::Model, String> {
    let lid_path = dir.join(TINYLID_FILE);
    let lid_bytes = fs::read(&lid_path)
        .map_err(|e| format!("Failed to read tinylid model ({}): {e}", lid_path.display()))?;
    let mut lid = tinyasr::lid::Model::from_bytes(&lid_bytes)
        .map_err(|e| format!("Failed to load tinylid model: {e}"))?;
    let vad_path = dir.join(SILERO_VAD_FILE);
    if let Ok(vad_bytes) = fs::read(&vad_path) {
        let _ = lid.set_vad(&vad_bytes);
    }
    lid.set_threads(default_threads());
    Ok(lid)
}

fn installed_packs_info(dir: &Path) -> Vec<PackSpec> {
    let manifest = active_manifest();
    manifest
        .packs
        .into_iter()
        .filter(|p| dir.join(&p.filename).is_file())
        .collect()
}

fn lang_matches(code: &str, target: &str) -> bool {
    if code.eq_ignore_ascii_case(target) {
        return true;
    }
    code.split(['-', '_'])
        .next()
        .is_some_and(|base| base.eq_ignore_ascii_case(target))
}

fn find_pack_for_lang(installed: &[PackSpec], lang: &str) -> Option<(String, String)> {
    for pack in installed {
        if let Some(exact) = pack.langs.iter().find(|c| c.eq_ignore_ascii_case(lang)) {
            return Some((pack.id.clone(), exact.clone()));
        }
    }
    for pack in installed {
        if let Some(base) = pack.langs.iter().find(|c| lang_matches(c, lang)) {
            return Some((pack.id.clone(), base.clone()));
        }
    }
    None
}

fn collect_unique_langs(installed: &[PackSpec]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for pack in installed {
        for lang in &pack.langs {
            let key = lang.to_ascii_lowercase();
            if seen.insert(key) {
                out.push(lang.clone());
            }
        }
    }
    out
}

/// Best-effort background preload triggered when recording starts for `Provider::Local`.
pub fn preload_for_language(language: DictationLanguage) {
    let dir = models_dir();
    let installed = installed_packs_info(&dir);
    if installed.is_empty() {
        return;
    }

    let preferred_pack = match language.as_api_str() {
        Some(code) => find_pack_for_lang(&installed, code).map(|(id, _)| id),
        None => Some(installed[0].id.clone()),
    };

    let need_lid = language == DictationLanguage::Auto
        && collect_unique_langs(&installed).len() > 1
        && dir.join(TINYLID_FILE).is_file();

    let mut loaded_anything = false;
    {
        let Ok(mut state) = engine_cell().lock() else {
            return;
        };

        if let Some(pack_id) = preferred_pack {
            let already = state
                .loaded_pack
                .as_ref()
                .is_some_and(|(id, _)| id == &pack_id);
            if !already && let Ok(models) = load_models_from_dir(&dir, &pack_id) {
                state.loaded_pack = Some((pack_id, models));
                state.generation = state.generation.wrapping_add(1);
                loaded_anything = true;
            }
        }

        if need_lid
            && state.loaded_lid.is_none()
            && let Ok(lid) = load_lid_from_dir(&dir)
        {
            state.loaded_lid = Some(lid);
            state.generation = state.generation.wrapping_add(1);
            loaded_anything = true;
        }
    }

    if loaded_anything {
        reclaim_heap_memory();
    }
}

pub fn decode_wav_pcm_f32(wav: &[u8]) -> Result<Vec<f32>, String> {
    if wav.len() < 12 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return Err("Invalid WAV buffer header".to_string());
    }
    let mut pos = 12usize;
    let mut data_slice: Option<&[u8]> = None;

    while pos + 8 <= wav.len() {
        let id = &wav[pos..pos + 4];
        let size =
            u32::from_le_bytes([wav[pos + 4], wav[pos + 5], wav[pos + 6], wav[pos + 7]]) as usize;
        pos += 8;
        let end = pos
            .checked_add(size)
            .filter(|&e| e <= wav.len())
            .ok_or_else(|| "Truncated WAV chunk".to_string())?;
        if id == b"data" {
            data_slice = Some(&wav[pos..end]);
            break;
        }
        pos = end + (size & 1);
    }

    let data = data_slice.ok_or_else(|| "WAV buffer missing data chunk".to_string())?;
    let mut pcm = Vec::with_capacity(data.len() / 2);
    for pair in data.as_chunks::<2>().0 {
        let sample = i16::from_le_bytes([pair[0], pair[1]]);
        pcm.push(f32::from(sample) / 32768.0);
    }
    Ok(pcm)
}

pub fn join_words(words: &[tinyasr::Word]) -> String {
    let mut out = String::new();
    let mut at_line_start = true;
    for word in words {
        let t = word.text.as_str();
        if t.is_empty() {
            continue;
        }
        if t.chars().all(|c| c == '\n') {
            if !out.is_empty() {
                while out.ends_with(' ') {
                    out.pop();
                }
                out.push_str(t);
            }
            at_line_start = true;
            continue;
        }
        if !at_line_start && !word.join {
            out.push(' ');
        }
        out.push_str(t);
        at_line_start = false;
    }
    out.trim().to_string()
}

pub fn transcribe_wav(
    wav: &[u8],
    language: DictationLanguage,
    custom_vocabulary: &str,
    unload_immediately: bool,
) -> Result<(String, u64), String> {
    transcribe_wav_in(
        &models_dir(),
        wav,
        language,
        custom_vocabulary,
        unload_immediately,
    )
}

fn transcribe_wav_in(
    dir: &Path,
    wav: &[u8],
    language: DictationLanguage,
    custom_vocabulary: &str,
    unload_immediately: bool,
) -> Result<(String, u64), String> {
    let installed = installed_packs_info(dir);
    if installed.is_empty() {
        return Err("No local TinyASR language pack is installed".to_string());
    }

    let pcm = decode_wav_pcm_f32(wav)?;
    if pcm.is_empty() {
        return Err("Audio recording is empty".to_string());
    }

    let mut state = engine_cell()
        .lock()
        .map_err(|_| "Local engine mutex poisoned".to_string())?;

    let (pack_id, lang_code) = match language.as_api_str() {
        Some(code) => find_pack_for_lang(&installed, code).ok_or_else(|| {
            format!(
                "No installed local model supports '{code}'. Download a matching pack in Settings."
            )
        })?,
        None => {
            let candidates = collect_unique_langs(&installed);
            if candidates.len() == 1 {
                (installed[0].id.clone(), candidates[0].clone())
            } else {
                let candidate_refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
                let detected = if dir.join(TINYLID_FILE).is_file() {
                    if state.loaded_lid.is_none() {
                        state.loaded_lid = Some(load_lid_from_dir(dir)?);
                    }
                    state
                        .loaded_lid
                        .as_mut()
                        .and_then(|lid| lid.detect(&pcm, &candidate_refs))
                        .map(|(lang, _p)| lang)
                } else {
                    None
                };

                if let Some(det) = detected {
                    find_pack_for_lang(&installed, &det)
                        .unwrap_or_else(|| (installed[0].id.clone(), candidates[0].clone()))
                } else {
                    (installed[0].id.clone(), candidates[0].clone())
                }
            }
        }
    };

    let needs_load = !state
        .loaded_pack
        .as_ref()
        .is_some_and(|(id, _)| id == &pack_id);
    if needs_load {
        let models = load_models_from_dir(dir, &pack_id)?;
        state.loaded_pack = Some((pack_id, models));
    }

    let text = {
        let (_, models) = state
            .loaded_pack
            .as_ref()
            .ok_or_else(|| "Local model failed to initialize".to_string())?;
        let mut tx = tinyasr::Transcription::new(models, &lang_code, tinyasr::DEFAULT_BEAM)?;
        let vocab = parse_custom_vocabulary(custom_vocabulary);
        if !vocab.is_empty() {
            let refs: Vec<&str> = vocab.iter().map(String::as_str).collect();
            tx.set_context_phrases(&refs, tinyasr::DEFAULT_CONTEXT_SCORE);
        }
        tx.push(&pcm);
        tx.finish();
        drop(pcm);
        let mut words = Vec::new();
        for piece in tx {
            words.extend(piece);
        }
        join_words(&words)
    };

    let (unloaded_pack, unloaded_lid) = if unload_immediately {
        (state.loaded_pack.take(), state.loaded_lid.take())
    } else {
        (None, None)
    };
    state.generation = state.generation.wrapping_add(1);
    let generation = state.generation;
    drop(state);
    drop(unloaded_pack);
    drop(unloaded_lid);
    reclaim_heap_memory();

    if text.is_empty() {
        return Err("TinyASR returned empty transcription".to_string());
    }
    Ok((text, generation))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::encode_wav_mono_16khz;

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "gnome-asr-local-{label}-{}-{nanos}",
            std::process::id()
        ))
    }

    #[test]
    fn bundled_manifest_parses_with_valid_hashes_and_mirrors() {
        let manifest: ModelManifest =
            serde_json::from_str(BUNDLED_MANIFEST_JSON).expect("parse bundled manifest");
        assert_eq!(manifest.schema_version, 1);
        assert_eq!(manifest.api_version, tinyasr::version());
        assert_eq!(manifest.core.len(), 3);
        assert_eq!(manifest.packs.len(), 37);
        assert_eq!(manifest.packs[0].id, RECOMMENDED_PACK_ID);
        assert!(total_language_count(&manifest) >= 70);

        for core in &manifest.core {
            assert_eq!(core.sha256.len(), 64, "core {}", core.id);
            assert!(core.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
            assert_eq!(core.urls.len(), 2, "core {}", core.id);
            assert!(core.urls[0].contains("huggingface.co"));
            assert!(core.urls[1].contains("raw.githubusercontent.com"));
        }
        for pack in &manifest.packs {
            assert_eq!(pack.sha256.len(), 64, "pack {}", pack.id);
            assert!(pack.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(!pack.langs.is_empty(), "pack {}", pack.id);
            assert_eq!(pack.urls.len(), 2, "pack {}", pack.id);
            assert!(pack.urls[0].contains("huggingface.co"));
            assert!(pack.urls[1].contains("raw.githubusercontent.com"));
        }
    }

    #[test]
    fn wav_decoder_roundtrips_pcm_and_handles_invalid_inputs() {
        let samples = [0i16, 16384, -16384, i16::MAX, i16::MIN];
        let wav = encode_wav_mono_16khz(&samples);
        let pcm = decode_wav_pcm_f32(&wav).expect("decode wav");
        assert_eq!(pcm.len(), samples.len());
        assert!((pcm[0] - 0.0).abs() < 1e-6);
        assert!((pcm[1] - 0.5).abs() < 1e-4);
        assert!((pcm[2] + 0.5).abs() < 1e-4);
        assert!(decode_wav_pcm_f32(b"not a wav").is_err());
        assert!(decode_wav_pcm_f32(&wav[..20]).is_err());
    }

    #[test]
    fn join_words_respects_join_flag_and_tinypar_newlines() {
        let w = |text: &str, join: bool| tinyasr::Word {
            text: text.to_string(),
            start: 0.0,
            end: 0.1,
            join,
        };
        let words = vec![
            w("Hello", false),
            w(",", true),
            w("world!", false),
            w("\n\n", true),
            w("Second", false),
            w("paragraph.", false),
            w("\n", true),
            w("Next", false),
            w("line.", false),
        ];
        assert_eq!(
            join_words(&words),
            "Hello, world!\n\nSecond paragraph.\nNext line."
        );
    }

    #[test]
    fn update_diff_detects_current_outdated_and_incompatible_api_versions() {
        let dir = unique_temp_dir("updates");
        fs::create_dir_all(&dir).expect("mkdir");

        let mut manifest: ModelManifest =
            serde_json::from_str(BUNDLED_MANIFEST_JSON).expect("manifest");
        let pack = manifest.packs[0].clone();
        fs::write(dir.join(&pack.filename), b"fake-tzf").expect("write pack");
        for core in &manifest.core {
            fs::write(dir.join(&core.filename), b"fake-core").expect("write core");
        }

        let mut index = InstalledIndex::default();
        index.files.insert(
            pack.filename.clone(),
            InstalledFile {
                sha256: pack.sha256.clone(),
                raw_size: 8,
            },
        );
        for core in &manifest.core {
            index.files.insert(
                core.filename.clone(),
                InstalledFile {
                    sha256: core.sha256.clone(),
                    raw_size: 9,
                },
            );
        }
        save_installed_index_in(&dir, &index).expect("save index");

        let ok_summary = compute_updates_in(&dir, &manifest);
        assert!(!ok_summary.has_updates());

        manifest.packs[0].sha256 = "0".repeat(64);
        let pack_outdated = compute_updates_in(&dir, &manifest);
        assert_eq!(pack_outdated.updatable_packs, vec![pack.id.clone()]);
        assert!(!pack_outdated.core_updatable);
        assert!(pack_outdated.has_updates());

        manifest.api_version = tinyasr::version() + 1;
        let app_needed = compute_updates_in(&dir, &manifest);
        assert!(app_needed.requires_app_update);
        assert!(app_needed.updatable_packs.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn worker_runs_on_dedicated_single_thread_and_trim_is_safe() {
        let (name_a, id_a) = run_blocking_on_worker(|| {
            let t = std::thread::current();
            (t.name().unwrap_or("").to_string(), t.id())
        })
        .expect("first worker call");
        let (name_b, id_b) = run_blocking_on_worker(|| {
            let t = std::thread::current();
            (t.name().unwrap_or("").to_string(), t.id())
        })
        .expect("second worker call");

        assert_eq!(name_a, "gnome-asr-local");
        assert_eq!(name_b, "gnome-asr-local");
        assert_eq!(id_a, id_b);
        assert_ne!(id_a, std::thread::current().id());
        reclaim_heap_memory();
    }
}
