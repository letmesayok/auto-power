#![windows_subsystem = "windows"]
mod config;
mod power;
mod ui;
use config::*;
use power::*;
use std::{
    env, fs,
    mem::{size_of, zeroed},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::{
    core::GUID,
    Win32::{
        Foundation::*,
        System::{
            LibraryLoader::GetModuleHandleW, Power::*, RemoteDesktop::*,
            SystemInformation::GetLocalTime, Threading::*,
        },
        UI::{Input::KeyboardAndMouse::EnableWindow, Shell::*, WindowsAndMessaging::*},
    },
};
type R<T> = Result<T, Box<dyn std::error::Error>>;
fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn local() -> SYSTEMTIME {
    unsafe {
        let mut t = zeroed();
        GetLocalTime(&mut t);
        t
    }
}
fn now() -> u16 {
    let t = local();
    t.wHour * 60 + t.wMinute
}
fn path() -> PathBuf {
    PathBuf::from(env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA"))
        .join("LocalAutoPower")
        .join("state.xml")
}
fn signal(user: &str) -> Vec<u16> {
    w(&format!(r"Global\LocalAutoPower.ProlongedLock.{user}"))
}
fn locked(f: impl FnOnce() -> R<()>) -> R<()> {
    unsafe {
        let m = CreateMutexW(null(), 0, w(r"Global\LocalAutoPower").as_ptr());
        if m.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        let result = if matches!(
            WaitForSingleObject(m, 30000),
            WAIT_OBJECT_0 | WAIT_ABANDONED
        ) {
            let r = f();
            ReleaseMutex(m);
            r
        } else {
            Err("另一个操作正在进行，请稍后重试".into())
        };
        CloseHandle(m);
        result
    }
}
fn start(a: &[String]) -> R<()> {
    let mode = a.get(1).map(String::as_str).unwrap_or("");
    if mode == "--apply" {
        if a.len() != 3 || !Path::new(&a[2]).is_absolute() {
            return Err("无效配置路径".into());
        }
        let p = Path::new(&a[2]);
        if !p.try_exists()? {
            return Ok(());
        }
        let user = sid()?;
        return locked(|| unsafe {
            let e = OpenEventW(0x100000, 0, signal(&user).as_ptr());
            let low = !e.is_null() && WaitForSingleObject(e, 0) == WAIT_OBJECT_0;
            if !e.is_null() {
                CloseHandle(e);
            }
            apply(p, low)
        });
    }
    if mode == "--tray" && !path().try_exists()? {
        return Ok(());
    }
    let user = sid()?;
    match mode {
        "--enable" | "--disable" | "--takeover" => locked(|| manage(a, &user, &path())),
        "" | "--tray" => unsafe { ui::show(user, mode == "--tray", false) },
        "--check" => unsafe { ui::show(user, false, true) },
        _ => Err("无效参数".into()),
    }
}
fn main() {
    let a: Vec<_> = env::args().collect();
    if let Err(e) = start(&a) {
        if !matches!(
            a.get(1).map(String::as_str),
            Some("--apply" | "--check" | "--tray")
        ) {
            unsafe {
                ui::warn(null_mut(), &e.to_string());
            }
        }
        std::process::exit(1)
    }
}
