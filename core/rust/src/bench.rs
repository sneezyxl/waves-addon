// Timing benchmark: for one song, on request, measures how loud Spotify's audio is
// in the vocal range (and in the bass range, for reference) 100 times a second.
// The page logs when each word lit up next to it and saves both to one file, so
// the karaoke timing can be checked against where the voice really is. The sound
// itself is also kept for that one recording (16 kHz mono WAV next to the JSON, in
// %APPDATA%\Waves) so an offline aligner can find where each word starts. Nothing runs
// outside a benchmark and nothing leaves the PC.

const RATE: usize = 48_000;
const HOP: usize = 480; // 10 ms
// The benchmark's audio at 16 kHz (every 3 samples averaged), capped at 10 minutes.
const KEEP_RATE: u32 = 16_000;
const KEEP_MAX: usize = 10 * 60 * KEEP_RATE as usize;
static AUDIO: std::sync::Mutex<Vec<i16>> = std::sync::Mutex::new(Vec::new());
pub fn keep(samples: &[f32]) {
    let Ok(mut audio) = AUDIO.lock() else { return };
    for three in samples.chunks(3) {
        if audio.len() >= KEEP_MAX { return }
        let x = three.iter().sum::<f32>() / three.len() as f32;
        audio.push((x * 32767.0).clamp(-32768.0, 32767.0) as i16);
    }
}
fn take_audio() -> Vec<i16> { AUDIO.lock().map(|mut a| std::mem::take(&mut *a)).unwrap_or_default() }
fn wav(samples: &[i16]) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend(b"RIFF"); out.extend((36 + data).to_le_bytes()); out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes()); out.extend(1u16.to_le_bytes()); out.extend(1u16.to_le_bytes());
    out.extend(KEEP_RATE.to_le_bytes()); out.extend((KEEP_RATE * 2).to_le_bytes());
    out.extend(2u16.to_le_bytes()); out.extend(16u16.to_le_bytes());
    out.extend(b"data"); out.extend(data.to_le_bytes());
    for x in samples { out.extend(x.to_le_bytes()) }
    out
}

