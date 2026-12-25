//! Windows 无边框窗口顶部那 1px 深色长条的修边。
//!
//! winit 在 WM_NCCALCSIZE 里把客户区顶边下移 1px（用于露出投影），
//! 那 1px 是非客户区，浅色主题下被 DWM 画成深色条。这里接管窗口过程，
//! 对 WM_NCCALCSIZE 直接返回 0 让客户区铺满整个窗口，其余消息原样转发。
//! 代价：系统投影不再可见。
//! 移植自 WindInput_Dict/src/win_edge.rs，标题改为本程序标题。

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

const WINDOW_TITLE: &str = crate::APP_TITLE;
const GWLP_WNDPROC: i32 = -4;
const WM_NCCALCSIZE: u32 = 0x0083;
const WM_INPUT: u32 = 0x00FF;
const SWP_FRAMECHANGED: u32 = 0x0002 | 0x0001 | 0x0004 | 0x0020;

/// 原窗口过程挂在窗口属性上（每个窗口一份，互不干扰）。
static PROP_NAME: &[u16] = &[
    b'T' as u16, b'y' as u16, b'p' as u16, b'i' as u16, b'n' as u16, b'g' as u16, b'E' as u16,
    b'd' as u16, b'g' as u16, b'e' as u16, b'O' as u16, b'l' as u16, b'd' as u16, b'P' as u16,
    b'r' as u16, b'o' as u16, b'c' as u16, 0,
];

static DONE: AtomicBool = AtomicBool::new(false);
static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);

#[link(name = "user32")]
unsafe extern "system" {
    fn EnumWindows(cb: extern "system" fn(isize, isize) -> i32, lparam: isize) -> i32;
    fn GetWindowTextW(hwnd: isize, buf: *mut u16, max: i32) -> i32;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    fn GetWindowLongPtrW(hwnd: isize, index: i32) -> isize;
    fn SetWindowLongPtrW(hwnd: isize, index: i32, value: isize) -> isize;
    fn SetWindowPos(hwnd: isize, after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    fn CallWindowProcW(prev: isize, hwnd: isize, msg: u32, wp: usize, lp: isize) -> isize;
    fn GetPropW(hwnd: isize, name: *const u16) -> isize;
    fn SetPropW(hwnd: isize, name: *const u16, data: isize) -> i32;
}

unsafe extern "system" fn wnd_proc(hwnd: isize, msg: u32, wp: usize, lp: isize) -> isize {
    if msg == WM_NCCALCSIZE && wp != 0 {
        return 0;
    }
    if msg == WM_INPUT {
        crate::input::keyboard_hook::on_raw_input(lp);
    }
    let old = unsafe { GetPropW(hwnd, PROP_NAME.as_ptr()) };
    if old == 0 {
        return 0;
    }
    unsafe { CallWindowProcW(old, hwnd, msg, wp, lp) }
}

/// 去掉顶部 1px 非客户区。按标题找窗口，找不到就下次帧再试（成功才置位）。
pub fn fix_top_edge() {
    if DONE.load(Ordering::Relaxed) {
        return;
    }
    let hwnd = fix_title(WINDOW_TITLE);
    if hwnd != 0 {
        MAIN_HWND.store(hwnd, Ordering::Relaxed);
        DONE.store(true, Ordering::Relaxed);
    }
}

/// 按标题修复当前进程某个无边框窗口的顶部 1px 深色条。
pub fn fix_window_top_edge(title: &str) {
    let _ = fix_title(title);
}

/// 主窗口句柄（fix_top_edge 成功后可用），Raw Input 注册需要。
pub fn main_hwnd() -> isize {
    MAIN_HWND.load(Ordering::Relaxed)
}

struct FindCtx<'a> {
    pid: u32,
    title: &'a [u16],
    found: isize,
}

extern "system" fn enum_proc(hwnd: isize, lparam: isize) -> i32 {
    let ctx = unsafe { &mut *(lparam as *mut FindCtx<'_>) };
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if pid == ctx.pid {
        let mut buf = [0u16; 256];
        let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if n > 0 {
            let got = &buf[..n as usize];
            if got == ctx.title {
                ctx.found = hwnd;
                return 0;
            }
        }
    }
    1
}

fn fix_title(title: &str) -> isize {
    let title_wide: Vec<u16> = OsStr::new(title).encode_wide().collect();
    let mut ctx = FindCtx {
        pid: std::process::id(),
        title: &title_wide,
        found: 0,
    };
    unsafe {
        EnumWindows(enum_proc, (&mut ctx as *mut FindCtx<'_>) as isize);
    }
    let hwnd = ctx.found;
    if hwnd == 0 {
        return 0;
    }
    unsafe {
        let old = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
        if old == 0 || GetPropW(hwnd, PROP_NAME.as_ptr()) != 0 {
            return hwnd;
        }
        SetPropW(hwnd, PROP_NAME.as_ptr(), old);
        SetWindowLongPtrW(hwnd, GWLP_WNDPROC, wnd_proc as *const () as usize as isize);
        SetWindowPos(hwnd, 0, 0, 0, 0, 0, SWP_FRAMECHANGED);
        hwnd
    }
}
