//! WordSnap 应用装配：窗口事件、托盘、快捷键、调度器、命令注册。
mod commands;
mod db;
mod dict;
mod error;
mod extract;
mod native;
mod review;
mod scheduler;
mod screenshot;
mod settings;
mod sm2;
mod vocab;
mod win;

use commands::AppState;
use db::Db;
use dict::Ecdict;
use error::{AppError, AppResult};
use scheduler::Scheduler;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{Manager, RunEvent};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut};

pub fn app_data_dir(app: &tauri::AppHandle) -> PathBuf {
    let dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| dirs::home_dir().unwrap_or_default().join(".wordsnap"));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn db_path(app: &tauri::AppHandle) -> PathBuf {
    app_data_dir(app).join("wordsnap.db")
}

#[cfg(test)]
mod shortcut_tests {
    use super::*;

    #[test]
    fn parses_default_combo() {
        let sc = parse_shortcut("Alt+Shift+S").unwrap();
        assert_eq!(sc.key, Code::KeyS);
        assert!(sc.mods.alt());
        assert!(sc.mods.shift());
    }

    #[test]
    fn parses_digits_and_names() {
        assert_eq!(parse_shortcut("Cmd+1").unwrap().key, Code::Digit1);
        assert_eq!(parse_shortcut("Ctrl+Space").unwrap().key, Code::Space);
        assert_eq!(parse_shortcut("Alt+KeyG").unwrap().key, Code::KeyG);
        assert_eq!(parse_shortcut("Cmd+Shift+ArrowUp").unwrap().key, Code::ArrowUp);
        assert_eq!(parse_shortcut("Alt+F5").unwrap().key, Code::F5);
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse_shortcut("Alt+NotAKey").is_err());
        assert!(parse_shortcut("Alt+Shift").is_err()); // 缺主键
    }

    #[test]
    fn formats_shortcut_for_tray_display() {
        assert_eq!(shortcut_display("Alt+Shift+S"), "⌥⇧S");
        assert_eq!(shortcut_display("Alt+Ctrl+A"), "⌃⌥A");
        assert_eq!(shortcut_display("Cmd+Shift+G"), "⇧⌘G");
        assert_eq!(shortcut_display("Cmd+1"), "⌘1");
        assert_eq!(shortcut_display("Ctrl+Space"), "⌃Space");
        assert_eq!(shortcut_display("Alt+KeyG"), "⌥G");
        assert_eq!(shortcut_display("Cmd+ArrowUp"), "⌘↑");
    }
}

/// 把用户侧按键名归一化为 keyboard-types 的 W3C Code 名（S→KeyS、1→Digit1…）。
fn normalize_key(part: &str) -> String {
    // 已是 W3C Code 名（如 KeyG、Digit1、ArrowUp）则原样透传
    if part.parse::<Code>().is_ok() {
        return part.to_string();
    }
    let lower = part.to_lowercase();
    let chars: Vec<char> = lower.chars().collect();
    if chars.len() == 1 {
        let c = chars[0];
        if c.is_ascii_alphabetic() {
            return format!("Key{}", c.to_ascii_uppercase());
        }
        if c.is_ascii_digit() {
            return format!("Digit{c}");
        }
    }
    match lower.as_str() {
        "space" => "Space".into(),
        "enter" | "return" => "Enter".into(),
        "esc" | "escape" => "Escape".into(),
        "tab" => "Tab".into(),
        "backspace" => "Backspace".into(),
        "delete" | "del" => "Delete".into(),
        "up" | "arrowup" => "ArrowUp".into(),
        "down" | "arrowdown" => "ArrowDown".into(),
        "left" | "arrowleft" => "ArrowLeft".into(),
        "right" | "arrowright" => "ArrowRight".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        "pageup" => "PageUp".into(),
        "pagedown" => "PageDown".into(),
        other => {
            if let Some(n) = other.strip_prefix('f') {
                if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) {
                    if let Ok(num) = n.parse::<u32>() {
                        if (1..=24).contains(&num) {
                            return format!("F{num}");
                        }
                    }
                }
            }
            other.to_string()
        }
    }
}

