//! macOS 原生能力 FFI：Vision OCR、屏幕枚举、权限预检、全屏检测、非激活窗口。
use std::ffi::{c_char, c_int, c_long, CStr, CString};
use std::os::raw::c_void;

extern "C" {
    fn vs_have_screen_capture() -> bool;
    fn vs_request_screen_capture() -> bool;
    fn vs_code_cdhash() -> *mut c_char;
    fn vs_is_trusted_ax() -> bool;
    fn vs_prompt_trusted_ax();
    fn vs_displays() -> *mut c_char;
    fn vs_mouse_display() -> c_int;
    fn vs_any_fullscreen(own_pid: c_long) -> bool;
    fn vs_show_no_activate(win: *mut c_void);
    #[allow(dead_code)]
    fn vs_hide_window(win: *mut c_void);
    fn vs_activate_app();
    fn vs_ocr_png(path: *const c_char, with_chinese: c_int) -> *mut c_char;
    fn vs_ocr_rgba(
        data: *const u8,
        len: i64,
        w: c_int,
        h: c_int,
        row_bytes: c_int,
        with_chinese: c_int,
    ) -> *mut c_char;
    fn vs_free(p: *mut c_void);
}

/// [{id,index,x,y,w,h,scale,pxW,pxH,main}]
pub fn displays_json() -> String {
    unsafe {
        let p = vs_displays();
        let s = CStr::from_ptr(p).to_string_lossy().into_owned();
        vs_free(p as *mut c_void);
        s
    }
}

pub fn mouse_display() -> usize {
    let i = unsafe { vs_mouse_display() };
    if i < 0 { 0usize } else { i as usize }
}

pub fn have_screen_capture() -> bool {
    unsafe { vs_have_screen_capture() }
}

/// 发起授权请求；已授权时立即返回 true。
pub fn request_screen_capture() -> bool {
    unsafe { vs_request_screen_capture() }
}

/// 当前二进制的 cdhash（ad-hoc 签名的 TCC 身份）。
pub fn code_cdhash() -> String {
    unsafe {
        let p = vs_code_cdhash();
        if p.is_null() {
            return String::new();
        }
        let s = CStr::from_ptr(p).to_string_lossy().into_owned();
        vs_free(p as *mut c_void);
        s
    }
}

pub fn is_trusted_ax() -> bool {
    unsafe { vs_is_trusted_ax() }
}

pub fn prompt_trusted_ax() {
    unsafe { vs_prompt_trusted_ax() }
}

pub fn any_fullscreen() -> bool {
    unsafe { vs_any_fullscreen(std::process::id() as c_long) }
}

/// 不抢占输入焦点地显示/隐藏窗口（NSWindow 指针）
pub fn show_no_activate(ns_win: *mut c_void) {
    unsafe { vs_show_no_activate(ns_win) }
}

#[allow(dead_code)]
pub fn hide_window(ns_win: *mut c_void) {
    unsafe { vs_hide_window(ns_win) }
}

/// 激活应用（把窗口带到前台，跨 Space 也可）。
pub fn activate_app() {
    unsafe { vs_activate_app() }
}

/// OCR（RGBA 字节）：返回 {"lines":[{"text","x","y","h"}]} 或 {"error":...}
pub fn ocr_rgba(
    data: Vec<u8>,
    w: i32,
    h: i32,
    row_bytes: i32,
    with_chinese: bool,
) -> Result<serde_json::Value, String> {
    unsafe {
        let p = vs_ocr_rgba(data.as_ptr(), data.len() as i64, w, h, row_bytes, with_chinese as c_int);
        if p.is_null() {
            return Err("ocr returned null".into());
        }
        let s = CStr::from_ptr(p).to_string_lossy().into_owned();
        vs_free(p as *mut c_void);
        serde_json::from_str(&s).map_err(|e| format!("ocr json: {e}"))
    }
}

/// OCR（PNG 文件）：返回 {"lines":[{"text","x","y","h"}]} 或 {"error":...}
pub fn ocr_png(path: &str, with_chinese: bool) -> Result<serde_json::Value, String> {
    let c = CString::new(path).map_err(|_| "bad path".to_string())?;
    unsafe {
        let p = vs_ocr_png(c.as_ptr(), with_chinese as c_int);
        if p.is_null() {
            return Err("ocr returned null".into());
        }
        let s = CStr::from_ptr(p).to_string_lossy().into_owned();
        vs_free(p as *mut c_void);
        serde_json::from_str(&s).map_err(|e| format!("ocr json: {e}"))
    }
}
