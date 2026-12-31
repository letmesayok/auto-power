use super::*;
use windows_sys::Win32::{
    Graphics::Gdi::*,
    UI::{Controls::DRAWITEMSTRUCT, HiDpi::GetDpiForSystem},
};
const WHITE: u32 = 0xffffff;
const INK: u32 = 0x192239;
const MUTED: u32 = 0x58657b;
const BLUE: u32 = 0x365edb;
const FIELD: u32 = 0xf2f5fa;
const SIDE: u32 = 0xeaf0fe;
const WIDTH: i32 = 724;
const HEIGHT: i32 = 454;
fn px(x: i32) -> i32 {
    (x * unsafe { GetDpiForSystem() } as i32 + 48) / 96
}
fn rgb(c: u32) -> u32 {
    c.swap_bytes() >> 8
}
fn rect(x: i32, y: i32, width: i32, height: i32) -> RECT {
    RECT {
        left: px(x),
        top: px(y),
        right: px(x + width),
        bottom: px(y + height),
    }
}
unsafe fn font(size: i32, weight: i32, face: &str) -> HFONT {
    CreateFontW(
        -px(size),
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        w(face).as_ptr(),
    )
}
struct Canvas(HDC);
impl Canvas {
    unsafe fn block(&self, x: i32, y: i32, width: i32, height: i32, r: i32, c: u32) {
        let dc = self.0;
        let b = SelectObject(dc, GetStockObject(DC_BRUSH));
        let p = SelectObject(dc, GetStockObject(NULL_PEN));
        SetDCBrushColor(dc, rgb(c));
        let a = rect(x, y, width, height);
        RoundRect(
            dc,
            a.left,
            a.top,
            a.right + 1,
            a.bottom + 1,
            px(r * 2),
            px(r * 2),
        );
        SelectObject(dc, b);
        SelectObject(dc, p);
    }
    unsafe fn label(
        &self,
        s: &str,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        size: i32,
        c: u32,
        bold: bool,
        center: bool,
    ) {
        let face = if s.starts_with(|c: char| ('\u{e000}'..='\u{f8ff}').contains(&c)) {
            "Segoe MDL2 Assets"
        } else {
            "Microsoft YaHei UI"
        };
        let f = font(size, if bold { 700 } else { 400 }, face);
        let prev = SelectObject(self.0, f);
        SetBkMode(self.0, TRANSPARENT as _);
        SetTextColor(self.0, rgb(c));
        DrawTextW(
            self.0,
            w(s).as_ptr(),
            -1,
            &mut rect(x, y, width, height),
            DT_NOPREFIX
                | DT_SINGLELINE
                | DT_END_ELLIPSIS
                | DT_VCENTER
                | if center { DT_CENTER } else { 0 },
        );
        SelectObject(self.0, prev);
        DeleteObject(f);
    }
}
pub(super) unsafe fn init(h: HWND) -> HFONT {
    let mut a = rect(0, 0, WIDTH, HEIGHT);
    AdjustWindowRectEx(
        &mut a,
        GetWindowLongW(h, GWL_STYLE) as _,
        0,
        GetWindowLongW(h, GWL_EXSTYLE) as _,
    );
    let (width, height) = (a.right - a.left, a.bottom - a.top);
    let mut desk: RECT = zeroed();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut desk as *mut RECT as _, 0);
    MoveWindow(
        h,
        desk.left + (desk.right - desk.left - width) / 2,
        desk.top + ((desk.bottom - desk.top - height) / 2).max(0),
        width,
        height,
        0,
    );
    let f = font(17, 600, "Segoe UI");
    for (k, x, y, ww, hh) in [
        (20, 24, 211, 188, 42),
        (21, 24, 263, 188, 42),
        (22, 24, 385, 188, 42),
        (23, 596, 27, 88, 42),
        (10, 592, 130, 88, 24),
        (11, 592, 184, 88, 24),
        (12, 594, 286, 42, 24),
        (13, 594, 340, 42, 24),
    ] {
        let ctl = GetDlgItem(h, k);
        MoveWindow(ctl, px(x), px(y), px(ww), px(hh), 0);
        if k < 20 {
            SendMessageW(ctl, WM_SETFONT, f as _, 0);
            SendMessageW(ctl, 0xc5, if k < 12 { 5 } else { 2 }, 0);
        }
    }
    f
}
pub(super) unsafe fn paint(h: HWND, target: HDC, enabled: bool) {
    let mut ps = zeroed();
    let dc = if target.is_null() {
        BeginPaint(h, &mut ps)
    } else {
        target
    };
    let (width, height) = (px(WIDTH), px(HEIGHT));
    let mem = CreateCompatibleDC(dc);
    let bmp = CreateCompatibleBitmap(dc, width, height);
    let old = SelectObject(mem, bmp);
    let c = Canvas(mem);
    c.block(0, 0, WIDTH, HEIGHT, 0, SIDE);
    c.block(236, 10, 478, 434, 16, WHITE);
    let status = get(h, 102);
    let (mode, name) = status.split_once("  ·  ").unwrap_or((&status, ""));
    let low = mode == "低功耗";
    let (accent, glyph) = if low {
        (0x087863, "\u{e708}")
    } else if mode == "其他方案" {
        (MUTED, "\u{e7e8}")
    } else {
        (BLUE, "\u{e945}")
    };
    c.block(25, 31, 52, 52, 15, accent);
    c.label(glyph, 25, 31, 52, 52, 28, WHITE, false, true);
    c.label("当前电源模式", 88, 31, 134, 52, 14, MUTED, false, false);
    c.label(mode, 24, 98, 202, 43, 29, INK, true, false);
    let info = get(h, 103);
    let next = info
        .split_once("下次定时切换  ")
        .map(|(_, time)| format!("下次切换  {time}"))
        .unwrap_or_else(|| info.clone());
    if mode != name && !name.is_empty() {
        c.label(name, 25, 142, 204, 23, 13, MUTED, false, false);
    }
    c.label(
        &next,
        25,
        if mode == name { 145 } else { 168 },
        204,
        24,
        14,
        MUTED,
        false,
        false,
    );
    c.label("\u{e73e}", 22, 338, 24, 25, 15, 0x087863, false, true);
    c.label(
        if enabled {
            "全天保持唤醒"
        } else {
            "启用后全天保持唤醒"
        },
        51,
        338,
        160,
        25,
        14,
        MUTED,
        false,
        false,
    );
    c.block(24, 376, 188, 1, 0, 0xd4def3);
    if !enabled {
        c.label(
            "关闭窗口后收进系统托盘",
            24,
            385,
            192,
            42,
            13,
            MUTED,
            false,
            false,
        );
    }
    c.label("自动切换", 264, 26, 260, 42, 21, INK, true, false);
    c.label(
        if enabled {
            "如需修改，请先停用自动切换"
        } else {
            "设置昼夜时段后，打开右侧开关"
        },
        265,
        66,
        412,
        22,
        13,
        MUTED,
        false,
        false,
    );
    for (y, t) in [(96, "切换时间"), (252, "显示器熄屏")] {
        c.label(t, 265, y, 180, 22, 13, BLUE, true, false);
        c.block(265, y + 73, 420, 1, 0, 0xe9edf4);
    }
    for (idx, (y, sym, title, desc)) in [
        (142, "\u{e708}", "进入低功耗", "切换到平衡方案"),
        (196, "\u{e706}", "恢复白天模式", "沿用启用前的方案"),
        (298, "\u{e7f4}", "夜间熄屏", "闲置和锁屏时生效"),
        (352, "\u{e72e}", "白天锁屏熄屏", "设为 0 则不熄屏"),
    ]
    .into_iter()
    .enumerate()
    {
        c.label(sym, 262, y - 17, 28, 34, 19, MUTED, false, true);
        c.label(title, 300, y - 22, 245, 23, 15, INK, true, false);
        c.label(desc, 300, y + 1, 272, 20, 13, MUTED, false, false);
        let focus = windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus()
            == GetDlgItem(h, 10 + idx as i32);
        c.block(
            587,
            y - 18,
            98,
            36,
            8,
            if focus {
                BLUE
            } else if enabled {
                FIELD
            } else {
                0xc6d1e6
            },
        );
        c.block(588, y - 17, 96, 34, 7, FIELD);
        if enabled {
            let raw = get(h, 10 + idx as i32);
            let value = match idx {
                3 if raw == "0" => "从不".to_owned(),
                2 | 3 => format!("{raw} 分钟"),
                _ => raw,
            };
            c.label(&value, 588, y - 17, 96, 34, 16, INK, true, true);
        } else if idx >= 2 {
            c.label("分钟", 638, y - 17, 40, 34, 13, MUTED, false, true);
        }
    }
    let msg = get(h, 113);
    c.block(262, 390, 426, 38, 9, 0xf1f5ff);
    c.label("\u{e946}", 270, 390, 27, 38, 16, BLUE, false, true);
    c.label(
        if msg.is_empty() {
            "连续锁屏 30 分钟后进入低功耗，解锁后按时段恢复"
        } else {
            &msg
        },
        302,
        390,
        380,
        38,
        13,
        if msg.is_empty() { MUTED } else { BLUE },
        false,
        false,
    );
    BitBlt(dc, 0, 0, width, height, mem, 0, 0, SRCCOPY);
    SelectObject(mem, old);
    DeleteObject(bmp);
    DeleteDC(mem);
    if target.is_null() {
        EndPaint(h, &ps);
    }
}
pub(super) unsafe fn button(b: &DRAWITEMSTRUCT) {
    let c = Canvas(b.hDC);
    let k = b.CtlID;
    let off = b.itemState & 4 != 0;
    let down = b.itemState & 1 != 0;
    let focused = b.itemState & 16 != 0;
    let label = get(GetParent(b.hwndItem), k as i32);
    let switch = k == 23;
    let bg = if switch { WHITE } else { SIDE };
    let bgbrush = GetStockObject(DC_BRUSH);
    SetDCBrushColor(b.hDC, rgb(bg));
    FillRect(b.hDC, &b.rcItem, bgbrush);
    if switch {
        let on = label.starts_with("停用");
        c.label(
            if on { "已开启" } else { "已停用" },
            0,
            0,
            45,
            42,
            13,
            MUTED,
            false,
            false,
        );
        c.block(
            46,
            9,
            42,
            24,
            12,
            if off {
                0xc5cbd5
            } else if down {
                0x2144a9
            } else if on {
                BLUE
            } else {
                0x8995a9
            },
        );
        c.block(if on { 67 } else { 49 }, 12, 18, 18, 9, WHITE);
    } else {
        let (fill, txt) = if off {
            (0xdfe6f6, 0x68758d)
        } else if k == 20 {
            (if down { 0x2446aa } else { BLUE }, WHITE)
        } else if k == 21 {
            (if down { 0xd7e2ff } else { WHITE }, INK)
        } else {
            (if down { 0xd7e2ff } else { SIDE }, BLUE)
        };
        c.block(0, 0, 188, 42, 10, fill);
        c.label(&label, 0, 0, 188, 42, 15, txt, k == 20, true);
    }
    if focused {
        let mut r = b.rcItem;
        InflateRect(&mut r, -3, -3);
        DrawFocusRect(b.hDC, &r);
    }
}
pub(super) unsafe fn field(dc: HDC) -> isize {
    SetTextColor(dc, rgb(INK));
    SetBkColor(dc, rgb(FIELD));
    SetDCBrushColor(dc, rgb(FIELD));
    GetStockObject(DC_BRUSH) as _
}