/// 解析快捷键字符串（"Alt+Shift+S" / "Cmd+Shift+G" …）。
fn parse_shortcut(s: &str) -> AppResult<Shortcut> {
    let mut mods = Modifiers::empty();
    let mut code: Option<Code> = None;
    for part in s.split('+') {
        let token = part.trim();
        match token.to_lowercase().as_str() {
            "alt" | "option" | "opt" => mods |= Modifiers::ALT,
            "shift" => mods |= Modifiers::SHIFT,
            "cmd" | "command" | "meta" | "super" => mods |= Modifiers::META,
            "ctrl" | "control" => mods |= Modifiers::CONTROL,
            other => {
                let name = normalize_key(token);
                code = Some(
                    name.parse::<Code>()
                        .map_err(|_| AppError::new("shortcut", format!("无法解析按键 {other}")))?,
                );
            }
        }
    }
    let code = code.ok_or_else(|| AppError::new("shortcut", "缺少主按键"))?;
    Ok(Shortcut::new(Some(mods), code))
}

pub fn rebind_shortcut(app: &tauri::AppHandle, sc: &str) -> AppResult<()> {
    let gs = app.global_shortcut();
    // 先注销旧的全部（忽略错误），再注册新的
    let _ = gs.unregister_all();
    let shortcut = parse_shortcut(sc)?;
    let sc_c = shortcut;
    let app_c = app.clone();
    gs.on_shortcut(sc_c, move |_app, _s, ev| {
        use tauri_plugin_global_shortcut::ShortcutState;
        if ev.state() == ShortcutState::Pressed {
            let app = app_c.clone();
            tauri::async_runtime::spawn(async move {
                capture_entry(&app).await;
            });
        }
    })
    .map_err(|e| {
        AppError::new("shortcut", format!("快捷键 {sc} 注册失败（可能与其他应用冲突）: {e}"))
    })?;
    refresh_tray_menu(app, sc);
    log::info!("全局快捷键已注册: {sc}");
    Ok(())
}

/// "Alt+Shift+S" → "⌥⇧S"（托盘菜单展示用，修饰键按 macOS 惯例 ⌃⌥⇧⌘ 排序）。
fn shortcut_display(s: &str) -> String {
    let (mut ctrl, mut alt, mut shift, mut cmd) = (false, false, false, false);
    let mut key = String::new();
    for part in s.split('+') {
        match part.trim().to_lowercase().as_str() {
            "ctrl" | "control" => ctrl = true,
            "alt" | "option" | "opt" => alt = true,
            "shift" => shift = true,
            "cmd" | "command" | "meta" | "super" => cmd = true,
            other => {
                let chars: Vec<char> = other.chars().collect();
                key = if chars.len() == 1 {
                    chars[0].to_ascii_uppercase().to_string()
                } else if let Some(rest) = other.strip_prefix("key") {
                    rest.to_ascii_uppercase()
                } else if let Some(rest) = other.strip_prefix("digit") {
                    rest.to_string()
                } else {
                    match other {
                        "space" => "Space".into(),
                        "enter" | "return" => "↩".into(),
                        "tab" => "⇥".into(),
                        "esc" | "escape" => "⎋".into(),
                        "arrowleft" => "←".into(),
                        "arrowup" => "↑".into(),
                        "arrowright" => "→".into(),
                        "arrowdown" => "↓".into(),
                        "home" => "↖".into(),
                        "end" => "↘".into(),
                        "pageup" => "⇞".into(),
                        "pagedown" => "⇟".into(),
                        "backspace" | "delete" => "⌫".into(),
                        o => o.to_string(),
                    }
                };
            }
        }
    }
    let mut out = String::new();
    if ctrl { out.push('⌃'); }
    if alt { out.push('⌥'); }
    if shift { out.push('⇧'); }
    if cmd { out.push('⌘'); }
    out.push_str(&key);
    out
}

