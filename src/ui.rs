use super::*;
use std::cell::Cell;
mod view;
use windows_sys::Win32::Graphics::Gdi::{DeleteObject, InvalidateRect};
const TITLE: &str = "自动低功耗";
const TRAY: u32 = WM_APP + 1;
const REFRESH: u32 = WM_APP + 2;
const LOCK_MS: u32 = 30 * 60 * 1000;
const SCHEME: GUID = GUID::from_u128(0x31f9f286_5084_42fe_b720_2b0264993763);
pub unsafe fn warn(h: HWND, s: &str) {
    MessageBoxW(h, w(s).as_ptr(), w(TITLE).as_ptr(), MB_ICONWARNING);
}
unsafe fn set(h: HWND, id: i32, s: &str) {
    SetDlgItemTextW(h, id, w(s).as_ptr());
    InvalidateRect(h, null(), 0);
    if id == 23 {
        InvalidateRect(GetDlgItem(h, id), null(), 0);
    }
}
unsafe fn get(h: HWND, id: i32) -> String {
    let mut b = [0; 128];
    let n = GetDlgItemTextW(h, id, b.as_mut_ptr(), 128);
    String::from_utf16_lossy(&b[..n as usize]).trim().to_owned()
}
unsafe fn icon(i: usize) -> HICON {
    LoadIconW(GetModuleHandleW(null()), i as _)
}
unsafe fn notify(h: HWND, op: u32, i: usize, s: &str) -> bool {
    let mut n: NOTIFYICONDATAW = zeroed();
    n.cbSize = size_of::<NOTIFYICONDATAW>() as _;
    n.hWnd = h;
    n.uID = 1;
    n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    n.uCallbackMessage = TRAY;
    n.hIcon = icon(i);
    for (dst, c) in n.szTip.iter_mut().take(127).zip(s.encode_utf16()) {
        *dst = c
    }
    Shell_NotifyIconW(op, &n) != 0
}
fn mode(id: &str, s: Option<&State>) -> (usize, &'static str) {
    if id == "a1841308-3541-4fab-bc81-f71556f20b4a" || s.is_some_and(|s| s.night == id) {
        return (3, "低功耗");
    }
    let day = s.filter(|s| s.day == id);
    let src = day.map_or(id, |s| &s.orig);
    if matches!(
        src,
        "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c" | "e9a42b02-d5df-448d-aa00-03f14749eb61"
    ) {
        (2, "高性能")
    } else if day.is_some() {
        (2, "白天方案")
    } else {
        (4, "其他方案")
    }
}
struct Window {
    user: String,
    event: HANDLE,
    child: Cell<HANDLE>,
    check: bool,
    created: u32,
    enabled: Cell<bool>,
    scheduled: Cell<bool>,
    locked: Cell<bool>,
    registered: Cell<bool>,
}
impl Window {
    unsafe fn refresh(&self, h: HWND, full: bool) -> R<()> {
        let state = State::load(&path())?;
        let s = state.as_ref();
        let (id, name) = active()?;
        let (i, label) = mode(&id, s);
        let title = format!("{label}  ·  {name}");
        set(h, 102, &title);
        if !self.check && !notify(h, NIM_MODIFY, i, &title) {
            notify(h, NIM_ADD, i, &title);
        }
        if full || self.enabled.get() != s.is_some() {
            self.enabled.set(s.is_some());
            self.scheduled.set(s.is_some_and(|x| task(x).is_ok()));
            if let Some(x) = s {
                fields(h, x.h)
            }
            set(
                h,
                23,
                if s.is_some() {
                    "停用自动切换"
                } else {
                    "启用自动切换"
                },
            );
        }
        let busy = !self.child.get().is_null();
        for k in 10..=13 {
            EnableWindow(GetDlgItem(h, k), (!busy && s.is_none()) as _);
            ShowWindow(
                GetDlgItem(h, k),
                if s.is_some() {
                    SW_HIDE
                } else {
                    SW_SHOWNOACTIVATE
                },
            );
        }
        for (k, on) in [
            (20, self.scheduled.get() && s.is_some_and(|x| x.night != id)),
            (21, self.scheduled.get()),
            (22, s.is_some()),
            (23, true),
        ] {
            let item = GetDlgItem(h, k);
            if k == 20 {
                let text = if s.is_none() {
                    "启用自动切换"
                } else {
                    "立即进入低功耗"
                };
                if get(h, k) != text {
                    set(h, k, text);
                }
            }
            if k == 21 || k == 22 {
                ShowWindow(
                    item,
                    if s.is_none() {
                        SW_HIDE
                    } else {
                        SW_SHOWNOACTIVATE
                    },
                );
            }
            EnableWindow(item, (!busy && (on || k == 20 && s.is_none())) as _);
        }
        let info = match s {
            None => "自动切换已停用".to_owned(),
            Some(_) if !self.scheduled.get() => {
                "未检测到计划任务，请点击「接管定时任务」".to_owned()
            }
            Some(_) if self.long_lock() => "已连续锁屏 30 分钟，解锁后按时段恢复".to_owned(),
            Some(x) => format!("自动切换已启用    ·    下次定时切换  {}", x.h.next(now())),
        };
        set(h, 103, &info);
        if !self.registered.get() && !self.check {
            set(h, 113, "锁屏通知注册失败，请退出托盘并重新启动。")
        }
        Ok(())
    }
    unsafe fn long_lock(&self) -> bool {
        !self.event.is_null() && WaitForSingleObject(self.event, 0) == WAIT_OBJECT_0
    }
    unsafe fn switch(&self, low: bool) -> R<()> {
        if self.check || !self.enabled.get() {
            return Ok(());
        }
        locked(|| apply(&path(), low || self.long_lock()))
    }
    unsafe fn admin(&self, h: HWND, k: usize) -> R<()> {
        let args = if k == 22 {
            if MessageBoxW(h,w("请先退出旧版托盘。将定时任务和登录启动项切换到当前程序，保留现有方案和时间。继续吗？").as_ptr(),w(TITLE).as_ptr(),MB_YESNO|MB_ICONQUESTION)!=IDYES{return Ok(())}
            format!("--takeover {}", self.user)
        } else if self.enabled.get() {
            if MessageBoxW(
                h,
                w("停用后将删除自动创建的两个方案和定时任务。继续吗？").as_ptr(),
                w(TITLE).as_ptr(),
                MB_YESNO | MB_ICONQUESTION,
            ) != IDYES
            {
                return Ok(());
            }
            format!("--disable {}", self.user)
        } else {
            let t = Hours::parse(&get(h, 10), &get(h, 11), &get(h, 12), &get(h, 13))?;
            format!(
                "--enable {} {} {} {} {}",
                self.user,
                clock(t.0),
                clock(t.1),
                t.2,
                t.3
            )
        };
        let mut ex: SHELLEXECUTEINFOW = zeroed();
        ex.cbSize = size_of::<SHELLEXECUTEINFOW>() as _;
        ex.hwnd = h;
        ex.fMask = SEE_MASK_NOCLOSEPROCESS;
        let exe = w(&env::current_exe()?.to_string_lossy());
        let cmd = w(&args);
        let verb = w("runas");
        ex.lpVerb = verb.as_ptr();
        ex.lpFile = exe.as_ptr();
        ex.lpParameters = cmd.as_ptr();
        ex.nShow = SW_HIDE;
        if ShellExecuteExW(&mut ex) == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        self.child.set(ex.hProcess);
        SetTimer(h, 2, 300, None);
        set(h, 113, "正在更新设置…");
        Ok(())
    }
    unsafe fn menu(&self, h: HWND) {
        let m = CreatePopupMenu();
        AppendMenuW(m, MF_GRAYED, 0, w(&get(h, 102)).as_ptr());
        for (k, s) in [
            (20, "立即进入低功耗"),
            (21, "恢复按时段"),
            (24, "打开主窗口"),
            (25, "退出托盘"),
        ] {
            if k == 20 || k == 24 {
                AppendMenuW(m, MF_SEPARATOR, 0, null());
            }
            let off = k < 24
                && (!self.enabled.get()
                    || windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(
                        GetDlgItem(h, k),
                    ) == 0);
            AppendMenuW(
                m,
                if off { MF_GRAYED } else { MF_STRING },
                k as _,
                w(s).as_ptr(),
            );
        }
        let mut pt = zeroed();
        GetCursorPos(&mut pt);
        SetForegroundWindow(h);
        TrackPopupMenu(m, TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, null());
        PostMessageW(h, WM_NULL, 0, 0);
        DestroyMenu(m);
    }
}
unsafe fn fields(h: HWND, t: Hours) {
    for (k, v) in [
        (10, clock(t.0)),
        (11, clock(t.1)),
        (12, t.2.to_string()),
        (13, t.3.to_string()),
    ] {
        set(h, k, &v)
    }
}
unsafe fn restore(h: HWND) {
    ShowWindow(h, SW_RESTORE);
    SetForegroundWindow(h);
    PostMessageW(h, REFRESH, 1, 0);
}
unsafe extern "system" fn dialog(h: HWND, msg: u32, a: usize, b: isize) -> isize {
    if msg == WM_INITDIALOG {
        SetWindowLongPtrW(h, GWLP_USERDATA, b);
        return 1;
    }
    let Some(ui) = (GetWindowLongPtrW(h, GWLP_USERDATA) as *const Window).as_ref() else {
        return 0;
    };
    let mut full = false;
    match msg {
        WM_ERASEBKGND => return 1,
        WM_PAINT | WM_PRINTCLIENT => {
            view::paint(
                h,
                if msg == WM_PAINT { null_mut() } else { a as _ },
                ui.enabled.get(),
            );
            return 1;
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => return view::field(a as _),
        WM_DRAWITEM if b != 0 => {
            view::button(&*(b as *const _));
            return 1;
        }
        WM_COMMAND if (10..=13).contains(&(a & 65535)) => {
            InvalidateRect(h, null(), 0);
            return 0;
        }
        WM_CLOSE | WM_COMMAND if msg == WM_CLOSE || a == 2 => {
            ShowWindow(h, SW_HIDE);
            return 1;
        }
        WM_SIZE if a == 1 => {
            ShowWindow(h, SW_HIDE);
            return 1;
        }
        WM_COMMAND if (20..=25).contains(&a) => {
            if a == 24 {
                restore(h);
                return 1;
            }
            if a == 25 {
                DestroyWindow(h);
                return 1;
            }
            if !ui.child.get().is_null() {
                return 1;
            }
            let r = if a <= 21 && ui.enabled.get() {
                ui.switch(a == 20)
            } else {
                ui.admin(h, a)
            };
            if let Err(e) = r {
                warn(h, &e.to_string())
            }
        }
        WM_TIMER if a == 2 => {
            let child = ui.child.get();
            if child.is_null() || WaitForSingleObject(child, 0) != WAIT_OBJECT_0 {
                return 1;
            }
            let mut code = 1;
            GetExitCodeProcess(child, &mut code);
            CloseHandle(child);
            ui.child.set(null_mut());
            KillTimer(h, 2);
            set(
                h,
                113,
                if code == 0 {
                    "设置已更新"
                } else {
                    "设置未完成，请检查权限和任务状态。"
                },
            );
            full = true;
        }
        WM_WTSSESSION_CHANGE if a == 7 => {
            if !ui.locked.replace(true) {
                SetTimer(h, 1, LOCK_MS, None);
            }
            return 1;
        }
        WM_WTSSESSION_CHANGE if a == 8 => {
            KillTimer(h, 1);
            ui.locked.set(false);
            if !ui.long_lock() {
                return 1;
            }
            ResetEvent(ui.event);
            if let Err(e) = ui.switch(false) {
                set(h, 113, &e.to_string())
            }
        }
        WM_TIMER if a == 1 => {
            KillTimer(h, 1);
            if !ui.locked.get() {
                return 1;
            }
            SetEvent(ui.event);
            if let Err(e) = ui.switch(true) {
                set(h, 113, &e.to_string())
            }
        }
        TRAY => {
            match b as u32 {
                WM_LBUTTONDBLCLK => restore(h),
                WM_RBUTTONUP => {
                    let _ = ui.refresh(h, false);
                    ui.menu(h)
                }
                _ => {}
            }
            return 1;
        }
        WM_POWERBROADCAST => {
            PostMessageW(h, REFRESH, 0, 0);
            return 1;
        }
        WM_DESTROY => {
            if !ui.check {
                notify(h, NIM_DELETE, 4, "");
                WTSUnRegisterSessionNotification(h);
            }
            PostQuitMessage(0);
            return 1;
        }
        REFRESH => full = a != 0,
        _ if msg == ui.created && msg != 0 => {
            if !ui.check {
                notify(h, NIM_ADD, 4, TITLE);
            }
        }
        _ => return 0,
    }
    if let Err(e) = ui.refresh(h, full) {
        set(h, 103, &e.to_string());
        for k in 20..=23 {
            EnableWindow(GetDlgItem(h, k), 0);
        }
    }
    1
}
pub unsafe fn show(user: String, tray: bool, check: bool) -> R<()> {
    let mut event = if check {
        CreateEventW(null(), 1, 0, null())
    } else {
        null_mut()
    };
    if !check {
        let mutex_name = w(&format!(r"Local\LocalAutoPower.Tray.{user}"));
        let mutex = CreateMutexW(null(), 0, mutex_name.as_ptr());
        if mutex.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if !tray {
                let h = FindWindowW(null(), w(TITLE).as_ptr());
                if h.is_null() {
                    return Err("旧版托盘正在运行，请先右键退出旧版托盘，再打开 Rust 版。".into());
                }
                restore(h);
            }
            return Ok(());
        }
        event = CreateEventW(null(), 1, 0, signal(&user).as_ptr());
        if event.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    let ui = Window {
        user,
        event,
        check,
        child: Cell::new(null_mut()),
        created: RegisterWindowMessageW(w("TaskbarCreated").as_ptr()),
        enabled: Cell::new(false),
        scheduled: Cell::new(false),
        registered: Cell::new(false),
        locked: Cell::new(false),
    };
    let h = CreateDialogParamW(
        GetModuleHandleW(null()),
        100 as _,
        null_mut(),
        Some(dialog),
        &ui as *const _ as isize,
    );
    if h.is_null() {
        return Err(std::io::Error::last_os_error().into());
    }
    SendMessageW(h, WM_SETICON, 1, icon(1) as isize);
    let edit_font = view::init(h);
    fields(h, Hours(1380, 480, 5, 0));
    if check {
        ui.refresh(h, true)?;
        #[cfg(test)]
        if let Some(file) = env::var_os("VIEW_TEST") {
            view::capture(h, Path::new(&file));
            ui.enabled.set(true);
            fields(h, Hours(1260, 480, 5, 0));
            set(h, 23, "停用自动切换");
            set(h, 20, "立即进入低功耗");
            set(h, 103, "自动切换已启用    ·    下次定时切换  今天 21:00");
            for i in 10..=13 {
                EnableWindow(GetDlgItem(h, i), 0);
                ShowWindow(GetDlgItem(h, i), SW_HIDE);
            }
            for i in 20..=22 {
                EnableWindow(GetDlgItem(h, i), 1);
                ShowWindow(GetDlgItem(h, i), SW_SHOWNOACTIVATE);
            }
            view::capture(h, &Path::new(&file).with_file_name("enabled.bmp"));
        }
        SendMessageW(h, WM_WTSSESSION_CHANGE, 7, 0);
        SendMessageW(h, WM_WTSSESSION_CHANGE, 8, 0);
        SendMessageW(h, WM_TIMER, 1, 0);
        let cancelled = !ui.long_lock();
        SendMessageW(h, WM_WTSSESSION_CHANGE, 7, 0);
        SendMessageW(h, WM_TIMER, 1, 0);
        let prolonged = ui.long_lock();
        SendMessageW(h, WM_WTSSESSION_CHANGE, 8, 0);
        let ok = get(h, 105) == "夜间开始"
            && cancelled
            && prolonged
            && !ui.long_lock()
            && (1..=4).all(|i| !icon(i).is_null())
            && Hours::parse(&get(h, 10), &get(h, 11), &get(h, 12), &get(h, 13)).is_ok();
        DestroyWindow(h);
        DeleteObject(edit_font);
        CloseHandle(event);
        return if ok {
            Ok(())
        } else {
            Err("资源验证失败".into())
        };
    }
    ui.registered.set(WTSRegisterSessionNotification(h, 0) != 0);
    let power = RegisterPowerSettingNotification(h, &SCHEME, 0);
    notify(h, NIM_ADD, 4, TITLE);
    PostMessageW(h, REFRESH, 1, 0);
    if !tray {
        ShowWindow(h, SW_SHOW);
    }
    let mut msg = zeroed();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        if IsDialogMessageW(h, &msg) == 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    UnregisterPowerSettingNotification(power);
    DeleteObject(edit_font);
    CloseHandle(event);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tray_modes() {
        let s = State {
            orig: guid(),
            day: guid(),
            night: guid(),
            h: Hours(1380, 480, 5, 0),
            legacy: false,
        };
        assert_eq!(mode(&s.day, Some(&s)).0, 2);
        assert_eq!(mode(&s.night, Some(&s)).0, 3);
        assert_eq!(mode(&s.orig, Some(&s)).0, 4);
        assert_eq!(mode("8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c", None).0, 2);
    }
    #[test]
    fn lock_and_window() {
        assert_eq!(LOCK_MS, 1_800_000);
        unsafe { show("test".into(), false, true).unwrap() }
    }
}
