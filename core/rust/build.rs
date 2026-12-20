// Generate the same original wave mark for Explorer, Alt+Tab and the title icon.
// Small 32-bit DIBs avoid an image codec dependency at runtime.
use std::{env,fs,path::PathBuf,process::Command};

fn pixel(x:f32,y:f32)->[u8;4] {
    let dx=((x-0.5).abs()-0.23).max(0.);
    let dy=((y-0.5).abs()-0.23).max(0.);
    if dx*dx+dy*dy>0.24*0.24 {return [0;4];}
    let green=[(26.+38.*x) as u8,(235.-48.*y) as u8,(107.+64.*x) as u8,255];
    for (i,h) in [0.18,0.42,0.60,0.35,0.20].iter().enumerate() {
        let cx=0.22+i as f32*0.14;
        let cy=0.5 + [0.,0.065,0.,-0.065,0.][i];
        let tail=((y-cy).abs()-h*0.5+0.048).max(0.);
        if (x-cx).powi(2)+tail*tail<0.048*0.048 {return green;}
    }
    [10,19,24,255]
}

fn pixels(n:u32)->Vec<u8> {
    let mut out=Vec::new();
    for y in 0..n {for x in 0..n {
        let mut sums=[0u32;4];
        for j in 0..4 {for i in 0..4 {
            let p=pixel((x as f32+(i as f32+0.5)/4.)/n as f32,
                        (y as f32+(j as f32+0.5)/4.)/n as f32);
            for k in 0..4 { sums[k]+=p[k] as u32; }
        }}
        let count=(sums[3]/255).max(1);
        out.extend([ (sums[0]/count) as u8,(sums[1]/count) as u8,
            (sums[2]/count) as u8,(sums[3]/16) as u8 ]);
    }}
    out
}

const MANIFEST:&str=r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="sneezyxl.Waves" version="0.0.0.0" processorArchitecture="amd64"/>
  <description>Waves mini player for Spotify</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security><requestedPrivileges>
      <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
    </requestedPrivileges></security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application>
  </compatibility>
  <dependency><dependentAssembly>
    <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0"
      processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
  </dependentAssembly></dependency>
</assembly>
"#;

fn resources()->String {
    let version=env::var("CARGO_PKG_VERSION").unwrap();
    let mut parts=version.split(['.','-']).map(|p|p.parse::<u16>().unwrap_or(0));
    let mut n=[0u16;4];
    for v in n.iter_mut().take(3) { *v=parts.next().unwrap_or(0); }
    let n=format!("{},{},{},{}",n[0],n[1],n[2],n[3]);
    let text=|key:&str,value:&str| format!("            VALUE \"{key}\", \"{value}\\0\"\r\n");
    let mut rc=String::from("1 ICON \"waves.ico\"\r\n1 24 \"waves.manifest\"\r\n");
    rc+=&format!("1 VERSIONINFO\r\nFILEVERSION {n}\r\nPRODUCTVERSION {n}\r\nFILEOS 0x40004\r\nFILETYPE 0x1\r\nBEGIN\r\n");
    rc+="    BLOCK \"StringFileInfo\"\r\n    BEGIN\r\n        BLOCK \"040904B0\"\r\n        BEGIN\r\n";
    for (k,v) in [("CompanyName","sneezyxl and rdzaugie"),("FileDescription","Waves mini player for Spotify"),
        ("FileVersion",version.as_str()),("InternalName","waves"),("OriginalFilename","Waves.exe"),
        ("ProductName","Waves"),("ProductVersion",version.as_str()),
        ("LegalCopyright","Open source, github.com/sneezyxl/waves-addon")] { rc+=&text(k,v); }
    rc+="        END\r\n    END\r\n    BLOCK \"VarFileInfo\"\r\n    BEGIN\r\n        VALUE \"Translation\", 0x409, 1200\r\n    END\r\nEND\r\n";
    rc
}

// Actions builds know their commit. Waves Dev compares it with the newest main build.
// Local builds have none, and in-app updates stay off for them.
fn commit() {
    println!("cargo:rerun-if-env-changed=GITHUB_SHA");
    let sha=env::var("GITHUB_SHA").unwrap_or_default();
    let valid=sha.len()==40 && sha.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase());
    let time=valid.then(|| Command::new("git").args(["log","-1","--format=%ct",&sha]).output().ok())
        .flatten().filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|t| t.trim().to_owned()).filter(|t| t.parse::<u64>().is_ok());
    let (sha,time)=match time { Some(t) => (sha,t), None => (String::new(),String::new()) };
    println!("cargo:rustc-env=WAVES_COMMIT={sha}");
    println!("cargo:rustc-env=WAVES_COMMIT_TIME={time}");
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    commit();
    let dir=PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let sizes=[16u32,24,32,48,64];
    let mut ico=vec![0,0,1,0,sizes.len() as u8,0];
    let mut images=Vec::new();
    for n in sizes {
        let rgba=pixels(n);
        if n==32 {fs::write(dir.join("waves.rgba"),&rgba).unwrap();}
        let mask=n.div_ceil(32)*4*n;
        let bytes=40+n*n*4+mask;
        ico.extend([n as u8,n as u8,0,0,1,0,32,0]);
        ico.extend(bytes.to_le_bytes());
        ico.extend(((6+16*sizes.len()+images.len()) as u32).to_le_bytes());
        for num in [40,n,2*n,0x00200001,0,n*n*4,0,0,0,0] {images.extend(num.to_le_bytes());}
        for row in rgba.chunks_exact(n as usize*4).rev() {
            for p in row.chunks_exact(4) {images.extend([p[2],p[1],p[0],p[3]]);}
        }
        images.resize(images.len()+mask as usize,0);
    }
    ico.extend(images);
    fs::write(dir.join("waves.ico"),ico).unwrap();
    // Publisher, version and manifest: unsigned apps without them look like throwaway
    // tools to antivirus heuristics, and Explorer shows them as blank.
    fs::write(dir.join("waves.manifest"),MANIFEST).unwrap();
    fs::write(dir.join("waves.rc"),resources()).unwrap();
    let kits=PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap()).join(r"Windows Kits\10\bin");
    let rc=fs::read_dir(kits).into_iter().flatten().flatten()
        .map(|p|p.path().join(r"x64\rc.exe")).filter(|p|p.is_file()).max()
        .unwrap_or_else(||"rc.exe".into());
    assert!(Command::new(rc).current_dir(&dir).args(["/nologo","waves.rc"])
        .status().expect("Windows SDK rc.exe").success());
    println!("cargo:rustc-link-arg-bin=waves={}",dir.join("waves.res").display());
    // The manifest above is embedded as a resource, so the linker must not add its own.
    println!("cargo:rustc-link-arg-bin=waves=/MANIFEST:NO");
}