/// 打开主窗口：从托盘（Accessory 状态）唤起时恢复 Dock 图标并激活到前台。
fn open_main_front(app: &tauri::AppHandle) {
    use tauri::ActivationPolicy;
    let _ = app.set_activation_policy(ActivationPolicy::Regular);
    win::show_main(app);
    native::activate_app();
}

/// 托盘菜单句柄（供快捷键变更后刷新文案）。macOS 菜单操作须在主线程。
pub struct TrayMenu(pub tauri::menu::Menu<tauri::Wry>);

/// 按当前快捷键刷新托盘菜单里的"捕获单词"文案。
pub fn refresh_tray_menu(app: &tauri::AppHandle, sc: &str) {
    let Some(state) = app.try_state::<TrayMenu>() else { return };
    let menu = state.0.clone();
    let text = format!("捕获单词  {}", shortcut_display(sc));
    if let Err(e) = app.run_on_main_thread(move || {
        if let Some(tauri::menu::MenuItemKind::MenuItem(item)) = menu.get("capture") {
            let _ = item.set_text(text);
        }
    }) {
        log::warn!("托盘菜单刷新失败: {e}");
    }
}

fn build_tray(app: &tauri::AppHandle) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    let sc = {
        let state = app.state::<AppState>();
        settings::load(&state.db).shortcut
    };
    let i_capture = MenuItem::with_id(
        app,
        "capture",
        format!("捕获单词  {}", shortcut_display(&sc)),
        true,
        None::<&str>,
    )?;
    let i_review = MenuItem::with_id(app, "review", "开始复习", true, None::<&str>)?;
    let i_open = MenuItem::with_id(app, "open", "打开 WordSnap", true, None::<&str>)?;
    let i_quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&i_capture, &i_review, &i_open, &i_quit])?;
    app.manage(TrayMenu(menu.clone()));
    // 单色模板图标：macOS 按菜单栏深浅色自动反色
    let icon = tauri::image::Image::from_bytes(include_bytes!("../icons/tray.png"))
        .expect("tray.png 内嵌失败");
    TrayIconBuilder::new()
        .icon(icon)
        .icon_as_template(true)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .tooltip("WordSnap")
        .on_tray_icon_event(|tray, ev| {
            // 左键单击 → 打开主窗口；右键保持弹出菜单
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = ev
            {
                open_main_front(tray.app_handle());
            }
        })
        .on_menu_event(|app, ev| match ev.id.as_ref() {
            "capture" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    capture_entry(&app).await;
                });
            }
            "review" => {
                let _ = win::open_review(app);
                let _ = tauri::Emitter::emit(app, "review-open", ());
            }
            "open" => open_main_front(app),
            "quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .build(app)?;
    Ok(())
}

/// 屏幕录制权限：确保拿到可用授权。
///
/// ad-hoc 签名的 TCC 身份是 cdhash，重建后旧条目在系统设置里仍显示为「开」
/// 但实际已失效（preflight 返回 false，系统也不再弹窗）——发现授权属于旧构建
/// 就清掉旧条目、重新发起授权；授权对运行中进程不生效，所以用新进程探测到
/// 授权已落地后自动重启应用。
pub fn ensure_screen_capture(app: &tauri::AppHandle) {
    static WATCHING: AtomicBool = AtomicBool::new(false);
    static SELF_HEALED: AtomicBool = AtomicBool::new(false);
    if native::have_screen_capture() {
        remember_screen_grant(app);
        return;
    }
    // 当前构建没有有效授权。ad-hoc 签名的授权按 cdhash 记录，重建后系统设置里
    // 可能残留「开关为开但已失效」的旧条目；每次进程启动首次发现缺权限时，
    // 一律清掉旧条目并打开系统设置，避免用户被陈旧开关误导。
    if !SELF_HEALED.swap(true, Ordering::SeqCst) {
        let cur = native::code_cdhash();
        let prev = stored_screen_cdhash(app);
        log::warn!("屏幕录制授权无效（标记 {prev} → 当前 {cur}），清理旧条目并重新授权");
        reset_screen_capture_entry(app);
        clear_stored_screen_cdhash(app);
        open_screen_capture_settings();
    }
    let granted = native::request_screen_capture();
    log::warn!("缺少屏幕录制权限，已发起系统授权请求（granted={granted}）");
    if granted {
        remember_screen_grant(app);
        log::info!("屏幕录制权限已授予，重启应用以生效");
        tauri::async_runtime::spawn({
            let handle = app.clone();
            async move {
                tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                handle.restart();
            }
        });
        return;
    }
    if WATCHING.swap(true, Ordering::SeqCst) {
        return; // 已有监视任务在跑
    }
    tauri::async_runtime::spawn({
        let handle = app.clone();
        async move {
            // 30 分钟内每 2s 用一个新进程探测；运行中进程的 TCC 结果是缓存的，
            // 只有新进程才能看到刚授予的权限。
            for _ in 0..900 {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                if probe_screen_capture() && probe_screen_capture() {
                    log::info!("屏幕录制权限已授予，重启应用以生效");
                    remember_screen_grant(&handle);
                    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                    handle.restart();
                }
            }
            log::warn!("等待屏幕录制授权超时，下次取词时重试");
            WATCHING.store(false, Ordering::SeqCst);
        }
    });
}

