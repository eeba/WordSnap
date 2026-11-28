#!/usr/bin/env bash
# WordSnap 打包：前端构建 + Rust release + .app/.dmg 捆绑 +  ad-hoc 签名
set -euo pipefail
cd "$(dirname "$0")/.."

echo "==> 1/4 前端类型检查"
./node_modules/.bin/vue-tsc --noEmit

echo "==> 2/4 后端测试"
cargo test --manifest-path src-tauri/Cargo.toml

echo "==> 3/4 Tauri 打包（.app + .dmg）"
pnpm exec tauri build

echo "==> 4/4 校验产物"
APP=$(ls -d src-tauri/target/release/bundle/macos/WordSnap.app)
DMG=$(ls -t src-tauri/target/release/bundle/dmg/*.dmg | head -1)
test -f "$APP/Contents/Resources/resources/ecdict.db" || { echo "缺少内置词典"; exit 1; }
codesign --verify --deep "$APP" 2>/dev/null || codesign -s - --deep --force "$APP"
echo
echo "完成："
echo "  $APP"
echo "  $DMG"
