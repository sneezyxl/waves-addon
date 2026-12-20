// Listens to Spotify's own audio (nothing else on the PC) while karaoke lyrics
// show, and reports when a sung syllable starts and whether the voice is still
// holding a note. The page uses that to start each word when it is actually
// sung and to wait on long held syllables. Only Windows' per-app loopback is
// used: no new libraries, no files, nothing leaves the PC.

// ---- Detector: plain math, testable anywhere ----

pub const RATE: usize = 48_000;
const N: usize = 2048; // ~43 ms window
const HOP: usize = 480; // 10 ms
const SHORT: usize = 512; // ~11 ms window for onset timing
const HISTORY: usize = 50; // 0.5 s of flux for the adaptive threshold
const REFRACTORY: u64 = 8; // hops between onsets (80 ms)
// A sung tone wobbles from hop to hop in a short window. Compare against the
// loudest of the last few hops so only new sound counts.
const LOOKBACK: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind { Onset, VoiceOn, VoiceOff }

// `at` is the sample index (from the start of listening) where it happened.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Event { pub kind: Kind, pub at: u64 }

fn fft(re: &mut [f32], im: &mut [f32], inverse: bool) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 { j ^= bit; bit >>= 1; }
        j |= bit;
        if i < j { re.swap(i, j); im.swap(i, j); }
    }
    let mut len = 2;
    while len <= n {
        let angle = if inverse { 2.0 } else { -2.0 } * std::f32::consts::PI / len as f32;
        let (wr, wi) = (angle.cos(), angle.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * cr - im[b] * ci;
                let ti = re[b] * ci + im[b] * cr;
                re[b] = re[a] - tr; im[b] = im[a] - ti;
                re[a] += tr; im[a] += ti;
                let next = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = next;
            }
        }
        len <<= 1;
    }
}

fn bin(hz: f32) -> usize { (hz * N as f32 / RATE as f32).round() as usize }

pub struct Detector {
    ring: Vec<f32>,
    filled: u64, // samples received
    next_hop: u64,
    window: Vec<f32>,
    short_window: Vec<f32>,
    energies: [f32; 3], // short-window vocal energy, oldest first
    window_ac: Vec<f32>, // the window's own autocorrelation, to undo its taper
    prev: Vec<Vec<f32>>, // short-window levels of the last few hops
    flux: Vec<f32>,
    // The last two hops waiting for peak picking: (flux, voiced-ish, energy ok, at).
    pending: [(f32, f32, bool, bool, u64); 2], // (flux, harmonic, loud, rising, at)
    hop: u64,
    // A peak waiting for the pitch window to confirm a voice: (at, last hop to confirm).
    candidate: Option<(u64, u64)>,
    last_onset: u64,
    peak: f32,
    voiced: bool,
    streak: u32,
    re: Vec<f32>, im: Vec<f32>,
}

impl Default for Detector { fn default() -> Self { Self::new() } }

