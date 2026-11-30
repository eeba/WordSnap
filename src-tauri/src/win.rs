//! 窗口管理：截图遮罩（覆盖鼠标所在显示器）、单词卡片、非激活提醒弹窗、复习窗口。
use crate::error::{AppError, AppResult};
use crate::native;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

#[derive(Clone, Copy)]
pub struct DisplayInfo {
    pub id: u32,
    pub index: usize,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub scale: f64,
    pub px_w: u32,
    pub px_h: u32,
}

pub fn displays() -> Vec<DisplayInfo> {
    let v: serde_json::Value = native::displays_json()
        .parse()
        .unwrap_or(serde_json::Value::Array(vec![]));
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|d| {
                    Some(DisplayInfo {
                        id: d.get("id")?.as_u64()? as u32,
                        index: d.get("index")?.as_u64()? as usize,
                        x: d.get("x")?.as_f64()?,
                        y: d.get("y")?.as_f64()?,
                        w: d.get("w")?.as_f64()?,
                        h: d.get("h")?.as_f64()?,
                        scale: d.get("scale")?.as_f64()?,
                        px_w: d.get("pxW")?.as_u64()? as u32,
                        px_h: d.get("pxH")?.as_u64()? as u32,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn mac_ns_window(w: &tauri::WebviewWindow) -> *mut std::os::raw::c_void {
    w.ns_window().unwrap_or(std::ptr::null_mut())
}

/// 在指定显示器创建截图遮罩窗口（先隐藏，前端图片就绪后 reveal）。
pub fn show_capture_overlay(app: &AppHandle, index: usize, url: &str) -> AppResult<()> {
    let ds = displays();
    let d = ds
        .into_iter()
        .nth(index)
        .ok_or_else(|| AppError::new("display", "显示器不存在"))?;
    let label = format!("capture-{index}");
    if let Some(w) = app.get_webview_window(&label) {
        let _ = w.close(); // 重建，避免旧状态
    }
    WebviewWindowBuilder::new(app, &label, WebviewUrl::App(url.into()))
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .shadow(false)
        .position(d.x, d.y)
        .inner_size(d.w, d.h)
        .visible(false)
        // 遮罩不激活应用（不抢前台），若首击被窗口激活吞掉，
        // 用户从其他应用按快捷键后的第一次框选就会「没反应」。
        .accept_first_mouse(true)
        .build()
        .map_err(|e| AppError::new("win", e.to_string()))?;
    Ok(())
}

/// 主线程执行闭包（AppKit 要求）。
fn on_main<F: FnOnce() + Send + 'static>(app: &AppHandle, f: F) {
    let a = app.clone();
    if let Err(e) = app.run_on_main_thread(move || {
        let _ = &a;
        f()
    }) {
        log::warn!("主线程派发失败: {e}");
    }
}

/// 前端背景图加载完成后调用：显示遮罩并置顶（接收 Esc 键）。
pub fn reveal_overlay(app: &AppHandle, label: &str) -> AppResult<()> {
    let w = app
        .get_webview_window(label)
        .ok_or_else(|| AppError::new("win", "遮罩窗口不存在"))?;
    w.show().map_err(|e| AppError::new("win", e.to_string()))?;
    let a = app.clone();
    let l = label.to_string();
    on_main(app, move || {
        if let Some(w) = a.get_webview_window(&l) {
            native::show_no_activate(mac_ns_window(&w));
            let _ = w.set_focus();
        }
        log::info!("遮罩已显示: {l}");
    });
    Ok(())
}

pub fn close_label(app: &AppHandle, label: &str) {
    if let Some(w) = app.get_webview_window(label) {
        let _ = w.close();
    }
}

/// 单词卡片窗口（非激活显示，不打断用户当前输入）。
pub fn show_card(app: &AppHandle) -> AppResult<()> {
    // 已有卡片窗口 → 复用：通知页面重新拉取 pending 数据并置顶显示。
    // （close 是异步的，同名窗口存在时立即 build 会失败）
    if let Some(w) = app.get_webview_window("card") {
        use tauri::Emitter;
        let _ = w.emit("card-refresh", ());
        let a = app.clone();
        on_main(app, move || {
            if let Some(w) = a.get_webview_window("card") {
                let _ = w.show();
                native::show_no_activate(mac_ns_window(&w));
                native::activate_app();
                let _ = w.set_focus();
            }
        });
        return Ok(());
    }
    let (main_disp, _m_idx) = {
        let ds = displays();
        let mi = native::mouse_display().min(ds.len().saturating_sub(1));
        (ds.get(mi).copied(), mi)
    };
    let (dw, dh, ox, oy) = main_disp.map(|d| (d.w, d.h, d.x, d.y)).unwrap_or((1440.0, 900.0, 0.0, 0.0));
    let cw = 480.0f64;
    let chh = 640.0f64;
    let (cx, cy) = if dw - cw > 600.0 {
        (ox + dw - cw - 48.0, oy + (dh - chh) / 2.0)
    } else {
        (ox + (dw - cw) / 2.0, oy + (dh - chh) / 2.0)
    };

    WebviewWindowBuilder::new(app, "card", WebviewUrl::App("card.html".into()))
        .title("单词卡片")
        .decorations(false)
        .transparent(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .inner_size(cw, chh)
        .position(cx, cy)
        .visible(false)
        .build()
        .map_err(|e| AppError::new("win", e.to_string()))?;
    Ok(())
}

/// 通用非激活弹窗（reminder）。
/// 已存在 → 复用窗口并经 `popup-data` 事件下发新参数（close 异步，立即重建同名窗口会失败）；
/// 不存在 → 按 url 新建。
pub fn show_popup(app: &AppHandle, label: &str, url: &str, w: f64, h: f64) -> AppResult<()> {
    use tauri::Emitter;
    if let Some(existing) = app.get_webview_window(label) {
        let payload = url.split_once('?').map(|(_, q)| q.to_string()).unwrap_or_default();
        let _ = existing.emit("popup-ready", &payload);
        return Ok(());
    }
    let ds = displays();
    let d = ds.get(native::mouse_display().min(ds.len().saturating_sub(1))).cloned();
    let (dw, dh, ox, oy) = d.map(|d| (d.w, d.h, d.x, d.y)).unwrap_or((1440.0, 900.0, 0.0, 0.0));
    let x = ox + dw - w - 28.0;
    let y = oy + dh - h - 64.0;
    WebviewWindowBuilder::new(app, label, WebviewUrl::App(url.into()))
        .title("WordSnap")
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .shadow(false)
        .inner_size(w, h)
        .position(x, y)
        .visible(false)
        // 提醒弹窗非激活显示（不抢焦点），首击必须直达网页按钮，
        // 否则点「开始复习」等按钮要连点两次才生效。
        .accept_first_mouse(true)
        .build()
        .map_err(|e| AppError::new("win", e.to_string()))?;
    Ok(())
}

/// 弹窗内容就绪后显示。
/// `focus=false`：非激活显示（后台定时提醒，不抢前台 app 焦点）。
/// `focus=true`：激活 app 并成为 key window。卡片里有可编辑输入框，
/// 非激活窗口收不到键盘输入（tao 的 acceptsFirstMouse 会把点击透传给
/// 网页但不激活窗口），必须激活后才能输入；卡片只在用户主动取词后出现，
/// 此时聚焦是符合预期的。
fn show_ready(app: &AppHandle, label: &str, focus: bool) -> AppResult<()> {
    let w = app
        .get_webview_window(label)
        .ok_or_else(|| AppError::new("win", "窗口不存在"))?;
    w.show().map_err(|e| AppError::new("win", e.to_string()))?;
    let a = app.clone();
    let l = label.to_string();
    on_main(app, move || {
        if let Some(w) = a.get_webview_window(&l) {
            native::show_no_activate(mac_ns_window(&w));
            if focus {
                native::activate_app();
                let _ = w.set_focus();
            }
        }
    });
    Ok(())
}

/// 提醒弹窗内容就绪后显示（不激活 app）。
pub fn popup_ready(app: &AppHandle, label: &str) -> AppResult<()> {
    show_ready(app, label, false)
}

/// 卡片内容就绪后显示（激活并聚焦，保证可输入）。
pub fn card_show(app: &AppHandle) -> AppResult<()> {
    show_ready(app, "card", true)
}

/// 打开（或唤醒）复习窗口。
pub fn open_review(app: &AppHandle) -> AppResult<()> {
    if let Some(w) = app.get_webview_window("review") {
        let _ = w.show();
        let _ = w.set_focus();
        return Ok(());
    }
    WebviewWindowBuilder::new(app, "review", WebviewUrl::App("review.html".into()))
        .title("复习")
        .decorations(true)
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(true)
        .inner_size(560.0, 660.0)
        .center()
        .visible(true)
        .build()
        .map_err(|e| AppError::new("win", e.to_string()))?;
    Ok(())
}

/// 显示主窗口（托盘/二次启动）。
pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}
