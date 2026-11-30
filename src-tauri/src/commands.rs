//! Tauri 命令层：前端与后端的唯一接口。
use crate::db::Db;
use crate::dict::{self, DictEntry};
use crate::error::{AppError, AppResult};
use crate::extract;
use crate::native;
use crate::review;
use crate::scheduler::{self, SchedState};
use crate::screenshot;
use crate::settings;
use crate::vocab;
use crate::win;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

#[derive(Clone)]
pub struct OverlayCtx {
    pub shot_path: String,
    pub scale: f64,
    pub display_index: usize,
}

pub struct AppState {
    pub db: Arc<Db>,
    pub ec: Arc<dict::Ecdict>,
    pub captures_dir: PathBuf,
    pub shots_dir: PathBuf,
    pub sched_wake: Arc<tokio::sync::Notify>,
    pub overlay: Mutex<Vec<OverlayCtx>>,
    /// 待卡片页拉取的识别结果（避免 emit 早于监听注册的竞态）
    pub pending_card: Mutex<Option<Value>>,
    /// 后台启动（--hidden，开机自启）：主窗口不随首帧显示
    pub launch_hidden: AtomicBool,
}

// ---------------- 权限 / 系统 ----------------

#[tauri::command]
pub fn check_permissions() -> Value {
    json!({
        "screenCapture": native::have_screen_capture(),
        "accessibility": native::is_trusted_ax(),
    })
}

#[tauri::command]
pub fn request_screen_capture(app: AppHandle) {
    crate::request_screen_capture_now(&app);
}

#[tauri::command]
pub fn request_accessibility() {
    native::prompt_trusted_ax();
}

#[tauri::command]
pub fn get_displays() -> Value {
    Value::Array(
        win::displays()
            .iter()
            .map(|d| {
                json!({
                    "id": d.id, "index": d.index, "x": d.x, "y": d.y,
                    "w": d.w, "h": d.h, "scale": d.scale,
                    "pxW": d.px_w, "pxH": d.px_h
                })
            })
            .collect(),
    )
}

// ---------------- 设置 ----------------

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Value {
    serde_json::to_value(settings::load(&state.db)).unwrap_or(json!({}))
}

#[tauri::command]
pub async fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    patch: Value,
) -> AppResult<Value> {
    let shortcut = patch.get("shortcut").and_then(Value::as_str).map(String::from);
    let s = settings::update(&state.db, patch.clone())?;
    if let Some(sc) = shortcut {
        crate::rebind_shortcut(&app, &sc)?;
    }
    if let Some(v) = patch.get("autostart").and_then(Value::as_bool) {
        use tauri_plugin_autostart::ManagerExt;
        let m = app.autolaunch();
        let r = if v { m.enable() } else { m.disable() };
        log::info!("开机启动 {v}: {r:?}");
    }
    state.sched_wake.notify_one();
    Ok(serde_json::to_value(s).unwrap_or(json!({})))
}

// ---------------- 截图 / OCR ----------------

/// 遮罩窗口 label 里的显示器下标（`capture-<index>`）。
fn overlay_index(label: &str) -> Option<usize> {
    label.strip_prefix("capture-")?.parse().ok()
}

/// 取发起调用的遮罩窗口对应的截图上下文。
fn overlay_ctx(state: &AppState, label: &str) -> Option<OverlayCtx> {
    let idx = overlay_index(label)?;
    state
        .overlay
        .lock()
        .unwrap()
        .iter()
        .find(|c| c.display_index == idx)
        .cloned()
}

fn close_overlays(app: &AppHandle) {
    for w in app.webview_windows().values() {
        if w.label().starts_with("capture-") {
            let _ = w.close();
        }
    }
}

