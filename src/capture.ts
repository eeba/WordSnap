// 截图遮罩：在冻结画面上做橡皮筋选区。Esc 取消，松手提交。
// 坐标说明：窗口以「点」铺满显示器（逻辑分辨率），CSS 像素 = 点；
// finish_capture 收到点坐标后由后端乘 scale 换算像素。
import { convertFileSrc } from "@tauri-apps/api/core";
import { api, errMsg } from "./ipc";

// 几何参数经 overlay_info 命令获取（生产自定义协议会把 URL 查询并入路径，
// 带 ?di=.. 的 WebviewUrl 反而 404），因此页面本身不带参数。

const style = document.createElement("style");
style.textContent = `
  html, body, #capture { margin:0; height:100%; overflow:hidden; background:transparent; }
  body { cursor: crosshair; user-select:none; }
  .cap-root { position:relative; width:100%; height:100%; }
  .cap-shot { position:absolute; inset:0; width:100%; height:100%; -webkit-user-drag:none; }
  .cap-hint {
    position:absolute; top:14px; left:50%; transform:translateX(-50%);
    background:rgba(0,0,0,.65); color:#fff; font-size:12.5px; padding:5px 14px;
    border-radius:16px; pointer-events:none; font-family:-apple-system,"PingFang SC",sans-serif;
    transition:opacity .2s;
  }
  .cap-hint.hide { opacity:0; }
  .cap-rect {
    position:absolute; border:1.5px solid #5b52e0; pointer-events:none;
    box-shadow:0 0 0 9999px rgba(0,0,0,.42);
  }
  .cap-size {
    position:absolute; background:#5b52e0; color:#fff; font-size:11px; padding:1px 7px;
    border-radius:4px; pointer-events:none; font-variant-numeric:tabular-nums;
  }
  .cap-veil {
    position:absolute; inset:0; background:rgba(0,0,0,.35); pointer-events:none;
  }
`;
document.head.appendChild(style);

const root = document.getElementById("capture")!;
const rootEl = document.createElement("div");
rootEl.className = "cap-root";
const img = document.createElement("img");
img.className = "cap-shot";
img.draggable = false;
img.style.display = "none";

let vw = 1920, vh = 1080, di = "0";
let readyFired = false;
const ready = () => {
  if (readyFired) return;
  readyFired = true;
  api.overlayReady(`capture-${di}`).catch(() => undefined);
};
(async () => {
  try {
    const info = await api.overlayInfo();
    vw = info.w; vh = info.h; di = String(info.di);
  } catch {
    /* 用默认值 */
  }
  try {
    const p = await api.overlayShot();
    img.src = convertFileSrc(p);
    // 先等图片加载 + 解码完成，并给合成器留一帧把冻结画面绘好，再让后端
    // 显示窗口。页面背景透明（见上方样式），任何尚未绘好的瞬间都直接透出
    // 桌面，而不是闪一下黑屏。
    await new Promise<void>((res) => {
      img.addEventListener("load", () => res(), { once: true });
      img.addEventListener("error", () => res(), { once: true });
      if (img.complete) res();
    });
    img.style.display = "";
    const dec = img.decode?.();
    if (dec) await dec.catch(() => undefined);
    await new Promise((r) => setTimeout(r, 32));
  } catch {
    // 兜底：拿不到冻结画面时显示半透明黑幕（仍可 Esc 取消）
    const veil = document.createElement("div");
    veil.className = "cap-veil";
    rootEl.prepend(veil);
  }
  ready();
})();
const hint = document.createElement("div");
hint.className = "cap-hint";
hint.textContent = "拖动框选英文区域 · Esc 取消";
rootEl.append(img, hint);
root.appendChild(rootEl);

let dragging = false;
let startX = 0, startY = 0, curX = 0, curY = 0;
let rectEl: HTMLElement | null = null;
let sizeEl: HTMLElement | null = null;
let submitted = false;

function clamp(v: number, max: number) {
  return Math.max(0, Math.min(max, v));
}

function drawRect() {
  const x = clamp(Math.min(startX, curX), vw);
  const y = clamp(Math.min(startY, curY), vh);
  const w = clamp(Math.abs(curX - startX), vw - x);
  const h = clamp(Math.abs(curY - startY), vh - y);
  if (!rectEl) {
    rectEl = document.createElement("div");
    rectEl.className = "cap-rect";
    sizeEl = document.createElement("div");
    sizeEl.className = "cap-size";
    rootEl.append(rectEl, sizeEl);
  }
  rectEl.style.left = `${x}px`;
  rectEl.style.top = `${y}px`;
  rectEl.style.width = `${w}px`;
  rectEl.style.height = `${h}px`;
  sizeEl!.style.left = `${x}px`;
  sizeEl!.style.top = `${Math.max(0, y - 22)}px`;
  sizeEl!.textContent = `${Math.round(w)} × ${Math.round(h)}`;
  return { x, y, w, h };
}

async function cancelClose() {
  if (submitted) return;
  submitted = true;
  await api.captureCancel().catch(() => undefined);
  window.close();
}

async function submit(r: { x: number; y: number; w: number; h: number }) {
  if (submitted) return;
  submitted = true;
  try {
    await api.finishCapture(r);
  } catch (e) {
    const m = errMsg(e);
    if (m.includes("选区太小")) {
      await api.captureCancel().catch(() => undefined);
    }
    window.close();
  }
}

rootEl.addEventListener("mousedown", (e) => {
  if (e.button !== 0 || submitted) return;
  dragging = true;
  startX = clamp(e.clientX, vw);
  startY = clamp(e.clientY, vh);
  curX = startX;
  curY = startY;
  hint.classList.add("hide");
});

window.addEventListener("mousemove", (e) => {
  if (!dragging) return;
  curX = clamp(e.clientX, vw);
  curY = clamp(e.clientY, vh);
  drawRect();
});

window.addEventListener("mouseup", async () => {
  if (!dragging) return;
  dragging = false;
  const r = drawRect();
  if (r.w < 14 || r.h < 14) return cancelClose();
  await submit(r);
});

window.addEventListener("keydown", async (e) => {
  if (e.key === "Escape") await cancelClose();
});
