use windows::{
    core::{Interface, PWSTR, Result},
    Win32::{Foundation::CloseHandle, Media::Audio::*, System::{
        Com::{CoCreateInstance, CLSCTX_ALL},
        Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION},
    }},
};

fn is_spotify(pid:u32) -> bool {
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

// Fail closed on ambiguity. Never touch the device's master volume.
pub fn session() -> Result<Option<ISimpleAudioVolume>> {
    unsafe {
        let enumerator:IMMDeviceEnumerator=CoCreateInstance(&MMDeviceEnumerator,None,CLSCTX_ALL)?;
        let device=enumerator.GetDefaultAudioEndpoint(eRender,eMultimedia)?;
        let manager:IAudioSessionManager2=device.Activate(CLSCTX_ALL,None)?;
        let sessions=manager.GetSessionEnumerator()?;
        let mut selected=None;
        for i in 0..sessions.GetCount()? {
            let Ok(ctrl)=sessions.GetSession(i) else {continue};
            let Ok(detail)=ctrl.cast::<IAudioSessionControl2>() else {continue};
            if detail.GetState()?==AudioSessionStateExpired || !is_spotify(detail.GetProcessId()?) { continue; }
            if selected.is_some() { return Ok(None); }
            selected=Some(ctrl.cast::<ISimpleAudioVolume>()?);
        }
        Ok(selected)
    }
}

pub fn change(level:Option<u8>) -> Result<bool> {
    let Some(s)=session()? else {return Ok(false)};
    unsafe {
        if let Some(n)=level {
            s.SetMasterVolume(n.min(100) as f32/100.,std::ptr::null())?;
            if n>0 { s.SetMute(false,std::ptr::null())?; }
        } else {
            s.SetMute(!s.GetMute()?.as_bool(),std::ptr::null())?;
        }
    }
    Ok(true)
}

pub fn read() -> Option<(u8,bool)> {
    let s=session().ok()??;
    unsafe { Some(((s.GetMasterVolume().ok()?*100.).round() as u8,s.GetMute().ok()?.as_bool())) }
}