/// 用户点「去授权」：清掉本应用的旧授权条目，重新请求并打开系统设置面板。
/// 系统设置里残留的失效条目（开关为开但 cdhash 不匹配）是「已授权仍报错」的根源。
pub fn request_screen_capture_now(app: &tauri::AppHandle) {
    if native::have_screen_capture() {
        remember_screen_grant(app);
        return;
    }
    reset_screen_capture_entry(app);
    clear_stored_screen_cdhash(app);
    let granted = native::request_screen_capture();
    open_screen_capture_settings();
    log::info!("已发起屏幕录制授权请求（granted={granted}）并打开系统设置");
    ensure_screen_capture(app);
}

/// 屏幕录制授权是否对「新进程」生效（供 --screen-probe 子进程与测试调用）。
pub fn screen_capture_granted() -> bool {
    native::have_screen_capture()
}

/// 记录本次授权对应的构建 cdhash，重建后可识别「开关仍为开但已失效」的旧授权。
const SCREEN_CAPTURE_CDHASH: &str = "screenCaptureCdhash";

fn remember_screen_grant(app: &tauri::AppHandle) {
    // 仅记录正常 GUI 启动（launchd 拉起，父进程为 1）的授权；
    // 终端/脚本启动的进程会继承调用方的 TCC 授权，不代表本应用的真实授权，
    // 记录下来会污染自愈时的标记判断。
    if std::os::unix::process::parent_id() != 1 {
        return;
    }
    let cur = native::code_cdhash();
    if cur.is_empty() {
        return;
    }
    if let Some(st) = app.try_state::<AppState>() {
        settings::set_state(&st.db, SCREEN_CAPTURE_CDHASH, &cur);
    }
}

fn stored_screen_cdhash(app: &tauri::AppHandle) -> String {
    app.try_state::<AppState>()
        .and_then(|st| settings::get_state(&st.db, SCREEN_CAPTURE_CDHASH))
        .unwrap_or_default()
}

fn clear_stored_screen_cdhash(app: &tauri::AppHandle) {
    if let Some(st) = app.try_state::<AppState>() {
        settings::set_state(&st.db, SCREEN_CAPTURE_CDHASH, "");
    }
}

/// 清理本应用在「屏幕录制」里的授权条目（相当于在系统设置中选中后点 −）。
fn reset_screen_capture_entry(app: &tauri::AppHandle) {
    let id = app.config().identifier.clone();
    match std::process::Command::new("/usr/bin/tccutil")
        .args(["reset", "ScreenCapture", &id])
        .output()
    {
        Ok(o) if o.status.success() => log::info!("已清理屏幕录制旧授权记录: {id}"),
        Ok(o) => log::warn!(
            "清理屏幕录制授权失败: {}",
            String::from_utf8_lossy(&o.stderr).trim()
        ),
        Err(e) => log::warn!("清理屏幕录制授权失败: {e}"),
    }
}