/// 截图入口（快捷键 / 托盘 / 首页按钮共用）：冻结**所有**显示器，
/// 每块屏各开一个遮罩，用户可在任意一块屏上框选。
pub async fn begin_capture(app: &AppHandle) -> AppResult<()> {
    let state = app.state::<AppState>();
    if !state.overlay.lock().unwrap().is_empty() {
        return Ok(()); // 已在截图流程中
    }
    if !native::have_screen_capture() {
        crate::ensure_screen_capture(app);
        return Err(AppError::new("no-permission", "需要「屏幕录制」权限后重试"));
    }
    let ds = win::displays();
    if ds.is_empty() {
        return Err(AppError::new("display", "未找到显示器"));
    }
    // 逐屏冻结（先全部截完再开遮罩，避免截到自己）
    let mut ctxs: Vec<OverlayCtx> = Vec::new();
    for d in &ds {
        let dir = state.shots_dir.clone();
        let idx = d.index;
        let frozen =
            tauri::async_runtime::spawn_blocking(move || screenshot::freeze_display(idx, &dir))
                .await;
        match frozen {
            Ok(Ok((path, scale))) => ctxs.push(OverlayCtx {
                shot_path: path,
                scale,
                display_index: d.index,
            }),
            Ok(Err(e)) => log::warn!("冻结显示器 {} 失败: {e}", d.index),
            Err(e) => log::warn!("冻结显示器 {} 任务失败: {e}", d.index),
        }
    }
    if ctxs.is_empty() {
        return Err(AppError::new(
            "screenshot",
            "截图失败，请检查「屏幕录制」权限",
        ));
    }
    *state.overlay.lock().unwrap() = ctxs.clone();
    let mut shown = 0;
    for c in &ctxs {
        match win::show_capture_overlay(app, c.display_index, "capture.html") {
            Ok(()) => shown += 1,
            Err(e) => log::warn!("创建遮罩失败（显示器 {}）: {e}", c.display_index),
        }
    }
    if shown == 0 {
        let drained: Vec<OverlayCtx> = std::mem::take(&mut *state.overlay.lock().unwrap());
        for c in drained {
            let _ = std::fs::remove_file(&c.shot_path);
        }
        return Err(AppError::new("win", "无法创建截图遮罩"));
    }
    log::info!("截图遮罩已就绪: {shown} 块屏");
    Ok(())
}

#[tauri::command]
pub async fn start_capture(app: AppHandle) -> AppResult<()> {
    begin_capture(&app).await
}

/// 遮罩拉取本屏冻结图（asset 协议 URL，避免 URL 传 base64）。
#[tauri::command]
pub fn overlay_shot(window: WebviewWindow, state: State<'_, AppState>) -> AppResult<String> {
    overlay_ctx(&state, window.label())
        .map(|c| c.shot_path)
        .ok_or_else(|| AppError::new("overlay", "无进行中的截图"))
}

/// 遮罩几何参数（按调用窗口取本屏信息）。
#[tauri::command]
pub fn overlay_info(window: WebviewWindow, state: State<'_, AppState>) -> AppResult<Value> {
    let ctx =
        overlay_ctx(&state, window.label()).ok_or_else(|| AppError::new("overlay", "无进行中的截图"))?;
    let d = win::displays().into_iter().nth(ctx.display_index);
    let (w, h) = d.map(|d| (d.w, d.h)).unwrap_or((1920.0, 1080.0));
    Ok(json!({ "di": ctx.display_index, "w": w, "h": h, "scale": ctx.scale }))
}

#[tauri::command]
pub async fn overlay_ready(app: AppHandle, label: String) -> AppResult<()> {
    log::info!("overlay_ready: {label}");
    win::reveal_overlay(&app, &label)
}

#[tauri::command]
pub async fn capture_cancel(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    let ctxs: Vec<OverlayCtx> = std::mem::take(&mut *state.overlay.lock().unwrap());
    for c in ctxs {
        let _ = std::fs::remove_file(&c.shot_path);
    }
    close_overlays(&app);
    Ok(())
}