#[cfg(test)]
pub(super) unsafe fn capture(h: HWND, file: &Path) {
    SetWindowPos(
        h,
        null_mut(),
        -8000,
        -8000,
        0,
        0,
        SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
    );
    ShowWindow(h, SW_SHOWNOACTIVATE);
    let (width, height) = (px(WIDTH), px(HEIGHT));
    let dc = CreateCompatibleDC(null_mut());
    let mut info: BITMAPINFO = zeroed();
    let size = 4 * width * height;
    info.bmiHeader.biSize = 40;
    info.bmiHeader.biWidth = width;
    info.bmiHeader.biHeight = height;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    let mut bits = null_mut();
    let bmp = CreateDIBSection(dc, &info, 0, &mut bits, null_mut(), 0);
    let prev = SelectObject(dc, bmp);
    SendMessageW(h, WM_PRINTCLIENT, dc as _, 4);
    for k in [10, 11, 12, 13, 20, 21, 22, 23] {
        let item = GetDlgItem(h, k);
        if IsWindowVisible(item) == 0 {
            continue;
        }
        let mut r = zeroed();
        GetWindowRect(item, &mut r);
        let mut pt = POINT {
            x: r.left,
            y: r.top,
        };
        ScreenToClient(h, &mut pt);
        let save = SaveDC(dc);
        SetViewportOrgEx(dc, pt.x, pt.y, null_mut());
        IntersectClipRect(dc, 0, 0, r.right - r.left, r.bottom - r.top);
        SendMessageW(item, WM_PRINTCLIENT, dc as _, 4);
        RestoreDC(dc, save);
    }
    GdiFlush();
    let mut buf = b"BM".to_vec();
    for a in [
        size + 54,
        0,
        54,
        40,
        width,
        height,
        0x200001,
        0,
        size,
        0,
        0,
        0,
        0,
    ] {
        buf.extend(a.to_le_bytes())
    }
    buf.extend(std::slice::from_raw_parts(bits as *const u8, size as usize));
    fs::write(file, buf).unwrap();
    SelectObject(dc, prev);
    DeleteObject(bmp);
    DeleteDC(dc);
}
