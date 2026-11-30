#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // 权限探测子进程：只做一次屏幕录制预检后退出。
    // 运行中进程的 TCC 结果是缓存的，授权是否落地必须由新进程确认。
    if std::env::args().any(|a| a == "--screen-probe") {
        std::process::exit(if wordsnap_lib::screen_capture_granted() { 0 } else { 1 });
    }
    wordsnap_lib::run()
}
