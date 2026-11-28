# WordSnap

按一下就收藏生词的 macOS 取词工具。全局快捷键框选屏幕任意区域 → 系统 Vision OCR 识别 → 自动提取英文单词（词形还原 + 本地词典校验）→ 一键收录进生词本 → SM-2 间隔复习，到点轻量提醒。

- 完全本地运行：截图、OCR、词典、词库全部在本机，**不上传任何数据**
- 内置 ECDICT 精简词典（5.7 万词，音标 / 中文释义 / 词性 / 例句）
- 中英混排、专有名词、拼写变体均可手动确认可收录
- 复习提醒不打断工作：不抢焦点、可稍后 / 暂停今日 / 免打扰时段 / 全屏自动推迟

## 安装

1. 下载 `WordSnap_1.0.0_aarch64.dmg`，拖入「应用程序」
2. 首次启动：macOS 可能提示"无法验证开发者"——在 **系统设置 → 隐私与安全性** 底部点「仍要打开」
3. 按应用内引导授予两个权限（见下）

## 首次使用（权限）

| 权限 | 用途 | 开启方法 |
|---|---|---|
| 屏幕录制 | 截屏取词（必需） | 系统设置 → 隐私与安全性 → 屏幕录制 → 勾选 WordSnap → **重启应用** |
| 辅助功能 | 全屏检测、前台判断（可选） | 系统设置 → 隐私与安全性 → 辅助功能 → 勾选 WordSnap |

应用内「设置 → 系统权限」有一键跳转入口。

## 使用

1. **取词**：任意应用中按 `⌥⇧S`（可自定义）→ 冻结屏幕 → 拖动框选英文区域 → 松手
2. **确认卡片**：自动列出识别到的单词，已勾选词典命中的词；标黄「疑似生词/专有名词」的词可手动填释义后收录；点击任意行查看/编辑词典释义
3. **单词库**：搜索、按状态/到期排序、批量改状态、手动添加、CSV 导入导出
4. **复习**：`⌥⇧S` 之外，复习提醒弹窗点「开始复习」；认不认识三档评分，间隔自动安排（10 分钟 → 1 天 → 3 天 → 7 天 → 15 天 → 30 天+）
5. **提醒**：默认每 30 分钟检查一次到期队列（仅 09:00–22:00，可配免打扰），有到期才弹，弹出时不打断键盘操作
6. **关闭即隐藏**：关窗口后驻留菜单栏（Dock 右侧图标），开机可自启

去重规则：重复出现的单词不重复建卡，出现次数 +1、追加来源截图，**绝不重置复习进度**。

## 构建

```bash
pnpm install --ignore-scripts=false   # 需允许 esbuild 构建脚本
pnpm typecheck && pnpm test           # 前端类型检查 + 单测
cargo test --manifest-path src-tauri/Cargo.toml   # 后端单测（SM-2 / 提取 / 调度）
./scripts/build.sh                    # 产出 .app + .dmg（dist 与 target/release/bundle）
```

环境要求：macOS 11+（OCR 需 12.4+ 的 Vision 中文识别）、Xcode CLT、Rust stable、Node 20+、pnpm。

## 数据位置

`~/Library/Application Support/app.wordsnap.desktop/`

- `wordsnap.db` — 词库（SQLite，含 WAL）
- `captures/` — 截图原图
- 设置页可备份/恢复数据库、导出 CSV

词典文件 `ecdict.db`（只读）随应用打包在 `WordSnap.app/Contents/Resources/resources/`。

## 开发

架构详见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。

```bash
pnpm tauri dev    # 开发模式（Vite 热更新 + Rust 增量编译）
```

## 隐私

所有处理均在本机完成：`screencapture` 截图 → Vision 框架本地 OCR → SQLite 本地存储。在线词典兜底仅发送单词本身（可在设置关闭），不包含截图或任何上下文。