fn open_screen_capture_settings() {
    let _ = std::process::Command::new("/usr/bin/open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
        .spawn();
}

/// 授权是否对「新进程」生效：用同签名的新进程做预检，绕开运行中进程的 TCC 缓存。
fn probe_screen_capture() -> bool {
    match std::env::current_exe() {
        Ok(exe) => std::process::Command::new(exe)
            .arg("--screen-probe")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or_else(|_| native::have_screen_capture()),
        Err(_) => native::have_screen_capture(),
    }
}

/// 截图入口（快捷键 / 托盘）：权限缺失时把主窗口带到前台并提示，避免静默失败。
async fn capture_entry(app: &tauri::AppHandle) {
    if let Err(e) = commands::begin_capture(app).await {
        log::warn!("截图触发失败: {e}");
        if e.code == "no-permission" {
            open_main_front(app);
            let _ = tauri::Emitter::emit(app, "capture-error", e.message.clone());
        }
    }
}

pub fn run() {
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("info,wordsnap_lib=info"),
    )
    .format_timestamp_secs()
    .init();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            // 二次启动：--capture 触发遮罩取词；--capture-rect x,y,w,h 直接框选；否则唤起主窗口
            log::info!("二次启动 argv={argv:?}");
            if let Some(rect) = argv.iter().find_map(|a| a.strip_prefix("--capture-rect=")) {
                let nums: Vec<f64> = rect.split(',').filter_map(|s| s.trim().parse().ok()).collect();
                if nums.len() == 4 {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        use tauri::Manager;
                        let state = app.state::<AppState>();
                        let r = commands::cli_capture(
                            app.clone(),
                            state,
                            serde_json::json!({ "x": nums[0], "y": nums[1], "w": nums[2], "h": nums[3] }),
                        )
                        .await;
                        if let Err(e) = r {
                            log::warn!("命令行框选截图失败: {e}");
                        }
                    });
                    return;
                }
                log::warn!("--capture-rect 参数无效（应为 x,y,w,h 逻辑点）");
            }
            if argv.iter().any(|a| a == "--capture") {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = commands::begin_capture(&app).await {
                        log::warn!("命令行截图触发失败: {e}");
                    }
                });
            } else if argv.iter().any(|a| a == "--review") {
                // 二次启动打开复习窗口（托盘菜单同款路径）
                let _ = win::open_review(&app);
                let _ = tauri::Emitter::emit(app, "review-open", ());
                native::activate_app();
            } else {
                open_main_front(app);
            }
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--hidden"]),
        ))
        .invoke_handler(tauri::generate_handler![
            commands::check_permissions,
            commands::request_screen_capture,
            commands::request_accessibility,
            commands::get_displays,
            commands::get_settings,
            commands::update_settings,
            commands::start_capture,
            commands::cli_capture,
            commands::overlay_ready,
            commands::overlay_shot,
            commands::overlay_info,
            commands::capture_cancel,
            commands::finish_capture,
            commands::retry_ocr,
            commands::lookup_word,
            commands::save_word,
            commands::batch_save,
            commands::update_dict_entry,
            commands::word_exists,
            commands::list_words,
            commands::get_word,
            commands::edit_word,
            commands::delete_words,
            commands::set_status_many,
            commands::manual_add,
            commands::export_csv,
            commands::import_csv,
            commands::backup_db,
            commands::restore_db,
            commands::home_stats,
            commands::learning_stats,
            commands::due_words,
            commands::answer_word,
            commands::review_summary,
            commands::reminder_snooze,
            commands::reminder_pause_today,
            commands::reminder_start_review,
            commands::popup_ready,
            commands::card_ready,
            commands::card_consume,
            commands::close_window,
            commands::main_ready,
            commands::show_main,
            commands::sched_state,
            commands::sched_trigger_now,
            commands::write_text_file,
            commands::read_text_file,
            commands::get_version,
            commands::data_dir,
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let data = app_data_dir(&handle);
            let db = Arc::new(Db::open(&data.join("wordsnap.db"))?);
            let dict_path = resolve_dict(&handle);
            let ec = Arc::new(Ecdict::open(&dict_path)?);
            let captures_dir = data.join("captures");
            let shots_dir = data.join("shots");
            std::fs::create_dir_all(&captures_dir)?;
            std::fs::create_dir_all(&shots_dir)?;
            // 后台启动（开机自启）不显示主窗口
            let launch_hidden = std::env::args().any(|a| a == "--hidden");
            // 启动清理残留冻结图
            if let Ok(rd) = std::fs::read_dir(&shots_dir) {
                for e in rd.flatten() {
                    let _ = std::fs::remove_file(e.path());
                }
            }
            app.manage(AppState {
                db: db.clone(),
                ec: ec.clone(),
                captures_dir,
                shots_dir,
                sched_wake: Arc::new(tokio::sync::Notify::new()),
                overlay: Mutex::new(Vec::new()),
                pending_card: Mutex::new(None),
                launch_hidden: AtomicBool::new(launch_hidden),
            });

            build_tray(&handle)?;

            // 启动即检测屏幕录制权限，缺失则弹系统授权引导并监视自动重启
            ensure_screen_capture(&handle);

            // 全局快捷键
            let s = settings::load(&db);
            if let Err(e) = rebind_shortcut(&handle, &s.shortcut) {
                log::error!("快捷键注册失败: {e}（到设置页更换）");
            }

            // 开机启动同步（与设置一致）
            {
                use tauri_plugin_autostart::ManagerExt;
                let m = handle.autolaunch();
                let want = s.autostart;
                let _ = if want { m.enable() } else { m.disable() };
            }

            // 复习调度器
            Scheduler {
                app: handle.clone(),
                db: db.clone(),
                wake: handle.state::<AppState>().sched_wake.clone(),
            }
            .spawn();

            // 权限状态
            if !native::have_screen_capture() {
                log::warn!("缺少屏幕录制权限，首次截图时会引导授权");
            }

            // 主窗口由前端首帧绘制后经 main_ready 命令显示（避免启动黑屏）；
            // 后台启动（--hidden / 开机自启）保持隐藏。
            if !launch_hidden {
                request_notification_permission(&handle);
                // 兜底：6 秒内前端未上报就绪也显示主窗口，避免窗口永不出现
                let h = handle.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(6)).await;
                    if let Some(w) = h.get_webview_window("main") {
                        if !w.is_visible().unwrap_or(false) {
                            log::warn!("前端未上报就绪，兜底显示主窗口");
                            win::show_main(&h);
                        }
                    }
                });
            }
            log::info!("WordSnap {} 启动完成", env!("CARGO_PKG_VERSION"));
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                // 主窗口关闭 → 隐藏并退为纯托盘应用（Dock 图标消失，
                // 菜单栏只留托盘图标）；经托盘可恢复。其他窗口直接销毁。
                if window.label() == "main" {
                    api.prevent_close();
                    let _ = window.hide();
                    use tauri::ActivationPolicy;
                    let _ = window.app_handle().set_activation_policy(ActivationPolicy::Accessory);
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("构建 WordSnap 失败")
        .run(|_app, event| match event {
            RunEvent::ExitRequested { .. } => {}
            _ => {}
        });
}

fn request_notification_permission(app: &tauri::AppHandle) {
    use tauri_plugin_notification::NotificationExt;
    let _ = app.notification().request_permission();
}

/// 词典路径：打包资源 → 开发目录 → 数据目录缓存。
fn resolve_dict(app: &tauri::AppHandle) -> PathBuf {
    if let Ok(p) = app.path().resource_dir().map(|d| d.join("resources/ecdict.db")) {
        if p.exists() {
            return p;
        }
    }
    // 开发模式
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/ecdict.db");
    if dev.exists() {
        return dev;
    }
    app_data_dir(app).join("ecdict.db")
}
