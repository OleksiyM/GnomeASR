use std::ffi::{CStr, c_char, c_int, c_void};
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::{self, JoinHandle};

pub const SAMPLE_RATE: u32 = 16_000;
pub const CHANNELS: u16 = 1;
pub const BITS_PER_SAMPLE: u16 = 16;
pub const MIN_VALID_SAMPLES: usize = 2_400; // 0.15s at 16 kHz

const CHUNK_SAMPLES: usize = 800; // 50 ms at 16 kHz
const PA_STREAM_RECORD: c_int = 2;
const PA_SAMPLE_S16LE: c_int = 3;

#[repr(C)]
struct PaSampleSpec {
    format: c_int,
    rate: u32,
    channels: u8,
}

#[repr(C)]
struct PaBufferAttr {
    maxlength: u32,
    tlength: u32,
    prebuf: u32,
    minreq: u32,
    fragsize: u32,
}

type FnPaSimpleNew = unsafe extern "C" fn(
    server: *const c_char,
    name: *const c_char,
    dir: c_int,
    dev: *const c_char,
    stream_name: *const c_char,
    ss: *const PaSampleSpec,
    map: *const c_void,
    attr: *const PaBufferAttr,
    error: *mut c_int,
) -> *mut c_void;

type FnPaSimpleRead = unsafe extern "C" fn(
    s: *mut c_void,
    data: *mut c_void,
    bytes: usize,
    error: *mut c_int,
) -> c_int;

type FnPaSimpleFree = unsafe extern "C" fn(s: *mut c_void);
type FnPaStrerror = unsafe extern "C" fn(error: c_int) -> *const c_char;

struct PulseSimpleLib {
    handle: *mut c_void,
    simple_new: FnPaSimpleNew,
    simple_read: FnPaSimpleRead,
    simple_free: FnPaSimpleFree,
    simple_strerror: Option<FnPaStrerror>,
}

// Function pointers loaded from libpulse-simple.so.0 are process-global symbols.
unsafe impl Send for PulseSimpleLib {}

impl PulseSimpleLib {
    fn open() -> Option<Self> {
        unsafe {
            let handle = libc::dlopen(
                c"libpulse-simple.so.0".as_ptr(),
                libc::RTLD_LAZY | libc::RTLD_LOCAL,
            );
            if handle.is_null() {
                return None;
            }

            let sym_new = libc::dlsym(handle, c"pa_simple_new".as_ptr());
            let sym_read = libc::dlsym(handle, c"pa_simple_read".as_ptr());
            let sym_free = libc::dlsym(handle, c"pa_simple_free".as_ptr());
            let sym_err = libc::dlsym(handle, c"pa_strerror".as_ptr());

            if sym_new.is_null() || sym_read.is_null() || sym_free.is_null() {
                libc::dlclose(handle);
                return None;
            }

            let simple_strerror = (!sym_err.is_null())
                .then(|| std::mem::transmute::<*mut c_void, FnPaStrerror>(sym_err));

            Some(Self {
                handle,
                simple_new: std::mem::transmute::<*mut c_void, FnPaSimpleNew>(sym_new),
                simple_read: std::mem::transmute::<*mut c_void, FnPaSimpleRead>(sym_read),
                simple_free: std::mem::transmute::<*mut c_void, FnPaSimpleFree>(sym_free),
                simple_strerror,
            })
        }
    }

    fn error_string(&self, err: c_int) -> String {
        if let Some(strerror) = self.simple_strerror {
            unsafe {
                let ptr = strerror(err);
                if !ptr.is_null() {
                    return CStr::from_ptr(ptr).to_string_lossy().into_owned();
                }
            }
        }
        format!("Pulse error {err}")
    }
}

impl Drop for PulseSimpleLib {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                libc::dlclose(self.handle);
            }
        }
    }
}

struct PulseStream(*mut c_void);
unsafe impl Send for PulseStream {}

pub struct AudioCapture {
    stop_flag: Arc<AtomicBool>,
    level_bits: Arc<AtomicU32>,
    worker: Option<JoinHandle<Result<Vec<i16>, String>>>,
    fallback_child: Arc<std::sync::Mutex<Option<Child>>>,
}

