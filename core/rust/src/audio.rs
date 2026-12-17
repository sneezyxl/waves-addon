use std::{ptr::null_mut, sync::mpsc::{sync_channel, SyncSender}};
use windows::{
    core::{PWSTR, VARIANT},
    Win32::{Foundation::{CloseHandle, HWND}, UI::Accessibility::*, System::{
        Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
        WinRT::{RoInitialize, RO_INIT_MULTITHREADED},
        Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION},
    }},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId, IsWindowVisible};

pub fn is_spotify(pid:u32) -> bool {
    unsafe {
        let Ok(process)=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,false,pid) else {return false};
        let mut buf=[0u16;1024];
        let mut size=buf.len() as u32;
        let result=QueryFullProcessImageNameW(process,PROCESS_NAME_FORMAT(0),PWSTR(buf.as_mut_ptr()),&mut size);
        let _=CloseHandle(process);
        result.is_ok() && String::from_utf16_lossy(&buf[..size as usize])
            .rsplit('\\').next().is_some_and(|s|s.eq_ignore_ascii_case("Spotify.exe"))
    }
}


// Only named volume controls. Never infer volume from the order of sliders:
// the other range in Spotify is often the seek bar.
fn volume_name(name: &str, id: &str) -> bool {
    matches!(id, "volume-bar" | "volume-slider") ||
        matches!(name.trim().to_lowercase().as_str(),
        "volume" | "volume level" | "change volume" | "volume slider" |
        "adjust volume" | "player volume" | "volume control" | "volumen" |
        "cambiar volumen" | "lautstärke" | "громкость" | "изменить громкость")
}

fn scale(max:f64, value:f64) -> Option<u8> {
    if !matches!(max, 1.0 | 100.0) || !(0.0..=max).contains(&value) {
        return None;
    }
    Some((value * 100.0 / max).round() as u8)
}

struct Slider {
    pid:u32,
    hwnd:HWND,
    range:IUIAutomationRangeValuePattern,
    // Max of Spotify's range, and when the slow ownership checks last passed.
    max:f64,
    checked:std::time::Instant,
}
impl Slider {
    // Full check: still Spotify's enabled 0..max volume range. Several cross-process calls.
    fn verify(&mut self) -> Option<()> {
        unsafe {
            let mut pid=0;
            GetWindowThreadProcessId(self.hwnd.0, &mut pid);
            if pid!=self.pid || !is_spotify(pid) || self.range.CurrentIsReadOnly().ok()?.as_bool()
                || self.range.CurrentMinimum().ok()? != 0.0 { return None; }
            let max=self.range.CurrentMaximum().ok()?;
            scale(max,0.0)?;
            self.max=max;
            self.checked=std::time::Instant::now();
            Some(())
        }
    }
    fn access(&mut self, target:Option<u8>) -> Option<u8> {
        // While dragging, re-check ownership at most twice a second, so each step
        // costs Spotify a single SetValue call instead of eight round trips.
        if target.is_none() || self.checked.elapsed()>std::time::Duration::from_millis(500) {
            self.verify()?;
        }
        unsafe {
            if let Some(percent)=target {
                if percent>100 {return None;}
                self.range.SetValue(self.max * f64::from(percent) / 100.0).ok()?;
                // Spotify applies the level asynchronously; reads while the panel is open catch drift.
                return Some(percent);
            }
            scale(self.max,self.range.CurrentValue().ok()?)
        }
    }
}

