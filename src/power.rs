use super::*;
use std::{
    io::Read,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Globalization::*,
    System::{Com::CoCreateGuid, Power::*, Registry::*},
};

fn id(g: GUID) -> String {
    let d = u64::from_be_bytes(g.data4);
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        g.data1,
        g.data2,
        g.data3,
        d >> 48,
        d & 0xffffffffffff
    )
}
pub fn guid() -> String {
    unsafe {
        let mut g = zeroed();
        assert_eq!(CoCreateGuid(&mut g), 0);
        id(g)
    }
}
pub fn active() -> R<(String, String)> {
    unsafe {
        let mut p = null_mut();
        let e = PowerGetActiveScheme(null_mut(), &mut p);
        if e != 0 {
            return Err(format!("无法读取电源方案 ({e})").into());
        }
        let g = *p;
        LocalFree(p.cast());
        let mut buf = [0u16; 512];
        let mut size = 1024;
        let e = PowerReadFriendlyName(
            null_mut(),
            &g,
            null(),
            null(),
            buf.as_mut_ptr().cast(),
            &mut size,
        );
        Ok((
            id(g),
            if e == 0 {
                String::from_utf16_lossy(&buf[..buf.iter().position(|&b| b == 0).unwrap_or(512)])
            } else {
                id(g)
            },
        ))
    }
}
fn decode(bytes: &[u8]) -> String {
    let mut v = vec![0; bytes.len()];
    let n = unsafe {
        MultiByteToWideChar(
            CP_OEMCP,
            0,
            bytes.as_ptr(),
            bytes.len() as _,
            v.as_mut_ptr(),
            v.len() as _,
        )
    };
    String::from_utf16_lossy(&v[..n as usize]).trim().to_owned()
}
fn run(tool: &str, args: &[&str]) -> R<String> {
    let mut child = Command::new(
        PathBuf::from(env::var_os("SystemRoot").ok_or("缺少系统目录")?)
            .join("System32")
            .join(tool),
    )
    .args(args)
    .creation_flags(CREATE_NO_WINDOW)
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()?;
    let mut out = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut b = Vec::new();
        out.read_to_end(&mut b).map(|_| b)
    });
    let start = Instant::now();
    while child.try_wait()?.is_none() {
        if start.elapsed() > Duration::from_secs(20) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{tool} 响应超时").into());
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    let r = child.wait_with_output()?;
    let s = decode(&reader.join().map_err(|_| "读取失败")??);
    if !r.status.success() {
        return Err(format!("{tool} {} 失败：{} {s}", args[0], decode(&r.stderr)).into());
    }
    Ok(s)
}
fn power(args: &[&str]) -> R<String> {
    run("powercfg.exe", args)
}
pub fn sid() -> R<String> {
    let s = run("whoami.exe", &["/user", "/fo", "csv", "/nh"])?;
    Ok(s.split('"')
        .find(|v| v.starts_with("S-1-") && v[2..].bytes().all(|b| b == b'-' || b.is_ascii_digit()))
        .ok_or("无法识别用户")?
        .to_owned())
}
fn startup(enable: bool) -> R<()> {
    unsafe {
        let mut k = null_mut();
        let rc = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w(r"Software\Microsoft\Windows\CurrentVersion\Run").as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut k,
        );
        if rc != 0 {
            return Err(format!("无法打开登录启动项 ({rc})").into());
        }
        let name = w("LocalAutoPower");
        let rc = if enable {
            let val = w(&format!("\"{}\" --tray", env::current_exe()?.display()));
            RegSetValueExW(
                k,
                name.as_ptr(),
                0,
                REG_SZ,
                val.as_ptr().cast(),
                (val.len() * 2) as u32,
            )
        } else {
            RegDeleteValueW(k, name.as_ptr())
        };
        RegCloseKey(k);
        if rc != 0 && (enable || rc != ERROR_FILE_NOT_FOUND) {
            return Err(format!("更新启动项失败 ({rc})").into());
        }
        Ok(())
    }
}
fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
pub fn task_xml(h: Hours, user: &str, path: &Path) -> R<String> {
    let now = local();
    let mut triggers = String::new();
    for t in [h.0, h.1] {
        triggers+=&format!("<CalendarTrigger><StartBoundary>{:04}-{:02}-{:02}T{}:00</StartBoundary><ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay></CalendarTrigger>",now.wYear,now.wMonth,now.wDay,clock(t));
    }
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<Triggers>{triggers}<BootTrigger/><LogonTrigger><UserId>{user}</UserId></LogonTrigger></Triggers>
<Principals><Principal id="Owner"><UserId>{user}</UserId><LogonType>S4U</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><StartWhenAvailable>true</StartWhenAvailable><WakeToRun>false</WakeToRun><ExecutionTimeLimit>PT2M</ExecutionTimeLimit></Settings>
<Actions Context="Owner"><Exec><Command>{}</Command><Arguments>--apply "{}"</Arguments></Exec></Actions></Task>"#,
        esc(&env::current_exe()?.to_string_lossy()),
        esc(&path.to_string_lossy())
    ))
}
pub fn utf16(s: &str) -> Vec<u8> {
    "\u{feff}"
        .encode_utf16()
        .chain(s.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect()
}
pub fn task(s: &State) -> R<String> {
    run("schtasks.exe", &["/query", "/tn", &s.task(), "/xml"])
}
fn register(s: &State, user: &str, path: &Path, replace: bool) -> R<()> {
    let xml = path.with_file_name(format!("{}.xml", guid()));
    fs::write(&xml, utf16(&task_xml(s.h, user, path)?))?;
    let name = s.task();
    let file = xml.to_string_lossy();
    let mut args = vec!["/create", "/tn", &name, "/xml", &file];
    if replace {
        args.push("/f")
    }
    let result = run("schtasks.exe", &args);
    let _ = fs::remove_file(&xml);
    result?;
    startup(true)
}
fn activate(plan: &str, refresh: bool) -> R<()> {
    if refresh || active()?.0 != plan {
        power(&["/setactive", plan])?;
        if active()?.0 != plan {
            return Err("系统未应用指定方案".into());
        }
    }
    Ok(())
}
const SUPPLIES: [&str; 2] = ["/setacvalueindex", "/setdcvalueindex"];
fn locks(s: &State) -> R<()> {
    for op in SUPPLIES {
        for (p, m) in [(&s.day, s.h.3), (&s.night, s.h.2)] {
            power(&[op, p, "SUB_VIDEO", "VIDEOCONLOCK", &(m * 60).to_string()])?;
        }
    }
    Ok(())
}
pub fn apply(path: &Path, force: bool) -> R<()> {
    let Some(s) = State::load(path)? else {
        return Ok(());
    };
    let plan = if s.h.low(now(), force) {
        &s.night
    } else {
        &s.day
    };
    if s.legacy {
        locks(&s)?;
    }
    activate(plan, s.legacy)?;
    if s.legacy {
        let tmp = path.with_extension("new");
        fs::write(&tmp, s.xml())?;
        fs::rename(tmp, path)?;
    }
    Ok(())
}
fn create(s: &State) -> R<()> {
    for (src, p, name, night) in [
        (s.orig.as_str(), &s.day, "自动低功耗 - 白天", false),
        ("SCHEME_BALANCED", &s.night, "自动低功耗 - 夜间", true),
    ] {
        power(&["/duplicatescheme", src, p])?;
        power(&["/changename", p, name])?;
        for op in SUPPLIES {
            for key in [
                "STANDBYIDLE",
                "HIBERNATEIDLE",
                "7bc4a2f9-d8fc-4469-b07b-33eb785aaca0",
            ] {
                power(&[op, p, "SUB_SLEEP", key, "0"])?;
            }
            if night {
                power(&[op, p, "SUB_VIDEO", "VIDEOIDLE", &(s.h.2 * 60).to_string()])?;
                power(&[op, p, "SUB_PROCESSOR", "PROCTHROTTLEMIN", "5"])?;
            }
        }
    }
    locks(s)
}
fn disable(s: &State, path: &Path) -> R<()> {
    if task(s).is_ok() {
        run("schtasks.exe", &["/delete", "/tn", &s.task(), "/f"])?;
    }
    let a = active()?.0;
    if a == s.day || a == s.night {
        activate(&s.orig, false)?;
    }
    let list = power(&["/list"])?.to_lowercase();
    for (p, name) in [
        (&s.day, "自动低功耗 - 白天"),
        (&s.night, "自动低功耗 - 夜间"),
    ] {
        if let Some(line) = list.lines().find(|l| l.contains(p)) {
            if !line.contains(name) {
                return Err("方案名与记录不符，已停止清理，请检查电源选项".into());
            }
            power(&["/delete", p])?;
        }
    }
    startup(false)?;
    fs::remove_file(path)?;
    Ok(())
}
pub fn manage(args: &[String], user: &str, path: &Path) -> R<()> {
    if args.get(2).map(String::as_str) != Some(user) || unsafe { IsUserAnAdmin() } == 0 {
        return Err("请使用同一账户授权管理员操作".into());
    }
    let old = State::load(path)?;
    match args[1].as_str() {
        "--enable" if old.is_none() && args.len() == 7 => {
            let h = Hours::parse(&args[3], &args[4], &args[5], &args[6])?;
            let s = State {
                orig: active()?.0,
                day: guid(),
                night: guid(),
                h,
                legacy: false,
            };
            fs::create_dir_all(path.parent().unwrap())?;
            let tmp = path.with_extension("new");
            fs::write(&tmp, s.xml())?;
            fs::rename(tmp, path)?;
            if let Err(e) = create(&s)
                .and_then(|_| register(&s, user, path, false))
                .and_then(|_| apply(path, false))
            {
                if let Err(reason) = disable(&s, path) {
                    return Err(format!("{e}\n清理失败，请再点停用：{reason}").into());
                }
                return Err(e);
            }
            Ok(())
        }
        "--disable" => disable(&old.ok_or("没有启用的配置")?, path),
        "--takeover" => register(&old.ok_or("没有启用的配置")?, user, path, true),
        _ => Err("设置有变化，请重新打开窗口".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scheduler() {
        let s = task_xml(
            Hours(1260, 480, 5, 0),
            "S-1-5-18",
            Path::new(r"C:\配置 & 测试\state.xml"),
        )
        .unwrap();
        let d = roxmltree::Document::parse(&s).unwrap();
        assert_eq!(
            d.descendants()
                .filter(|n| n.has_tag_name("CalendarTrigger"))
                .count(),
            2
        );
        assert!(s.contains("配置 &amp; 测试"));
        assert!(s.contains("<BootTrigger/>") && s.contains("<LogonTrigger>"));
    }
    #[test]
    #[ignore = "只读检查本机已启用的配置与计划任务"]
    fn installed() {
        let s = State::load(&path()).unwrap().unwrap();
        assert!(task(&s).is_ok());
        let list = power(&["/list"]).unwrap();
        assert!(
            list.contains("自动低功耗 - 白天") && list.contains("自动低功耗 - 夜间"),
            "{list}"
        );
        let xml = task_xml(s.h, &sid().unwrap(), &path()).unwrap();
        fs::write(env::var_os("TASK_PREVIEW").unwrap(), utf16(&xml)).unwrap();
    }
}