#[tauri::command]
pub async fn finish_capture(
    app: AppHandle,
    state: State<'_, AppState>,
    window: WebviewWindow,
    rect: Value,
) -> AppResult<Value> {
    let label = window.label().to_string();
    let ctxs: Vec<OverlayCtx> = std::mem::take(&mut *state.overlay.lock().unwrap());
    let Some(ctx) = ctxs
        .iter()
        .find(|c| overlay_index(&label) == Some(c.display_index))
        .cloned()
    else {
        // 不是本次流程的窗口：还原上下文，避免误清状态
        *state.overlay.lock().unwrap() = ctxs;
        return Err(AppError::new("state", "截图上下文丢失，请重试"));
    };
    // 其余屏的冻结图用完即删
    for c in &ctxs {
        if c.display_index != ctx.display_index {
            let _ = std::fs::remove_file(&c.shot_path);
        }
    }
    close_overlays(&app);
    let x = rect.get("x").and_then(Value::as_f64).unwrap_or(0.0);
    let y = rect.get("y").and_then(Value::as_f64).unwrap_or(0.0);
    let w = rect.get("w").and_then(Value::as_f64).unwrap_or(0.0);
    let h = rect.get("h").and_then(Value::as_f64).unwrap_or(0.0);
    if w < 12.0 || h < 12.0 {
        let _ = std::fs::remove_file(&ctx.shot_path);
        return Err(AppError::new("empty-selection", "选区太小"));
    }
    run_capture_pipeline(app, state, &ctx.shot_path, ctx.scale, x, y, w, h).await
}

/// 共享管道：冻结图 → 裁剪 → Vision OCR → 抽词 → 卡片窗口（数据经 pending_card）。
/// x/y/w/h 为逻辑点坐标，scale = 像素/点。
pub async fn run_capture_pipeline(
    app: AppHandle,
    state: State<'_, AppState>,
    shot_path: &str,
    scale: f64,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> AppResult<Value> {
    let db = state.db.clone();
    let ec = state.ec.clone();
    let dir = state.captures_dir.clone();
    let shot = shot_path.to_string();
    let (path, rgba) = tauri::async_runtime::spawn_blocking(move || {
        screenshot::crop_to_png(&shot, x, y, w, h, scale, &dir)
    })
    .await
    .map_err(|e| AppError::new("join", e.to_string()))??;

    // OCR
    let s = settings::load(&db);
    let rgba2 = rgba.clone();
    let with_cn = s.ocr_with_chinese;
    let v = tauri::async_runtime::spawn_blocking(move || -> Result<Value, String> {
        native::ocr_rgba(rgba2.as_raw().clone(), rgba2.width() as i32, rgba2.height() as i32, (rgba2.width() * 4) as i32, with_cn)
    })
    .await
    .map_err(|e| AppError::new("join", e.to_string()))??;
    if let Some(err) = v.get("error").and_then(Value::as_str) {
        return Err(AppError::new("ocr", err));
    }
    let lines: Vec<String> = v
        .get("lines")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|l| l.get("text").and_then(Value::as_str))
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    let text = lines.join("\n");
    let cands = extract::extract_words(&lines, &ec, false);
    let words: Vec<Value> = cands
        .iter()
        .map(|c| json!({ "raw": c.raw, "lemma": c.lemma, "known": c.known, "count": c.count }))
        .collect();
    log::info!("OCR 完成: {} 行, {} 个候选词", lines.len(), words.len());

    // 保存截图与缩略图
    let dir = state.captures_dir.clone();
    let final_shot = dir.join(format!("src-{}.png", uuid::Uuid::new_v4()));
    std::fs::rename(&path, &final_shot)?;
    let thumb_path = dir.join(format!("thumb-{}.png", uuid::Uuid::new_v4()));
    {
        let small = image::imageops::thumbnail(&rgba, 640, 400);
        image::DynamicImage::ImageRgba8(small).save(&thumb_path)?;
    }

    // 打开卡片窗口；数据存状态，由卡片页启动时 card_consume 拉取（无竞态）
    let payload = json!({
        "text": text,
        "words": words,
        "screenshot": final_shot.to_string_lossy(),
        "thumb": thumb_path.to_string_lossy(),
    });
    *state.pending_card.lock().unwrap() = Some(payload.clone());
    win::show_card(&app)?;
    let _ = std::fs::remove_file(shot_path); // 冻结原图用完即删
    Ok(json!({ "ok": true, "data": payload }))
}

