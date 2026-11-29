//! 定时调度：唤醒循环 + 提醒判定 + 可持久化状态（重启恢复）。
use crate::db::{now_ts, Db};
use crate::{native, settings};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};

/// 调度持久化状态（存 app_settings，重启自动恢复）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Default)]
pub struct SchedState {
    /// 下次提醒的 unix 秒（0 = 立即评估）
    pub next_at: i64,
    /// 连续推迟次数（用于递增延后）
    pub snooze_count: i64,
    /// 今日暂停到此时刻
    pub paused_until: i64,
    /// 上次实际弹出提醒的时刻
    pub last_shown: i64,
}

const STATE_KEY: &str = "sched.state";

pub fn load_state(db: &Db) -> SchedState {
    settings::get_state(db, STATE_KEY)
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_state(db: &Db, st: &SchedState) {
    if let Ok(s) = serde_json::to_string(st) {
        settings::set_state(db, STATE_KEY, &s);
    }
}

/// 计算下一次提醒时刻：优先 now+间隔；连续推迟则翻倍递增（封顶 4 小时）。
fn compute_next(st: &SchedState, interval_min: i64, now: i64) -> i64 {
    let base = interval_min.max(1) * 60;
    let extra = base * 1i64.pow(st.snooze_count.min(3).max(0) as u32);
    let gap = (base * extra.max(1)).min(4 * 3600);
    now + gap
}

pub struct Scheduler {
    pub app: AppHandle,
    pub db: Arc<Db>,
    pub wake: Arc<tokio::sync::Notify>,
}

impl Scheduler {
    pub fn spawn(self) {
        tauri::async_runtime::spawn(async move { self.run().await });
    }

    async fn run(self) {
        log::info!("复习调度器已启动");
        loop {
            let s = settings::load(&self.db);
            let mut st = load_state(&self.db);
            let now = now_ts();

            if st.next_at == 0 {
                st.next_at = now + s.reminder_interval_min * 60;
                save_state(&self.db, &st);
            }

            let due_in = st.next_at - now;
            tokio::select! {
                _ = tokio::time::sleep(std::time::Duration::from_secs(due_in.max(0) as u64 + 1)) => {}
                _ = self.wake.notified() => {}
            }

            let now = now_ts();
            let st = load_state(&self.db);
            let s = settings::load(&self.db);

            // 未到时间且非外部唤醒 → 快速回到睡眠
            if st.next_at > now + 2 {
                continue;
            }

            match self.evaluate(&s, &st, now) {
                Action::Skip(reason) => {
                    log::debug!("跳过提醒: {reason}");
                    // 稍后再查（免打扰/活跃窗口/全屏 等场景 2 分钟后重试，不消耗提醒节奏）
                    let mut st2 = st.clone();
                    st2.next_at = (now + 120).min(if st.next_at > now { st.next_at } else { now + s.reminder_interval_min * 60 });
                    save_state(&self.db, &st2);
                }
                Action::Nothing => {
                    // 没有待复习任务：不打扰，按正常节奏继续
                    let mut st2 = st.clone();
                    st2.next_at = compute_next(&st2, s.reminder_interval_min, now);
                    save_state(&self.db, &st2);
                }
                Action::Remind { due, fresh } => {
                    // 升级：连续推迟 ≥2 次后，下一次提醒直接打开复习窗口
                    let escalated = st.snooze_count >= 2;
                    let mut st2 = st.clone();
                    st2.next_at = compute_next(&st2, s.reminder_interval_min, now);
                    st2.last_shown = now;
                    if escalated {
                        st2.snooze_count = 0;
                    }
                    save_state(&self.db, &st2);
                    if escalated {
                        log::info!("连续推迟已达 2 次，升级：直接打开复习窗口");
                    }
                    self.fire(due, fresh, s.auto_open_review || escalated);
                }
            }
        }
    }

    fn evaluate(&self, s: &settings::Settings, st: &SchedState, now: i64) -> Action {
        if !s.timed_review_enabled {
            return Action::Skip("定时复习已关闭".into());
        }
        if st.paused_until > now {
            return Action::Skip("今日已暂停提醒".into());
        }
        let local = chrono::DateTime::from_timestamp(now, 0)
            .map(|dt| dt.with_timezone(&chrono::Local))
            .unwrap_or_else(chrono::Local::now);
        if !s.in_active_window(local) {
            return Action::Skip("不在活跃时段".into());
        }
        if s.in_dnd(local) {
            return Action::Skip("免打扰时段".into());
        }
        if s.skip_fullscreen && native::any_fullscreen() {
            return Action::Skip("检测到全屏应用".into());
        }
        // 有到期或即将到期的任务吗？
        let conn = self.db.0.lock().unwrap();
        let horizon = now + s.reminder_interval_min.max(10) * 60;
        let cnt: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM words WHERE due_at <= ?1 AND status < 2",
                rusqlite::params![horizon],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let due_now: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM words WHERE due_at <= ?1 AND status < 2",
                rusqlite::params![now],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let fresh: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM words WHERE status = 0 AND due_at <= ?1",
                rusqlite::params![horizon],
                |r| r.get(0),
            )
            .unwrap_or(0);
        drop(conn);
        if cnt == 0 {
            return Action::Nothing;
        }
        Action::Remind { due: due_now.max(cnt), fresh }
    }

    /// 弹出提醒（非激活窗口），或按设置直接打开复习窗口。
    pub fn fire(&self, due: i64, fresh: i64, auto_open: bool) {
        if auto_open {
            if let Err(e) = crate::win::open_review(&self.app) {
                log::warn!("打开复习窗口失败: {e}");
            }
            let _ = self.app.emit("review-open", ());
            return;
        }
        // 复用/新建提醒窗口，query 携带数量
        let url = format!("reminder.html?due={due}&fresh={fresh}&t={}", now_ts());
        match crate::win::show_popup(&self.app, "reminder", &url, 360.0, 170.0) {
            Ok(()) => {
                let _ = tauri_plugin_notification::NotificationExt::notification(&self.app)
                    .builder()
                    .title("WordSnap 复习提醒")
                    .body(format!("{due} 个单词到期待复习"))
                    .sound("Glass")
                    .show();
                log::info!("复习提醒已弹出: due={due} fresh={fresh}");
            }
            Err(e) => log::warn!("提醒窗口失败: {e}"),
        }
    }
}

enum Action {
    Skip(String),
    Nothing,
    Remind { due: i64, fresh: i64 },
}