// RBJ biquad.
#[derive(Clone, Copy)]
struct Biquad { b: [f32; 3], a: [f32; 2], z: [f32; 2] }
impl Biquad {
    fn new(kind: u8, hz: f32) -> Self {
        let w = 2.0 * std::f32::consts::PI * hz / RATE as f32;
        let (s, c) = w.sin_cos();
        let alpha = s * std::f32::consts::FRAC_1_SQRT_2; // Butterworth, Q = 0.707
        let a0 = 1.0 + alpha;
        let (b0, b1, b2) = if kind == b'h' { ((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0) } else { ((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0) };
        Biquad { b: [b0 / a0, b1 / a0, b2 / a0], a: [-2.0 * c / a0, (1.0 - alpha) / a0], z: [0.0; 2] }
    }
    fn band(hz: f32, width: f32) -> Self {
        let w = 2.0 * std::f32::consts::PI * hz / RATE as f32;
        let alpha = w.sin() * width / (2.0 * hz);
        let gain = alpha / (1.0 + alpha);
        Self { b: [gain, 0.0, -gain], a: [-2.0*w.cos()/(1.0+alpha), (1.0-alpha)/(1.0+alpha)], z: [0.0; 2] }
    }
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

// Mel-spaced IIR filter bank, 160 Hz to 8 kHz. Flux is mean positive
// log-energy change across bands, not a vocal probability.
const N: usize = 12;
pub type Frame = (i16, i16, i16, [i16; N]);
pub struct Meter {
    bands: [Biquad; N], power: [f32; N], previous: Option<[i16; N]>,
    voice: [Biquad; 4], bass: [Biquad; 2], sums: (f32, f32), count: usize }
impl Default for Meter { fn default() -> Self { Self::new() } }
impl Meter {
    pub fn new() -> Self {
        let edge = |i: usize| 860.0 * (8700.0_f32/860.0).powf(i as f32/N as f32) - 700.0;
        Meter {
            bands: std::array::from_fn(|i| Biquad::band((edge(i)*edge(i+1)).sqrt(), edge(i+1)-edge(i))),
            power: [0.0; N], previous: None,
            voice: [Biquad::new(b'h', 300.0), Biquad::new(b'h', 300.0), Biquad::new(b'l', 3000.0), Biquad::new(b'l', 3000.0)],
            bass: [Biquad::new(b'l', 150.0), Biquad::new(b'l', 150.0)], sums: (0.0, 0.0), count: 0 }
    }
    pub fn feed(&mut self, samples: &[f32], out: &mut Vec<Frame>) {
        let db = |sum: f32| (10.0 * (sum / HOP as f32 + 1e-10).log10()).round().clamp(-100.0, 10.0) as i16;
        for &x in samples {
            let v = self.voice.iter_mut().fold(x, |s, f| f.run(s));
            let b = self.bass.iter_mut().fold(x, |s, f| f.run(s));
            self.sums.0 += v * v;
            self.sums.1 += b * b;
            for (filter, power) in self.bands.iter_mut().zip(&mut self.power) {
                let y = filter.run(x);
                *power += y*y;
            }
            self.count += 1;
            if self.count == HOP {
                let levels = self.power.map(db);
                let flux = self.previous.map_or(0, |prev| levels.iter().zip(prev)
                    .map(|(&v,p)| (v.max(-75)-p.max(-75)).max(0)).sum::<i16>() / N as i16);
                out.push((db(self.sums.0), db(self.sums.1), flux, levels));
                self.previous = Some(levels);
                self.power.fill(0.0);
                self.sums = (0.0, 0.0);
                self.count = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn level(hz: f32) -> (i16, i16) {
        let mut m = Meter::new();
        let mut out = vec![];
        let s: Vec<f32> = (0..RATE).map(|i| (2.0 * std::f32::consts::PI * hz * i as f32 / RATE as f32).sin() * 0.5).collect();
        m.feed(&s, &mut out);
        (out[50].0, out[50].1)
    }
    #[test]
    fn flux_is_continuous_across_chunks() {
        let mut m = Meter::new();
        let mut out = vec![];
        m.feed(&[0.0; HOP-1], &mut out);
        assert!(out.is_empty());
        m.feed(&[0.0], &mut out);
        let tone: Vec<_> = (0..HOP).map(|i| (i as f32 * 0.2).sin()).collect();
        m.feed(&tone, &mut out);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].2, 0);
        assert!(out[1].2 > 0);
    }
    #[test]
    fn bands_separate_voice_from_bass() {
        let (v, b) = level(1000.0);
        assert!(v > -12 && b < -40, "1 kHz: {v} {b}");
        let (v, b) = level(60.0);
        assert!(v < -40 && b > -12, "60 Hz: {v} {b}");
        let (v, _) = level(8000.0);
        assert!(v < -25, "8 kHz: {v}");
    }
}

#[cfg(windows)]
mod capture {
    use super::{Frame, Meter, RATE};
    use std::{sync::mpsc::{sync_channel, Receiver, SyncSender, RecvTimeoutError}, time::{Duration, Instant}};
    use windows::{
        core::{implement, Interface, IUnknown, HRESULT, PROPVARIANT},
        Win32::{
            Foundation::CloseHandle,
            Media::Audio::*,
            System::{
                Com::{CoInitializeEx, COINIT_MULTITHREADED},
                Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS},
                Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
            },
        },
    };

    // The top Spotify.exe; its helpers render through it, and the loopback
    // includes the whole process tree.
    fn spotify_pid() -> Option<u32> {
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
            let mut all = vec![];
            let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut ok = Process32FirstW(snap, &mut entry).is_ok();
            while ok {
                let len = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(260);
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                if name.eq_ignore_ascii_case("Spotify.exe") { all.push((entry.th32ProcessID, entry.th32ParentProcessID)); }
                ok = Process32NextW(snap, &mut entry).is_ok();
            }
            let _ = CloseHandle(snap);
            all.iter().find(|(_, parent)| !all.iter().any(|(pid, _)| pid == parent)).map(|(pid, _)| *pid)
        }
    }

    #[implement(IActivateAudioInterfaceCompletionHandler)]
    struct Done(SyncSender<()>);
    impl IActivateAudioInterfaceCompletionHandler_Impl for Done_Impl {
        fn ActivateCompleted(&self, _: Option<&IActivateAudioInterfaceAsyncOperation>) -> windows::core::Result<()> {
            let _ = self.0.try_send(());
            Ok(())
        }
    }

    // PROPVARIANT holding a VT_BLOB. Built by hand so nothing tries to free the
    // blob, which lives on this stack frame.
    #[repr(C)]
    struct BlobVariant { vt: u16, reserved: [u16; 3], size: u32, data: *const u8 }

    fn qpc_100ns() -> u64 {
        let (mut now, mut freq) = (0i64, 0i64);
        unsafe { let _ = QueryPerformanceCounter(&mut now); let _ = QueryPerformanceFrequency(&mut freq); }
        (now as f64 * 1e7 / freq.max(1) as f64) as u64
    }

    struct Stream { client: IAudioClient, capture: IAudioCaptureClient }
    impl Drop for Stream { fn drop(&mut self) { unsafe { let _ = self.client.Stop(); } } }

    fn open(pid: u32) -> windows::core::Result<Stream> {
        unsafe {
            let params = AUDIOCLIENT_ACTIVATION_PARAMS {
                ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
                Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                    ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                        TargetProcessId: pid,
                        ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
                    },
                },
            };
            let variant = BlobVariant {
                vt: 65, // VT_BLOB
                reserved: [0; 3],
                size: std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                data: &params as *const _ as *const u8,
            };
            let (tx, rx) = sync_channel(1);
            let handler: IActivateAudioInterfaceCompletionHandler = Done(tx).into();
            let op = ActivateAudioInterfaceAsync(
                VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID,
                Some(&variant as *const BlobVariant as *const PROPVARIANT), &handler)?;
            rx.recv_timeout(Duration::from_secs(3)).map_err(|_| windows::core::Error::from(HRESULT(0x8000_000Au32 as i32)))?;
            let mut result = HRESULT(0);
            let mut unknown: Option<IUnknown> = None;
            op.GetActivateResult(&mut result, &mut unknown)?;
            result.ok()?;
            let client: IAudioClient = unknown.ok_or_else(|| windows::core::Error::from(HRESULT(0x8000_4005u32 as i32)))?.cast()?;
            // 16-bit stereo at 48 kHz; Windows converts from Spotify's own format.
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16, nChannels: 2, nSamplesPerSec: RATE as u32,
                nAvgBytesPerSec: RATE as u32 * 4, nBlockAlign: 4, wBitsPerSample: 16, cbSize: 0,
            };
            client.Initialize(AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                200_000, 0, &format, None)?;
            let capture: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            Ok(Stream { client, capture })
        }
    }

    // Each report: loudness frames (vocal dB, bass dB), how long ago the last one ended,
    // and how long ago each tap-along key press happened.
    pub struct Report { pub frames: Vec<Frame>, pub ago_ms: f64, pub taps_ago_ms: Vec<f64>, pub first_frame: u64 }

    // Tap-along keys are read here, whatever window has focus (a game, Spotify, or Waves
    // in click-through), only while a benchmark records. Nothing is blocked or changed.
    // Any key counts except modifiers, Tab, Escape, mouse buttons and Ctrl/Alt/Win combos.
    struct Keys([bool; 256]);
    impl Keys {
        fn pressed(&mut self) -> bool {
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
            let down = |vk: usize| unsafe { GetAsyncKeyState(vk as i32) as u16 & 0x8000 != 0 };
            let chord = [0x11, 0x12, 0x5B, 0x5C].iter().any(|&vk| down(vk));
            let mut hit = false;
            for vk in 0x08..0xFF {
                if matches!(vk, 0x09 | 0x10..=0x12 | 0x14 | 0x1B | 0x5B | 0x5C | 0x90 | 0x91 | 0xA0..=0xA5) { continue }
                let now = down(vk);
                if now && !self.0[vk] && !chord { hit = true }
                self.0[vk] = now;
            }
            hit
        }
    }

    fn run(control: Receiver<bool>, report: impl Fn(Report)) {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        loop {
            // Wait for a benchmark to start.
            match control.recv() { Ok(true) => {}, Ok(false) => continue, Err(_) => return }
            let Some(stream) = spotify_pid().and_then(|pid| open(pid).ok()) else {
                report(Report { frames: vec![], ago_ms: -1.0, taps_ago_ms: vec![], first_frame: 0 });
                continue;
            };
            let _ = super::take_audio();
            let mut meter = Meter::new();
            let mut frame_count = 0u64;
            let (mut frames, mut mono) = (vec![], vec![]);
            let mut last_qpc_end = 0u64;
            let mut sent = Instant::now();
            let mut keys = Keys([false; 256]);
            keys.pressed();
            let mut taps: Vec<u64> = vec![];
            loop {
                match control.recv_timeout(Duration::from_millis(5)) {
                    Ok(false) | Err(RecvTimeoutError::Disconnected) => break,
                    _ => {}
                }
                if keys.pressed() { taps.push(qpc_100ns()) }
                let ok = unsafe { loop {
                    match stream.capture.GetNextPacketSize() { Ok(0) => break true, Ok(_) => {}, Err(_) => break false }
                    let (mut data, mut n, mut flags, mut qpc) = (std::ptr::null_mut(), 0u32, 0u32, 0u64);
                    if stream.capture.GetBuffer(&mut data, &mut n, &mut flags, None, Some(&mut qpc)).is_err() { break false; }
                    mono.clear();
                    if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                        mono.resize(n as usize, 0.0);
                    } else {
                        let samples = std::slice::from_raw_parts(data as *const i16, n as usize * 2);
                        mono.extend(samples.chunks_exact(2).map(|lr| (lr[0] as f32 + lr[1] as f32) / 65536.0));
                    }
                    let _ = stream.capture.ReleaseBuffer(n);
                    meter.feed(&mono, &mut frames);
                    super::keep(&mono);
                    last_qpc_end = qpc + n as u64 * 10_000_000 / RATE as u64;
                } };
                if !ok { report(Report { frames: std::mem::take(&mut frames), ago_ms: -1.0, taps_ago_ms: vec![], first_frame: 0 }); break; }
                if sent.elapsed() >= Duration::from_millis(250) && !frames.is_empty() {
                    sent = Instant::now();
                    let now = qpc_100ns();
                    let ago = (now.saturating_sub(last_qpc_end)) as f64 / 1e4;
                    let taps_ago_ms = taps.drain(..).map(|t| now.saturating_sub(t) as f64 / 1e4).collect();
                    let first_frame = frame_count;
                    frame_count += frames.len() as u64;
                    report(Report { frames: std::mem::take(&mut frames), ago_ms: ago, taps_ago_ms, first_frame });
                }
            }
        }
    }

    pub fn start(report: impl Fn(Report) + Send + 'static) -> SyncSender<bool> {
        let (tx, rx) = sync_channel(8);
        std::thread::spawn(move || run(rx, report));
        tx
    }
}
#[cfg(windows)]
pub use capture::{start, Report};