/// CLI 直接框选取词：裁剪冻结整屏 → OCR → 卡片。rect 为显示 0 逻辑点。
/// 供 `--capture-rect` 二次启动转发与脚本化调用。
#[tauri::command]
pub async fn cli_capture(
    app: AppHandle,
    state: State<'_, AppState>,
    rect: Value,
) -> AppResult<Value> {
    if !native::have_screen_capture() {
        crate::ensure_screen_capture(&app);
        return Err(AppError::new("no-permission", "需要屏幕录制权限"));
    }
    let x = rect.get("x").and_then(Value::as_f64).unwrap_or(0.0);
    let y = rect.get("y").and_then(Value::as_f64).unwrap_or(0.0);
    let w = rect.get("w").and_then(Value::as_f64).unwrap_or(0.0);
    let h = rect.get("h").and_then(Value::as_f64).unwrap_or(0.0);
    if w < 12.0 || h < 12.0 {
        return Err(AppError::new("empty-selection", "选区太小"));
    }
    let dir = state.shots_dir.clone();
    let (path, scale) = tauri::async_runtime::spawn_blocking(move || {
        screenshot::freeze_display(0, &dir)
    })
    .await
    .map_err(|e| AppError::new("join", e.to_string()))??;
    run_capture_pipeline(app, state, &path, scale, x, y, w, h).await
}

/// 卡片页启动时拉取（并清空）待显示的识别结果。
#[tauri::command]
pub fn card_consume(state: State<'_, AppState>) -> Option<Value> {
    state.pending_card.lock().unwrap().take()
}

#[tauri::command]
pub async fn retry_ocr(
    app: AppHandle,
    state: State<'_, AppState>,
    screenshot_path: String,
) -> AppResult<Value> {
    let db = state.db.clone();
    let ec = state.ec.clone();
    let s = settings::load(&db);
    let with_cn = s.ocr_with_chinese;
    let path = screenshot_path.clone();
    let v = tauri::async_runtime::spawn_blocking(move || -> Result<Value, String> {
        native::ocr_png(&path, with_cn)
    })
    .await
    .map_err(|e| AppError::new("join", e.to_string()))??;
    if let Some(err) = v.get("error").and_then(Value::as_str) {
        return Err(AppError::new("ocr", err));
    }
    let lines: Vec<String> = v
        .get("lines")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|l| l.get("text").and_then(Value::as_str))
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    let cands = extract::extract_words(&lines, &ec, false);
    let _ = app;
    Ok(json!({
        "text": lines.join("\n"),
        "words": cands.iter().map(|c| json!({
            "raw": c.raw, "lemma": c.lemma, "known": c.known, "count": c.count
        })).collect::<Vec<_>>(),
        "screenshot": screenshot_path,
        "thumb": screenshot_path,
    }))
}

// ---------------- 词典 / 卡片 ----------------

#[tauri::command]
pub async fn lookup_word(state: State<'_, AppState>, word: String) -> AppResult<DictEntry> {
    let db = state.db.clone();
    let ec = state.ec.clone();
    let online = settings::load(&db).dict_online_fallback;
    Ok(dict::lookup(&db, &ec, &word, online).await)
}

#[tauri::command]
pub async fn save_word(
    app: AppHandle,
    state: State<'_, AppState>,
    word: String,
    lemma: String,
    entry: DictEntry,
    screenshot: String,
    context: String,
) -> AppResult<Value> {
    if entry.source == "manual" {
        dict::save_manual(&state.db, &entry)?;
    } else if entry.source != "none" {
        dict::cache_put(&state.db, &entry);
    }
    let (id, fresh) = {
        let conn = state.db.0.lock().unwrap();
        vocab::add_word(&conn, &word, &lemma, &entry, &screenshot, &context)?
    };
    // 首次收录或合并已有词都通知主窗口刷新各页数据
    let _ = app.emit("word-added", json!({ "word": word, "fresh": fresh }));
    state.sched_wake.notify_one();
    Ok(json!({ "id": id, "fresh": fresh }))
}