impl AudioCapture {
    pub fn start(max_secs: u32) -> Result<Self, String> {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let level_bits = Arc::new(AtomicU32::new(0.0f32.to_bits()));
        let fallback_child = Arc::new(std::sync::Mutex::new(None));
        let max_samples = (max_secs as usize).saturating_mul(SAMPLE_RATE as usize);

        if let Some(lib) = PulseSimpleLib::open() {
            let spec = PaSampleSpec {
                format: PA_SAMPLE_S16LE,
                rate: SAMPLE_RATE,
                channels: CHANNELS as u8,
            };
            let attr = PaBufferAttr {
                maxlength: u32::MAX,
                tlength: u32::MAX,
                prebuf: u32::MAX,
                minreq: u32::MAX,
                fragsize: (CHUNK_SAMPLES * 2) as u32,
            };
            let mut err: c_int = 0;
            let raw_stream = unsafe {
                (lib.simple_new)(
                    std::ptr::null(),
                    c"GnomeASR".as_ptr(),
                    PA_STREAM_RECORD,
                    std::ptr::null(),
                    c"Voice Dictation".as_ptr(),
                    &spec,
                    std::ptr::null(),
                    &attr,
                    &mut err,
                )
            };
            if raw_stream.is_null() {
                return Err(lib.error_string(err));
            }
            let stream = PulseStream(raw_stream);

            let stop_clone = stop_flag.clone();
            let level_clone = level_bits.clone();
            let worker = thread::spawn(move || {
                // Keep `stream` wrapped so it is always freed even on early exit.
                let stream = stream;
                let mut samples = Vec::with_capacity(SAMPLE_RATE as usize * 15);
                let mut chunk = vec![0i16; CHUNK_SAMPLES];
                let byte_len = chunk.len() * std::mem::size_of::<i16>();
                let mut read_err: c_int = 0;

                while !stop_clone.load(Ordering::Relaxed) && samples.len() < max_samples {
                    let rc = unsafe {
                        (lib.simple_read)(
                            stream.0,
                            chunk.as_mut_ptr().cast::<c_void>(),
                            byte_len,
                            &mut read_err,
                        )
                    };
                    if rc < 0 {
                        unsafe { (lib.simple_free)(stream.0) };
                        return Err(lib.error_string(read_err));
                    }
                    let level = compute_audio_level(&chunk);
                    level_clone.store(level.to_bits(), Ordering::Relaxed);
                    let remaining = max_samples - samples.len();
                    let take = remaining.min(chunk.len());
                    samples.extend_from_slice(&chunk[..take]);
                }

                unsafe { (lib.simple_free)(stream.0) };
                Ok(samples)
            });

            return Ok(Self {
                stop_flag,
                level_bits,
                worker: Some(worker),
                fallback_child,
            });
        }

        // Fallback: stream raw 16 kHz mono s16le from pw-record stdout directly into RAM.
        let mut child = Command::new("pw-record")
            .args(["--raw", "--rate=16000", "--channels=1", "--format=s16", "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Failed to start pw-record: {e}"))?;

        let mut stdout = child
            .stdout
            .take()
            .ok_or_else(|| "pw-record stdout unavailable".to_string())?;
        if let Ok(mut guard) = fallback_child.lock() {
            *guard = Some(child);
        }

        let stop_clone = stop_flag.clone();
        let level_clone = level_bits.clone();
        let child_clone = fallback_child.clone();

        let worker = thread::spawn(move || {
            let mut samples = Vec::with_capacity(SAMPLE_RATE as usize * 15);
            let mut raw = [0u8; CHUNK_SAMPLES * 2];
            let mut chunk = Vec::with_capacity(CHUNK_SAMPLES);

            while !stop_clone.load(Ordering::Relaxed) && samples.len() < max_samples {
                match stdout.read_exact(&mut raw) {
                    Ok(()) => {
                        chunk.clear();
                        for pair in raw.as_chunks::<2>().0 {
                            chunk.push(i16::from_le_bytes([pair[0], pair[1]]));
                        }
                        let level = compute_audio_level(&chunk);
                        level_clone.store(level.to_bits(), Ordering::Relaxed);
                        let remaining = max_samples - samples.len();
                        let take = remaining.min(chunk.len());
                        samples.extend_from_slice(&chunk[..take]);
                    }
                    Err(e) if stop_clone.load(Ordering::Relaxed) => {
                        let _ = e;
                        break;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
                    Err(e) => return Err(format!("Audio stream read failed: {e}")),
                }
            }

            if let Ok(mut guard) = child_clone.lock()
                && let Some(mut c) = guard.take()
            {
                let _ = c.kill();
                let _ = c.wait();
            }
            Ok(samples)
        });

        Ok(Self {
            stop_flag,
            level_bits,
            worker: Some(worker),
            fallback_child,
        })
    }

    pub fn current_level(&self) -> f32 {
        f32::from_bits(self.level_bits.load(Ordering::Relaxed))
    }

    pub fn stop(mut self) -> Result<Vec<i16>, String> {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Ok(mut guard) = self.fallback_child.lock()
            && let Some(mut child) = guard.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(worker) = self.worker.take() {
            return worker
                .join()
                .map_err(|_| "Audio capture thread panicked".to_string())?;
        }
        Ok(Vec::new())
    }
}

impl Drop for AudioCapture {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Ok(mut guard) = self.fallback_child.lock()
            && let Some(mut child) = guard.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub fn compute_audio_level(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples
        .iter()
        .map(|&s| {
            let v = s as f64 / 32768.0;
            v * v
        })
        .sum();
    let rms = (sum_sq / samples.len() as f64).sqrt();
    if rms <= 1e-6 {
        return 0.0;
    }
    let db = 20.0 * rms.log10();
    let min_db = -55.0;
    let max_db = -6.0;
    ((db - min_db) / (max_db - min_db)).clamp(0.0, 1.0) as f32
}

pub fn encode_wav_mono_16khz(samples: &[i16]) -> Vec<u8> {
    let data_bytes = std::mem::size_of_val(samples) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let byte_rate = SAMPLE_RATE * u32::from(CHANNELS) * u32::from(BITS_PER_SAMPLE / 8);
    let block_align = CHANNELS * (BITS_PER_SAMPLE / 8);

    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    out.extend_from_slice(&CHANNELS.to_le_bytes());
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&BITS_PER_SAMPLE.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());