fn find() -> Option<Slider> {
    unsafe {
        let client:IUIAutomation=CoCreateInstance(&CUIAutomation,None,CLSCTX_INPROC_SERVER).ok()?;
        let only_sliders=client.CreatePropertyCondition(UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_SliderControlTypeId.0)).ok()?;
        let class:Vec<u16>="Chrome_WidgetWin_1".encode_utf16().chain(Some(0)).collect();
        let mut hwnd=null_mut();
        let mut selected=None;
        for _ in 0..256 {
            hwnd=FindWindowExW(null_mut(),hwnd,class.as_ptr(),std::ptr::null());
            if hwnd.is_null() { return selected; }
            let mut pid=0;
            GetWindowThreadProcessId(hwnd,&mut pid);
            if IsWindowVisible(hwnd)==0 || !is_spotify(pid) { continue; }
            let Ok(root)=client.ElementFromHandle(HWND(hwnd)) else {continue};
            let Ok(items)=root.FindAll(TreeScope_Descendants,&only_sliders) else {continue};
            for i in 0..items.Length().ok()? {
                let element=items.GetElement(i).ok()?;
                let name=element.CurrentName().unwrap_or_default().to_string();
                let id=element.CurrentAutomationId().unwrap_or_default().to_string();
                if !volume_name(&name,&id) || !element.CurrentIsEnabled().ok()?.as_bool() {continue;}
                let Ok(range)=element.GetCurrentPatternAs::<IUIAutomationRangeValuePattern>(UIA_RangeValuePatternId)
                    else {continue};
                if selected.is_some() {return None;}
                selected=Some(Slider {pid, hwnd:HWND(hwnd),range,max:0.0,checked:std::time::Instant::now()});
            }
        }
        None
    }
}

// Run potentially slow accessibility calls off the playback and renderer threads.
// No background inspection when the volume panel is closed.
pub fn start(proxy:tao::event_loop::EventLoopProxy<crate::Action>) -> SyncSender<(u64,Option<u8>)> {
    let (tx,rx)=sync_channel::<(u64,Option<u8>)>(64);
    std::thread::spawn(move || {
        let initialized=unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
        let mut slider:Option<Slider>=None;
        let mut epoch=0;
        loop {
            let job=match rx.recv_timeout(std::time::Duration::from_secs(4)) {
                Ok(job)=>job,
                // Keep the found slider while Waves is open: searching Spotify's whole
                // window is the slow part, and access() drops it once it goes stale.
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)=>continue,
                Err(_)=>break,
            };
            // A drag sends many levels. Skip to the newest so Spotify tracks the thumb.
            let (n,target)=newest(job,rx.try_iter());
            if epoch!=n {slider=None; epoch=n;}
            let mut value=None;
            // A cached slider can go stale when Spotify redraws; search again once.
            for _ in 0..2 {
                if initialized && slider.is_none() {slider=find().and_then(|mut s|s.verify().map(|_|s));}
                value=slider.as_mut().and_then(|s|s.access(target));
                if value.is_some() || slider.is_none() {break;}
                slider=None;
            }
            if proxy.send_event(crate::Action::Volume(n,value)).is_err(){break;}
        }
    });
    tx
}

// Newest job wins, but a pending read never hides a newer level the user picked.
fn newest(mut job:(u64,Option<u8>), pending:impl Iterator<Item=(u64,Option<u8>)>) -> (u64,Option<u8>) {
    for next in pending {
        if next.1.is_some() || next.0!=job.0 || job.1.is_none() { job=next; }
    }
    job
}

#[test]
fn drags_collapse_to_the_newest_level() {
    assert_eq!(newest((1,Some(10)),[(1,Some(20)),(1,Some(30))].into_iter()),(1,Some(30)));
    assert_eq!(newest((1,Some(30)),[(1,None)].into_iter()),(1,Some(30)));
    assert_eq!(newest((1,None),[(1,Some(40)),(1,None)].into_iter()),(1,Some(40)));
    assert_eq!(newest((1,Some(30)),[(2,None)].into_iter()),(2,None));
}

#[test]
fn reject_unrelated_or_invalid_ranges() {
    assert!(!volume_name("Seek", "progress-bar"));
    assert!(!volume_name("", ""));
    assert!(volume_name("Change volume", ""));
    assert_eq!(scale(1.0,0.25),Some(25));
    assert_eq!(scale(100.0,25.0),Some(25));
    assert_eq!(scale(100.0,f64::NAN),None);
    assert_eq!(scale(0.0,0.0),None);
    assert_eq!(scale(300.0,10.0),None);
}
