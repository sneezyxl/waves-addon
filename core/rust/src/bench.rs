// Timing benchmark: for one song, on request, measures how loud Spotify's audio is
// in the vocal range (and in the bass range, for reference) 100 times a second.
// The page logs when each word lit up next to it and saves both to one file, so
// the karaoke timing can be checked against where the voice really is. No sound
// is kept: only two loudness numbers per 10 ms. Nothing runs outside a benchmark.

const RATE: usize = 48_000;
const HOP: usize = 480; // 10 ms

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
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

// Loudness per 10 ms in dB: (vocal 300-3000 Hz, bass below 150 Hz).
pub struct Meter { voice: [Biquad; 4], bass: [Biquad; 2], sums: (f32, f32), count: usize }
impl Default for Meter { fn default() -> Self { Self::new() } }
impl Meter {
    pub fn new() -> Self {
        Meter { voice: [Biquad::new(b'h', 300.0), Biquad::new(b'h', 300.0), Biquad::new(b'l', 3000.0), Biquad::new(b'l', 3000.0)],
            bass: [Biquad::new(b'l', 150.0), Biquad::new(b'l', 150.0)], sums: (0.0, 0.0), count: 0 }
    }
    pub fn feed(&mut self, samples: &[f32], out: &mut Vec<(i16, i16)>) {
        let db = |sum: f32| (10.0 * (sum / HOP as f32 + 1e-10).log10()).round().clamp(-100.0, 10.0) as i16;
        for &x in samples {
            let v = self.voice.iter_mut().fold(x, |s, f| f.run(s));
            let b = self.bass.iter_mut().fold(x, |s, f| f.run(s));
            self.sums.0 += v * v;
            self.sums.1 += b * b;
            self.count += 1;
            if self.count == HOP {
                out.push((db(self.sums.0), db(self.sums.1)));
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
        out[50]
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
    use super::{Meter, RATE};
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

    // Each report: loudness frames (vocal dB, bass dB) and how long ago the last one ended.
    pub struct Report { pub frames: Vec<(i16, i16)>, pub ago_ms: f64 }

    fn run(control: Receiver<bool>, report: impl Fn(Report)) {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        loop {
            // Wait for a benchmark to start.
            match control.recv() { Ok(true) => {}, Ok(false) => continue, Err(_) => return }
            let Some(stream) = spotify_pid().and_then(|pid| open(pid).ok()) else {
                report(Report { frames: vec![], ago_ms: -1.0 });
                continue;
            };
            let mut meter = Meter::new();
            let (mut frames, mut mono) = (vec![], vec![]);
            let mut last_qpc_end = 0u64;
            let mut sent = Instant::now();
            loop {
                match control.recv_timeout(Duration::from_millis(10)) {
                    Ok(false) | Err(RecvTimeoutError::Disconnected) => break,
                    _ => {}
                }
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
                    last_qpc_end = qpc + n as u64 * 10_000_000 / RATE as u64;
                } };
                if !ok { report(Report { frames: std::mem::take(&mut frames), ago_ms: -1.0 }); break; }
                if sent.elapsed() >= Duration::from_millis(250) && !frames.is_empty() {
                    sent = Instant::now();
                    let ago = (qpc_100ns().saturating_sub(last_qpc_end)) as f64 / 1e4;
                    report(Report { frames: std::mem::take(&mut frames), ago_ms: ago });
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
    Some(path)
}