#[tauri::command]
pub async fn batch_save(
    app: AppHandle,
    state: State<'_, AppState>,
    items: Vec<Value>,
    screenshot: String,
    context: String,
) -> AppResult<Value> {
    let online = settings::load(&state.db).dict_online_fallback;
    let mut ids = Vec::new();
    let mut fresh_count = 0i64;
    for it in &items {
        let Some(word) = it.get("word").and_then(Value::as_str) else { continue };
        let lemma = it
            .get("lemma")
            .and_then(Value::as_str)
            .unwrap_or(word)
            .to_string();
        let mut entry: DictEntry = it
            .get("entry")
            .and_then(|e| serde_json::from_value(e.clone()).ok())
            .unwrap_or_default();
        entry.word = word.to_lowercase();
        if entry.source == "none" && online {
            if let Some(e) = dict::lookup_online(word).await {
                entry = e;
            }
        }
        if entry.source != "none" {
            dict::cache_put(&state.db, &entry);
        }
        let (id, fresh) = {
            let conn = state.db.0.lock().unwrap();
            vocab::add_word(&conn, word, &lemma, &entry, &screenshot, &context)?
        };
        ids.push(id);
        if fresh {
            fresh_count += 1;
        }
    }
    if !items.is_empty() {
        let _ = app.emit("word-added", json!({ "count": fresh_count }));
    }
    state.sched_wake.notify_one();
    Ok(json!({ "ids": ids, "fresh": fresh_count }))
}

#[tauri::command]
pub fn update_dict_entry(state: State<'_, AppState>, entry: DictEntry) -> AppResult<()> {
    dict::save_manual(&state.db, &entry)?;
    if let Some(w) = vocab::get_word_by_text(&state.db, &entry.word)? {
        let conn = state.db.0.lock().unwrap();
        vocab::sync_card_fields(&conn, w.id, &entry)?;
    }
    Ok(())
}

#[tauri::command]
pub fn word_exists(state: State<'_, AppState>, word: String) -> AppResult<Option<Value>> {
    match vocab::get_word_by_text(&state.db, &word)? {
        Some(w) => Ok(Some(serde_json::to_value(w)?)),
        None => Ok(None),
    }
}

// ---------------- 单词库 ----------------

#[tauri::command]
pub fn list_words(state: State<'_, AppState>, params: Value) -> AppResult<Value> {
    let p: vocab::WordListParams = serde_json::from_value(params).unwrap_or_default();
    let (words, total) = vocab::list_words(&state.db, &p)?;
    Ok(json!({ "words": words, "total": total }))
}

#[tauri::command]
pub fn get_word(state: State<'_, AppState>, id: i64) -> AppResult<Value> {
    let w = vocab::get_word(&state.db, id)?;
    let sources = vocab::sources_of(&state.db, id)?;
    Ok(json!({
        "word": w,
        "sources": sources.iter().map(|(s, c, t)| json!({
            "screenshot": s, "context": c, "createdAt": t
        })).collect::<Vec<_>>()
    }))
}

#[tauri::command]
pub fn edit_word(state: State<'_, AppState>, id: i64, edit: Value) -> AppResult<Value> {
    let e: vocab::WordEdit =
        serde_json::from_value(edit).map_err(|e| AppError::new("bad-edit", e.to_string()))?;
    let w = vocab::update_word(&state.db, id, &e)?;
    Ok(serde_json::to_value(w)?)
}

#[tauri::command]
pub fn delete_words(state: State<'_, AppState>, ids: Vec<i64>) -> AppResult<usize> {
    vocab::delete_words(&state.db, &ids)
}

#[tauri::command]
pub fn set_status_many(state: State<'_, AppState>, ids: Vec<i64>, status: i64) -> AppResult<usize> {
    vocab::set_status_many(&state.db, &ids, status)
}

#[tauri::command]
pub async fn manual_add(
    app: AppHandle,
    state: State<'_, AppState>,
    word: String,
    translation: String,
) -> AppResult<Value> {
    let lower = word.trim().to_lowercase();
    if lower.is_empty() || !lower.chars().all(|c| c.is_ascii_alphabetic() || c == '\'') {
        return Err(AppError::new("bad-word", "请输入有效英文单词"));
    }
    let online = settings::load(&state.db).dict_online_fallback;
    // 查词典补充
    let mut entry = dict::lookup(&state.db, &state.ec, &lower, online).await;
    if entry.translation.is_empty() && !translation.trim().is_empty() {
        entry.translation = translation.trim().to_string();
        entry.source = "manual".into();
    }
    if entry.source == "manual" {
        dict::save_manual(&state.db, &entry)?;
    } else if entry.source != "none" {
        dict::cache_put(&state.db, &entry);
    }
    let lemma = dict::lemmatize(&state.ec, &lower).0;
    let (id, fresh) = {
        let conn = state.db.0.lock().unwrap();
        vocab::add_word(&conn, &lower, &lemma, &entry, "", "")?
    };
    let _ = app.emit("word-added", json!({ "word": lower, "fresh": fresh }));
    state.sched_wake.notify_one();
    Ok(json!({ "id": id, "fresh": fresh }))
}

