# WordSnap 架构

Tauri 2 桌面应用：Rust 后端（含 ObjC++ Vision 桥）+ Vue 3 前端（多窗口多入口）。

```
┌─ 前端 (WebView, Vite 多入口) ───────────────────────────────┐
│ index.html   主窗口 SPA（Hash 路由：首页/单词库/复习/统计/设置）│
│ capture.html 截图遮罩（每显示器一窗）                          │
│ card.html    取词确认卡片                                     │
│ reminder.html 轻量复习提醒弹窗                                │
│ review.html  独立复习窗口（复用 ReviewFlow 组件）              │
└────────────── invoke / emit ────────────────────────────────┘
┌─ Rust 后端 (src-tauri/src) ─────────────────────────────────┐
│ commands.rs   45+ 条 #[tauri::command]，前端唯一入口          │
│ lib.rs        setup：状态装配、快捷键、托盘、调度器任务         │
│ win.rs        窗口编排（遮罩/卡片/弹窗/复习/主窗复用）          │
│ screenshot.rs 显示器枚举、冻结截图、选区裁剪                   │
│ native.rs     FFI 声明  ↔  objc/vision.mm（ObjC++ 桥）        │
│ dict.rs       词典查询（ECDICT + 缓存 + 在线兜底）            │
│ extract.rs    英文提取 + 词形还原（exchange 表 + 后缀规则）     │
│ vocab.rs      词库 CRUD、去重合并、CSV、批量                   │
│ review.rs     到期查询、评分落库                              │
│ sm2.rs        SM-2 间隔阶梯（含单元测试）                     │
│ scheduler.rs  tokio 定时任务 + Notify 唤醒，状态持久化          │
│ settings.rs   app_settings KV（serde，camelCase）             │
│ db.rs         SQLite 连接 + 迁移；error.rs 统一错误           │
└──────────────────────────────────────────────────────────────┘
```

## 截图取词流水线

1. 全局快捷键（`tauri-plugin-global-shortcut`，Pressed 才响应）→ `start_capture_cmd`
2. `screencapture -x -o -D N` 冻结目标显示器整屏 PNG（多显示器：光标所在屏）
3. 该屏创建一个与显示器等大的无边框窗口（CSS 点坐标），整屏图作为 dataURL 进遮罩；前端 `overlay_ready` 后才真正显示（避免白闪）
4. 遮罩内橡皮筋选区（点坐标），松手 → `finish_capture(rect)`；后端按 `px = pt × backingScale` 裁剪出词块 PNG（存 `captures/`）
5. Vision OCR（`VNRecognizeTextRequest`，语言 en[(+zh-Hans)]，通过 `objc/vision.mm` FFI 进 Rust）
6. `extract.rs`：切词 → 词典（ECDICT exchange 反查原形 → 后缀规则 running→run）→ 得到 `raw/lemma/known/count`
7. 词块图 + 候选词写入 `pending_card` 状态，卡片窗口启动后经 `card_consume` 拉取（无 emit 竞态），用户确认后 `save_word` / `batch_save`
8. 去重：`word UNIQUE COLLATE NOCASE`，命中则 `occurrence_count+1`、追加 `word_sources`，**不动** ease/reps/due

## 窗口模型

| 窗口 | 类型 | 说明 |
|---|---|---|
| main | Overlay 标题栏、隐藏标题 | 关窗=隐藏（`CloseRequested` 拦截），托盘/Dock 唤回 |
| capture-N | 每屏一个、无边框、全屏尺寸、置顶 | 选区完成或 Esc 即销毁 |
| card | 480×640、先隐藏 | 数据就绪 `card_ready` 后才 `orderFrontRegardless`（不抢焦点，用私有 API `vs_show_no_activate`） |
| reminder | 360×170、置顶、不激活 | 三动作：开始复习/稍后/暂停今日 |
| review | 560×660 | 单例复用（show+focus），`review-open` 事件重拉队列 |

托盘：取词 / 打开主窗 / 复习 / 退出。`--hidden` 启动参数供登录自启（LaunchAgent）。

## 复习调度

两套互相独立的"间隔"：

1. **单词级（SM-2 变体，`sm2.rs`）**：新词 10min；不认识 5min（lapse、ease-0.2）；模糊 10min（不推进档位）；认识按阶梯 1d→3d→7d→15d→≥30d（×ease）。每次评分写 `review_records`。
2. **提醒级（`scheduler.rs`）**：tokio 循环 sleep 到 `min(next_at, 最近 due)`；到活跃时段且到期数 ≥ 批大小才弹提醒；间隔 `reminder_interval_min`，DND 时段跳过，全屏（`CGWindowListCopyWindowInfo` 层判定）推迟 120s；连续 2 次「稍后」升级直接开复习窗。`SchedState` JSON 持久化在 `app_settings["sched.state"]`，重启不丢。

提醒 ≠ 自动开复习窗：默认只弹轻量卡片；「设置 → 直接打开复习窗口」开启后到点直接进复习。

## 数据库 schema（v1，UTC Unix 秒）

见 `src-tauri/src/db.rs`。WAL + foreign_keys ON；`schema_version` 表驱动顺序迁移。

- `words`（UNIQUE word NOCASE；status 0/1/2；SM-2 字段 ease/reps/lapses/interval_min/due_at）
- `word_sources`（截图路径 + 上下文文本，级联删）
- `review_records`（quality 0/1/2 + 当时间隔）
- `dictionary_cache`（word PK；source=local|online|cache|manual；**manual 永不被词典/在线覆盖**）
- `app_settings`（KV；设置对象 + sched.state）
- 索引：due 扫描、created 排序、word/time 外键侧

## 词典

- 主源：ECDICT 精简库 12.4MB / 5.7 万词，只读打开（`resource_dir/resources/ecdict.db`）
- 查词顺序：dictionary_cache → ECDICT → （开关开）在线兜底（仅发单词）→ 结果进 cache
- 手动编辑：卡片/词库编辑写 cache 表且 source=manual，优先级最高

## 前端组织

- `ipc.ts`：全部命令的类型化封装（invoke 参数 camelCase 自动映射 Rust snake_case）
- `store.ts`：全局 reactive（到期数/设置/ toast）；60s 轮询到期
- `styles.css`：手写设计系统（CSS 变量 + `[data-theme]` 暗色），无 UI 框架
- 非 Vue 入口（capture/card/reminder）：纯 TS + 模板字符串样式，DOM API 构建（不拼 innerHTML，防注入）
- 发音：Web Speech API（`speechSynthesis`），语速/音色在设置

## 关键取舍

- 整屏 dataURL 进遮罩（而非 asset 协议）：免扩 CSP/资产作用域，1080p 编码约 1–3MB，遮罩秒开；多显示器按屏开窗
- 冻结画面而非实时透传：选区所见即所得，且 OCR 裁剪坐标可直接复用
- 私有 API 仅两处：卡片/提醒「显示但不抢焦点」（`macOSPrivateApi`）
- 在线词典只发单词、可关，满足"不上传截图与个人数据"
