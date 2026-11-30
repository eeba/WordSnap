// 窗口拖拽：WKWebView 不支持 CSS -webkit-app-region，
// 统一改为按下左键时调用 Tauri 的 startDragging()。
import { getCurrentWindow } from "@tauri-apps/api/window";

/** 交互控件不参与拖拽（按钮/链接/输入/可编辑区域） */
const NO_DRAG =
  "button, a, input, textarea, select, option, label, [contenteditable='true'], .no-drag, [data-no-drag]";

function startDrag(e: MouseEvent) {
  if (e.button !== 0) return;
  if ((e.target as HTMLElement | null)?.closest(NO_DRAG)) return;
  getCurrentWindow()
    .startDragging()
    .catch(() => undefined);
}

/** 指定容器（或选择器）的空白区域按下左键 → 拖动窗口 */
export function enableWindowDrag(target: HTMLElement | string) {
  const el = typeof target === "string" ? document.querySelector<HTMLElement>(target) : target;
  el?.addEventListener("mousedown", startDrag);
}

/** 页面级委托：在匹配选择器的区域内按下左键 → 拖动窗口（适用于多页共用的侧栏/顶栏） */
export function enableWindowDragOn(selectors: string) {
  document.addEventListener("mousedown", (e) => {
    const t = e.target as HTMLElement | null;
    if (!t?.closest(selectors)) return;
    startDrag(e);
  });
}

/** 顶部高度条带（独立窗口左上角红绿灯下方的空白区）可拖动窗口 */
export function enableWindowDragTopStrip(height: number) {
  document.addEventListener("mousedown", (e) => {
    if (e.clientY > height) return;
    startDrag(e);
  });
}