// ---------------- CSV / 备份 ----------------

#[tauri::command]
pub fn export_csv(state: State<'_, AppState>) -> AppResult<String> {
    vocab::export_csv(&state.db)
}

#[tauri::command]
pub fn import_csv(state: State<'_, AppState>, content: String) -> AppResult<Value> {
    let r = vocab::import_csv(&state.db, &content)?;
    state.sched_wake.notify_one();
    Ok(r)
}

#[tauri::command]
pub fn backup_db(state: State<'_, AppState>, dest: String) -> AppResult<()> {
    let conn = state.db.0.lock().unwrap();
    let mut dst = rusqlite::Connection::open(&dest)
        .map_err(|e| AppError::new("backup", e.to_string()))?;
    let bf = rusqlite::backup::Backup::new(&*conn, &mut dst)
        .map_err(|e| AppError::new("backup", e.to_string()))?;
    bf.run_to_completion(16, std::time::Duration::from_millis(50), None)
        .map_err(|e| AppError::new("backup", e.to_string()))?;
    Ok(())
}

#[tauri::command]
pub fn restore_db(state: State<'_, AppState>, src_path: String) -> AppResult<()> {
    let probe = rusqlite::Connection::open_with_flags(
        &src_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .map_err(|_| AppError::new("restore", "文件无法打开"))?;
    let ok: bool = probe
        .query_row(
            "SELECT COUNT(*)>0 FROM sqlite_master WHERE name='words'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if !ok {
        return Err(AppError::new("restore", "不是 WordSnap 备份文件"));
    }
    drop(probe);
    let src = rusqlite::Connection::open_with_flags(
        &src_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .map_err(|e| AppError::new("restore", e.to_string()))?;
    let mut conn = state.db.0.lock().unwrap();
    let bf = rusqlite::backup::Backup::new(&src, &mut *conn)
        .map_err(|e| AppError::new("restore", e.to_string()))?;
    bf.run_to_completion(16, std::time::Duration::from_millis(50), None)
        .map_err(|e| AppError::new("restore", e.to_string()))?;
    Ok(())
}

// ---------------- 统计 ----------------

#[tauri::command]
pub fn home_stats(state: State<'_, AppState>) -> AppResult<Value> {
    let s = vocab::home_stats(&state.db)?;
    let recent = vocab::list_words(
        &state.db,
        &vocab::WordListParams {
            search: None,
            status: None,
            sort: Some("created".into()),
            desc: Some(true),
            offset: Some(0),
            limit: Some(8),
        },
    )?
    .0;
    Ok(json!({ "stats": s, "recent": recent }))
}

#[tauri::command]
pub fn learning_stats(state: State<'_, AppState>, days: Option<i64>) -> AppResult<Value> {
    let trend = vocab::trend(&state.db, days.unwrap_or(30))?;
    let streak = vocab::streak(&state.db)?;
    let totals = vocab::home_stats(&state.db)?;
    Ok(json!({ "trend": trend, "streak": streak, "totals": totals }))
}

// ---------------- 复习 ----------------

#[tauri::command]
pub fn due_words(state: State<'_, AppState>, limit: Option<i64>) -> AppResult<Vec<vocab::Word>> {
    let n = limit.unwrap_or(10).clamp(1, 50);
    review::due_words(&state.db, n)
}

#[tauri::command]
pub async fn answer_word(
    app: AppHandle,
    state: State<'_, AppState>,
    word_id: i64,
    quality: u8,
) -> AppResult<Value> {
    let s = review::record_answer(&state.db, word_id, quality)?;
    let summary = review::summary(&state.db)?;
    let _ = app.emit("review-progress", &summary);
    state.sched_wake.notify_one();
    Ok(serde_json::to_value(s)?)
}

#[tauri::command]
pub fn review_summary(state: State<'_, AppState>) -> AppResult<Value> {
    Ok(serde_json::to_value(review::summary(&state.db)?)?)
}

// ---------------- 提醒窗口动作 ----------------

#[tauri::command]
pub fn reminder_snooze(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    let mut st = scheduler::load_state(&state.db);
    st.snooze_count = (st.snooze_count + 1).min(3);
    let interval = settings::load(&state.db).reminder_interval_min;
    st.next_at = crate::db::now_ts() + interval.min(60) * 60;
    scheduler::save_state(&state.db, &st);
    win::close_label(&app, "reminder");
    Ok(())
}

#[tauri::command]
pub fn reminder_pause_today(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    let local = chrono::Local::now();
    let tonight = local
        .date_naive()
        .and_hms_opt(23, 59, 0)
        .unwrap()
        .and_local_timezone(chrono::Local)
        .single()
        .map(|d| d.timestamp())
        .unwrap_or_else(|| crate::db::now_ts() + 8 * 3600);
    let mut st = scheduler::load_state(&state.db);
    st.paused_until = tonight;
    scheduler::save_state(&state.db, &st);
    win::close_label(&app, "reminder");
    Ok(())
}

#[tauri::command]
pub fn reminder_start_review(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    win::close_label(&app, "reminder");
    win::open_review(&app)?;
    state.sched_wake.notify_one();
    let _ = app.emit("review-open", ());
    Ok(())
}

#[tauri::command]
pub fn popup_ready(app: AppHandle, label: String) -> AppResult<()> {
    win::popup_ready(&app, &label)
}

// ---------------- 卡片 ----------------

#[tauri::command]
pub fn card_ready(app: AppHandle) -> AppResult<()> {
    // 兜底：3 秒内页面仍未渲染（JS 未执行等）则直接显示，避免隐形窗口
    let a = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        if let Some(w) = a.get_webview_window("card") {
            let _ = w.show();
        }
    });
    win::card_show(&app)
}

