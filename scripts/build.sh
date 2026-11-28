#!/usr/bin/env bash
# WordSnap 打包：类型检查 + 测试 + .app + 手工 DMG（Tauri 内置 DMG 脚本在新系统上会卡住）
set -euo pipefail
cd "$(dirname "$0")/.."

echo "==> 1/4 前端类型检查 + 单测"
./node_modules/.bin/vue-tsc --noEmit
pnpm test

echo "==> 2/4 后端测试"
cargo test --manifest-path src-tauri/Cargo.toml

echo "==> 3/4 Tauri 打包（.app）"
pnpm exec tauri build --bundles app

echo "==> 4/4 签名 + DMG"
APP=src-tauri/target/release/bundle/macos/WordSnap.app
VER=$(sed -n 's/^version = "\([^"]*\)"/\1/p' src-tauri/Cargo.toml | head -1)
DMG=src-tauri/target/release/bundle/dmg/WordSnap_${VER}_aarch64.dmg
codesign --verify --deep --strict "$APP" 2>/dev/null || codesign -s - --force --deep "$APP"
mkdir -p src-tauri/target/release/bundle/dmg
rm -f "$DMG"
STAGE=$(mktemp -d)
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname WordSnap -srcfolder "$STAGE" -ov -format UDZO "$DMG" >/dev/null
rm -rf "$STAGE"

echo
echo "完成："
echo "  $APP"
echo "  $DMG"