impl Detector {
    pub fn new() -> Self {
        let window: Vec<f32> = (0..N).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / N as f32).cos()).collect();
        let mut re = vec![0.0; N * 2];
        let mut im = vec![0.0; N * 2];
        re[..N].copy_from_slice(&window);
        fft(&mut re, &mut im, false);
        for i in 0..N * 2 { re[i] = re[i] * re[i] + im[i] * im[i]; im[i] = 0.0; }
        fft(&mut re, &mut im, true);
        let window_ac = re[..N].iter().map(|v| v / re[0]).collect();
        Detector {
            ring: vec![0.0; N], filled: 0, next_hop: N as u64, window, window_ac,
            short_window: (0..SHORT).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / SHORT as f32).cos()).collect(),
            energies: [0.0; 3],
            prev: vec![vec![0.0; SHORT / 2]; LOOKBACK], flux: Vec::with_capacity(HISTORY),
            pending: [(0.0, 0.0, false, false, 0); 2], hop: 0, candidate: None, last_onset: 0, peak: 1e-4,
            voiced: false, streak: 0, re: vec![0.0; N], im: vec![0.0; N],
        }
    }

    // Mono samples in -1..1.
    pub fn feed(&mut self, samples: &[f32], out: &mut Vec<Event>) {
        for &s in samples {
            self.ring[(self.filled % N as u64) as usize] = s;
            self.filled += 1;
            if self.filled == self.next_hop {
                self.next_hop += HOP as u64;
                self.analyze(out);
            }
        }
    }

    fn analyze(&mut self, out: &mut Vec<Event>) {
        let start = self.filled as usize; // oldest sample sits at filled % N
        for i in 0..N {
            self.re[i] = self.ring[(start + i) % N] * self.window[i];
            self.im[i] = 0.0;
        }
        fft(&mut self.re, &mut self.im, false);
        let (hlo, hhi) = (bin(150.0), bin(3000.0));
        let mut energy = 0.0;
        let mut power = vec![0.0f32; N];
        for k in 1..N / 2 {
            let p = self.re[k] * self.re[k] + self.im[k] * self.im[k];
            if (bin(200.0)..=bin(4000.0)).contains(&k) { energy += p; }
            if (hlo..=hhi).contains(&k) { power[k] = p; power[N - k] = p; }
        }
        // Onset timing uses only the newest ~11 ms, so a syllable is placed where
        // it starts rather than somewhere inside the long pitch window.
        let mut sre = vec![0.0f32; SHORT];
        let mut sim = vec![0.0f32; SHORT];
        for i in 0..SHORT { sre[i] = self.ring[(start + N - SHORT + i) % N] * self.short_window[i]; }
        fft(&mut sre, &mut sim, false);
        let (lo, hi) = (bin(200.0) * SHORT / N, bin(4000.0) * SHORT / N);
        let mut flux = 0.0;
        let mut short_energy = 0.0;
        for k in lo..=hi {
            let p = sre[k] * sre[k] + sim[k] * sim[k];
            short_energy += p;
            let level = (1.0 + 1000.0 * p.sqrt() / SHORT as f32).ln();
            let before = self.prev.iter().map(|p| p[k]).fold(0.0, f32::max);
            flux += (level - before).max(0.0);
            self.prev[(self.hop as usize) % LOOKBACK][k] = level;
        }
        flux /= (hi - lo + 1) as f32;
        // Periodicity: autocorrelation of the band-limited spectrum. Removing the
        // lows ignores the 808's sub and kick; a voice keeps its pitch through its
        // harmonics. Hats, snares and noise have none.
        self.re.copy_from_slice(&power);
        self.im.iter_mut().for_each(|v| *v = 0.0);
        fft(&mut self.re, &mut self.im, true);
        let mut harmonic = 0.0f32;
        if self.re[0] > 0.0 {
            for lag in RATE / 700..RATE / 90 {
                let r = self.re[lag] / self.re[0] / self.window_ac[lag].max(0.05);
                harmonic = harmonic.max(r);
            }
        }
        // Loudness gate relative to the recent loudest moment, so quiet tails
        // and the gaps between words don't count.
        let rms = (energy / N as f32).sqrt();
        self.peak = (self.peak * 0.9995).max(rms).max(1e-4);
        let loud = rms > self.peak * 0.12 && rms > 2e-4;

        let at = self.filled - SHORT as u64 / 2; // centre of the short window
        // Syllables start with energy rising; a note being cut off can also
        // flick the spectrum, but its energy falls.
        let rising = short_energy > self.energies.iter().fold(0.0, |a: f32, b| a.max(*b)) * 1.5;
        self.energies = [self.energies[1], self.energies[2], short_energy];
        // Voiced state with hysteresis.
        let on = loud && harmonic > 0.55;
        let off = !loud || harmonic < 0.35;
        if !self.voiced && on { self.streak += 1; if self.streak >= 2 { self.voiced = true; self.streak = 0; out.push(Event { kind: Kind::VoiceOn, at }); } }
        else if self.voiced && off { self.streak += 1; if self.streak >= 4 { self.voiced = false; self.streak = 0; out.push(Event { kind: Kind::VoiceOff, at }); } }
        else { self.streak = 0; }

        // Peak picking one hop late: the middle of three hops must stand out.
        let [(f2, ..), (f1, h1, l1, r1, a1)] = self.pending;
        let threshold = if self.flux.len() < 10 { f32::MAX } else {
            let mut sorted = self.flux.clone();
            sorted.sort_by(|a, b| a.total_cmp(b));
            let median = sorted[sorted.len() / 2];
            let mut dev: Vec<f32> = sorted.iter().map(|v| (v - median).abs()).collect();
            dev.sort_by(|a, b| a.total_cmp(b));
            (median + 3.0 * dev[dev.len() / 2]).max(0.08)
        };
        if f1 > threshold && f1 > f2 && f1 >= flux && r1 && (l1 || loud)
            && self.hop - self.last_onset > REFRACTORY {
            self.last_onset = self.hop;
            self.candidate = Some((a1, self.hop + 3));
        }
        // The long pitch window needs a few hops to fill with the new sound. The
        // onset keeps its own early time; only the decision waits (~30 ms).
        if let Some((when, deadline)) = self.candidate {
            if h1.max(harmonic) > 0.45 {
                out.push(Event { kind: Kind::Onset, at: when });
                self.candidate = None;
            } else if self.hop >= deadline {
                self.candidate = None;
            }
        }
        self.pending = [self.pending[1], (flux, harmonic, loud, rising, at)];
        if self.flux.len() == HISTORY { self.flux.remove(0); }
        self.flux.push(flux);
        self.hop += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice(t: f32, f0: f32) -> f32 {
        (1..12).map(|h| (2.0 * std::f32::consts::PI * f0 * h as f32 * t).sin() / h as f32).sum::<f32>() * 0.15
    }
    fn noise(seed: &mut u32) -> f32 {
        *seed ^= *seed << 13; *seed ^= *seed >> 17; *seed ^= *seed << 5;
        (*seed as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
    fn run(signal: impl Fn(usize) -> f32, seconds: f32) -> Vec<Event> {
        let mut d = Detector::new();
        let mut out = vec![];
        let samples: Vec<f32> = (0..(seconds * RATE as f32) as usize).map(signal).collect();
        for chunk in samples.chunks(480) { d.feed(chunk, &mut out); }
        out
    }
    fn onsets(events: &[Event]) -> Vec<f32> {
        events.iter().filter(|e| e.kind == Kind::Onset).map(|e| e.at as f32 / RATE as f32).collect()
    }

    #[test]
    fn sung_syllables_are_found_on_time() {
        // Syllables at 0.5, 0.8, 1.1 s (250 ms each), then a held note 1.6..3.6 s.
        let starts = [0.5f32, 0.8, 1.1];
        let events = run(|i| {
            let t = i as f32 / RATE as f32;
            let pitch = [140.0, 165.0, 150.0, 130.0];
            for (k, s) in starts.iter().enumerate() {
                if t >= *s && t < s + 0.25 { return voice(t, pitch[k]); }
            }
            if (1.6..3.6).contains(&t) { return voice(t, pitch[3]); }
            0.0
        }, 4.0);
        let found = onsets(&events);
        let expected = [0.5f32, 0.8, 1.1, 1.6];
        assert_eq!(found.len(), expected.len(), "{found:?}");
        for (f, e) in found.iter().zip(expected) {
            assert!((f - e).abs() < 0.03, "onset {f} vs {e}: {found:?}");
        }
        // The held note stays voiced the whole time.
        let on = events.iter().filter(|e| e.kind != Kind::Onset && e.at > (1.55 * RATE as f32) as u64)
            .map(|e| (e.kind, e.at as f32 / RATE as f32)).collect::<Vec<_>>();
        assert_eq!(on.len(), 2, "{on:?}");
        assert_eq!(on[0].0, Kind::VoiceOn);
        assert!(on[1].0 == Kind::VoiceOff && on[1].1 > 3.5, "{on:?}");
    }

    #[test]
    fn drums_and_noise_are_not_syllables() {
        let mut seed = 7u32;
        let hits: Vec<f32> = (0..16).map(|i| 0.25 * i as f32).collect();
        let samples: Vec<f32> = (0..4 * RATE).map(|i| {
            let t = i as f32 / RATE as f32;
            let n = noise(&mut seed);
            let env = hits.iter().map(|h| if t >= *h { (-(t - h) * 30.0).exp() } else { 0.0 }).sum::<f32>();
            // Hats/snare = noise bursts; kick = a 55 Hz thump.
            n * env * 0.3 + (2.0 * std::f32::consts::PI * 55.0 * t).sin() * env * 0.5
        }).collect();
        let events = run(|i| samples[i], 4.0);
        assert!(onsets(&events).is_empty(), "{:?}", onsets(&events));
    }

    #[test]
    fn rap_over_a_beat() {
        let mut seed = 3u32;
        let starts: Vec<f32> = (0..8).map(|i| 0.6 + i as f32 * 0.2).collect();
        let samples: Vec<f32> = (0..3 * RATE).map(|i| {
            let t = i as f32 / RATE as f32;
            let n = noise(&mut seed);
            let hat = (0..12).map(|k| { let h = k as f32 * 0.25 + 0.125; if t >= h { (-(t - h) * 60.0).exp() } else { 0.0 } }).sum::<f32>();
            let v = starts.iter().enumerate().find(|(_, s)| t >= **s && t < **s + 0.15)
                .map(|(k, _)| voice(t, 120.0 + 10.0 * (k % 3) as f32)).unwrap_or(0.0);
            v + n * hat * 0.08
        }).collect();
        let found = onsets(&run(|i| samples[i], 3.0));
        let hit = starts.iter().filter(|s| found.iter().any(|f| (f - **s).abs() < 0.03)).count();
        assert!(hit >= 7, "{found:?}");
        assert!(found.len() <= starts.len() + 1, "{found:?}");
    }
}

// ---- Capture: Spotify's audio only, through Windows' per-app loopback ----

#[cfg(windows)]
mod capture {
    use super::{Detector, Event, Kind, RATE};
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

    // What the page hears: each onset as "this many ms ago", and the voice state.
    pub struct Report { pub onsets_ago: Vec<f64>, pub voiced: bool }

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

    // Reads everything waiting. Returns false when the stream broke.
    fn drain(stream: &Stream, detector: &mut Detector, events: &mut Vec<Event>, clock: &mut Vec<(u64, u64)>, mono: &mut Vec<f32>, heard: &mut u64) -> bool {
        unsafe {
            loop {
                match stream.capture.GetNextPacketSize() { Ok(0) => return true, Ok(_) => {}, Err(_) => return false }
                let (mut data, mut frames, mut flags, mut qpc) = (std::ptr::null_mut(), 0u32, 0u32, 0u64);
                if stream.capture.GetBuffer(&mut data, &mut frames, &mut flags, None, Some(&mut qpc)).is_err() { return false; }
                mono.clear();
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    mono.resize(frames as usize, 0.0);
                } else {
                    let samples = std::slice::from_raw_parts(data as *const i16, frames as usize * 2);
                    // Mid channel: lead vocals sit in the centre of a mix.
                    mono.extend(samples.chunks_exact(2).map(|lr| (lr[0] as f32 + lr[1] as f32) / 65536.0));
                }
                let _ = stream.capture.ReleaseBuffer(frames);
                // Remember when this packet's first frame played, to date events.
                clock.push((*heard, qpc));
                if clock.len() > 64 { clock.remove(0); }
                detector.feed(mono, events);
                *heard += frames as u64;
            }
        }
    }

    fn ago_ms(at: u64, clock: &[(u64, u64)], now: u64) -> f64 {
        let (first, qpc) = clock.iter().rev().find(|(s, _)| *s <= at).or(clock.first()).copied().unwrap_or((at, now));
        let played = qpc as f64 + (at as f64 - first as f64) * 1e7 / RATE as f64;
        ((now as f64 - played) / 1e4).max(0.0)
    }

    fn run(control: Receiver<bool>, report: impl Fn(Report)) {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mut wanted = false;
        let mut stream: Option<Stream> = None;
        let mut retry = Instant::now();
        let mut detector = Detector::new();
        let (mut events, mut clock, mut mono, mut heard) = (vec![], vec![], vec![], 0u64);
        let mut voiced = false;
        loop {
            let wait = if wanted { Duration::from_millis(5) } else { Duration::from_secs(3600) };
            match control.recv_timeout(wait) {
                Ok(on) => {
                    wanted = on;
                    if !on && stream.take().is_some() && voiced { voiced = false; report(Report { onsets_ago: vec![], voiced }); }
                }
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {}
            }
            if !wanted { continue; }
            if stream.is_none() && Instant::now() >= retry {
                retry = Instant::now() + Duration::from_secs(3);
                stream = spotify_pid().and_then(|pid| open(pid).ok());
                detector = Detector::new();
                clock.clear();
                heard = 0;
            }
            let Some(s) = &stream else { continue };
            events.clear();
            if !drain(s, &mut detector, &mut events, &mut clock, &mut mono, &mut heard) { stream = None; continue; }
            if events.is_empty() { continue; }
            let now = qpc_100ns();
            let mut onsets_ago = vec![];
            for e in &events {
                match e.kind {
                    Kind::Onset => onsets_ago.push(ago_ms(e.at, &clock, now)),
                    Kind::VoiceOn => voiced = true,
                    Kind::VoiceOff => voiced = false,
                }
            }
            report(Report { onsets_ago, voiced });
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