    for &sample in samples {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_encoder_produces_spec_compliant_riff_pcm_header_and_payload() {
        let empty = encode_wav_mono_16khz(&[]);
        assert_eq!(empty.len(), 44);
        assert_eq!(&empty[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(empty[4..8].try_into().unwrap()), 36);
        assert_eq!(&empty[8..16], b"WAVEfmt ");
        assert_eq!(u16::from_le_bytes(empty[20..22].try_into().unwrap()), 1);
        assert_eq!(u16::from_le_bytes(empty[22..24].try_into().unwrap()), 1);
        assert_eq!(
            u32::from_le_bytes(empty[24..28].try_into().unwrap()),
            16_000
        );
        assert_eq!(
            u32::from_le_bytes(empty[28..32].try_into().unwrap()),
            32_000
        );
        assert_eq!(u16::from_le_bytes(empty[34..36].try_into().unwrap()), 16);
        assert_eq!(&empty[36..40], b"data");
        assert_eq!(u32::from_le_bytes(empty[40..44].try_into().unwrap()), 0);

        let samples = [0i16, 1234, -5678, i16::MAX, i16::MIN];
        let wav = encode_wav_mono_16khz(&samples);
        assert_eq!(wav.len(), 44 + samples.len() * 2);
        assert_eq!(u32::from_le_bytes(wav[4..8].try_into().unwrap()), 46);
        assert_eq!(u32::from_le_bytes(wav[40..44].try_into().unwrap()), 10);
        assert_eq!(i16::from_le_bytes(wav[44..46].try_into().unwrap()), 0);
        assert_eq!(i16::from_le_bytes(wav[46..48].try_into().unwrap()), 1234);
        assert_eq!(i16::from_le_bytes(wav[48..50].try_into().unwrap()), -5678);
        assert_eq!(
            i16::from_le_bytes(wav[50..52].try_into().unwrap()),
            i16::MAX
        );
        assert_eq!(
            i16::from_le_bytes(wav[52..54].try_into().unwrap()),
            i16::MIN
        );
    }

    #[test]
    fn audio_level_maps_silence_mid_and_peak_amplitudes_monotonically() {
        assert_eq!(compute_audio_level(&[]), 0.0);
        assert_eq!(compute_audio_level(&[0; 256]), 0.0);

        let quiet = compute_audio_level(&[200i16; 256]);
        let medium = compute_audio_level(&[2500i16; 256]);
        let loud = compute_audio_level(&[15000i16; 256]);
        let peak = compute_audio_level(&[i16::MAX; 256]);

        assert!(quiet > 0.0 && quiet < medium);
        assert!(medium < loud);
        assert!(loud < peak);
        assert!((peak - 1.0).abs() < 1e-4);
    }

    #[test]
    fn pulse_simple_lib_opens_when_shared_library_is_present() {
        let present = unsafe {
            let handle = libc::dlopen(
                c"libpulse-simple.so.0".as_ptr(),
                libc::RTLD_LAZY | libc::RTLD_LOCAL,
            );
            if handle.is_null() {
                false
            } else {
                libc::dlclose(handle);
                true
            }
        };
        if !present {
            return;
        }

        let lib = PulseSimpleLib::open().expect("libpulse-simple.so.0 should open when installed");
        assert!(lib.simple_strerror.is_some());
        assert!(!lib.error_string(0).is_empty());
    }
}