// ---------------- 杂项 ----------------

#[tauri::command]
pub fn close_window(w: WebviewWindow) {
    let _ = w.close();
}

#[tauri::command]
pub fn show_main(app: AppHandle) {
    win::show_main(&app);
}

/// 主窗口首帧已绘制：显示主窗口（--hidden 后台启动时保持隐藏）。
#[tauri::command]
pub fn main_ready(app: AppHandle) {
    use std::sync::atomic::Ordering;
    if app.state::<AppState>().launch_hidden.load(Ordering::SeqCst) {
        return;
    }
    win::show_main(&app);
}

#[tauri::command]
pub fn sched_state(state: State<'_, AppState>) -> Value {
    serde_json::to_value(scheduler::load_state(&state.db)).unwrap_or(json!({}))
}

/// 立即弹一次复习提醒（设置页「立即测试」用）。
#[tauri::command]
pub fn sched_trigger_now(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    let cnt = review::due_words(&state.db, 500).map(|v| v.len() as i64).unwrap_or(0);
    if cnt == 0 {
        return Err(AppError::new("nothing", "当前没有到期的复习单词"));
    }
    let s = settings::load(&state.db);
    let fresh = {
        let conn = state.db.0.lock().unwrap();
        conn.query_row(
            "SELECT COUNT(*) FROM words WHERE status = 0 AND due_at <= ?1",
            rusqlite::params![crate::db::now_ts()],
            |r| r.get(0),
        )
        .unwrap_or(0)
    };
    scheduler::Scheduler {
        app: app.clone(),
        db: state.db.clone(),
        wake: state.sched_wake.clone(),
    }
    .fire(cnt, fresh, s.auto_open_review);
    Ok(())
}

/// 供前端保存导出文件 / 读取导入文件（路径来自系统对话框，用户明确选择）。
#[tauri::command]
pub fn write_text_file(path: String, content: String) -> AppResult<()> {
    std::fs::write(PathBuf::from(&path), content)?;
    Ok(())
}

#[tauri::command]
pub fn read_text_file(path: String) -> AppResult<String> {
    Ok(std::fs::read_to_string(&path)?)
}

#[tauri::command]
pub fn get_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command]
pub fn data_dir(app: AppHandle) -> String {
    crate::app_data_dir(&app).to_string_lossy().into_owned()
}

/// 占位防 unused 警告（SchedState 类型供命令签名扩展）。
pub fn _sched_state_type(_: SchedState) {}