// Saves the page's benchmark JSON next to Waves' other files and returns the path.
pub fn save(json: &str) -> Option<std::path::PathBuf> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let dir = std::path::PathBuf::from(std::env::var_os("APPDATA")?).join("Waves");
    std::fs::create_dir_all(&dir).ok()?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    let path = dir.join(format!("timing-benchmark-{stamp}.json"));
    std::fs::write(&path, serde_json::to_vec(&value).ok()?).ok()?;
    let audio = take_audio();
    if !audio.is_empty() { let _ = std::fs::write(path.with_extension("wav"), wav(&audio)); }
    if value["plan"].is_object() {
        let mut plans = cache();
        plans.retain(|p| p["key"] != value["plan"]["key"]);
        plans.insert(0, value["plan"].clone());
        plans.truncate(12);
        let _ = std::fs::write(dir.join("timing-cache-v2.json"), serde_json::to_vec(&plans).ok()?);
    }
    Some(path)
}

pub fn cache() -> Vec<serde_json::Value> {
    let Some(root) = std::env::var_os("APPDATA") else { return vec![] };
    let path = std::path::PathBuf::from(root).join("Waves").join("timing-cache-v2.json");
    if !path.metadata().is_ok_and(|m| m.len() < 4_000_000) { return vec![] }
    std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}
