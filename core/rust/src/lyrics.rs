use serde_json::{json, Value};
use std::{ffi::c_void,ptr::{null,null_mut},time::Instant};
use windows_sys::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) { unsafe { WinHttpCloseHandle(self.0); } }
}
fn handle(h: *mut c_void) -> Option<Handle> {
    if h.is_null() { None } else { Some(Handle(h)) }
}
fn wide(s:&str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }

// Only the fixed HTTPS endpoint receives track metadata. No redirects or browser cookies.
fn get(path:&str) -> Option<Value> {
    unsafe {
        let session = handle(WinHttpOpen(wide("Waves/0.1.0 (github.com/sneezyxl/waves-addon)").as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,null(),null(),0))?;
        if WinHttpSetTimeouts(session.0,3000,3000,4000,7000)==0 { return None; }
        let connection = handle(WinHttpConnect(session.0,wide("lrclib.net").as_ptr(),443,0))?;
        let req = handle(WinHttpOpenRequest(connection.0,null(),wide(path).as_ptr(),
            null(),null(),null(),WINHTTP_FLAG_SECURE))?;
        let disable = WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES;
        if WinHttpSetOption(req.0,WINHTTP_OPTION_DISABLE_FEATURE,(&disable as *const u32).cast(),4)==0
            || WinHttpSendRequest(req.0,null(),0,null(),0,0,0)==0
            || WinHttpReceiveResponse(req.0,null_mut())==0 { return None; }
        let mut status = 0u32;
        let mut size = 4;
        if WinHttpQueryHeaders(req.0,WINHTTP_QUERY_STATUS_CODE|WINHTTP_QUERY_FLAG_NUMBER,
            null(),(&mut status as *mut u32).cast(),&mut size,null_mut())==0 { return None; }
        if status==404 { return Some(Value::Null); }
        if status!=200 { return None; }
        let mut buf = [0u8;8192];
        let mut body = Vec::new();
        let start = Instant::now();
        while body.len() <= 512*1024 && start.elapsed().as_secs()<12 {
            let mut n = 0;
            if WinHttpReadData(req.0,buf.as_mut_ptr().cast(),8192,&mut n)==0 { return None; }
            if n==0 { return serde_json::from_slice(&body).ok(); }
            body.extend_from_slice(&buf[..n as usize]);
        }
    }
    None
}

fn stamp(s:&str) -> Option<u64> {
    let (m,rest)=s.split_once(':')?;
    let (sec,frac)=rest.split_once('.').unwrap_or((rest,""));
    let seconds=sec.parse::<u64>().ok()?;
    if seconds>=60 || frac.len()>3 || !frac.bytes().all(|c|c.is_ascii_digit()) { return None; }
    let ms=if frac.is_empty(){0}else{frac.parse::<u64>().ok()?*10u64.pow(3-frac.len() as u32)};
    m.parse::<u64>().ok()?.checked_mul(60000)?.checked_add(seconds*1000+ms)
}

fn parse(lrc:&str) -> Vec<Value> {
    let mut rows = vec![];
    for line in lrc.lines().take(4096) {
        let mut text=line.trim().trim_start_matches('\u{feff}');
        let mut times=Vec::new();
        while let Some((tag,tail))=text.strip_prefix('[').and_then(|s|s.split_once(']')) {
            let Some(time)=stamp(tag) else { break };
            if times.len()<8 { times.push(time); }
            text=tail;
        }
        let text=text.trim();
        if text.is_empty() || text.len()>1024 { continue; }
        for t in times {
            if rows.len()>=2048 { break; }
            rows.push((t,json!({"startMs":t,"text":text})));
        }
    }
    rows.sort_by_key(|r|r.0);
    rows.into_iter().map(|(_,v)|v).collect()
}

pub fn query(p:&Value) -> Option<String> {
    let mut q=url::form_urlencoded::Serializer::new(String::new());
    for (name,key) in [("track_name","title"),("artist_name","artist"),("album_name","album")] {
        let s=p[key].as_str()?.trim();
        if s.len()>512 || (s.is_empty() && key!="album") { return None; }
        if !s.is_empty() { q.append_pair(name,s); }
    }
    q.append_pair("duration",&((p["durationMs"].as_u64()?.saturating_add(500))/1000).to_string());
    Some(format!("/api/get?{}",q.finish()))
}

pub fn event(id:&str,lines:Vec<Value>) -> Value {
    json!({"type":"lyrics_updated","payload":{"trackId":id,"lines":lines}})
}

pub fn start(proxy:tao::event_loop::EventLoopProxy<crate::Action>)
    -> std::sync::mpsc::SyncSender<(u64,String,String)> {
    let (tx,rx)=std::sync::mpsc::sync_channel::<(u64,String,String)>(4);
    std::thread::spawn(move || {
        let mut cache:Option<(String,Vec<Value>)>=None;
        while let Ok(mut job)=rx.recv() {
            while let Ok(newer)=rx.try_recv() { job=newer; }
            let (epoch,id,path)=job;
            let lines=if let Some((_,lines))=cache.as_ref().filter(|(k,_)|k==&path) {
                Some(lines.clone())
            } else {
                get(&path).map(|data| {
                    let rows=parse(data["syncedLyrics"].as_str().unwrap_or(""));
                    cache=Some((path,rows.clone()));
                    rows
                })
            };
            let _=proxy.send_event(crate::Action::Lyrics(epoch,id,lines));
        }
    });
    tx
}

#[test]
fn lyric_contract_and_order() {
    assert_eq!(event("t1",parse("[00:12.00]The tide rolls in")),crate::fixtures().nth(2).unwrap());
    let rows=parse("[00:12.345][00:02.1] repeated\n[ar:artist]\n[00:60]invalid\n[00:03]OK");
    assert_eq!(rows.len(),3);
    assert_eq!(rows[0]["startMs"],2100);
    assert_eq!(rows[2]["startMs"],12345);
    assert!(parse("[9999999999999999999:00]x").is_empty());
    let path=query(&json!({"title":"a&b","artist":"A+B","album":"","durationMs":12500})).unwrap();
    assert!(path.contains("a%26b") && path.contains("A%2BB") && path.ends_with("duration=13"));
}
