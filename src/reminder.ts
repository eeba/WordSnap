// 轻量复习提醒弹窗：不抢焦点、置顶显示、三个动作。
import { listen } from "@tauri-apps/api/event";
import { api } from "./ipc";
import { enableWindowDrag } from "./drag";

function parseDue(query: string): { due: number; fresh: number } {
  const q = new URLSearchParams(query);
  return {
    due: parseInt(q.get("due") ?? "0", 10) || 0,
    fresh: parseInt(q.get("fresh") ?? "0", 10) || 0,
  };
}

const params = new URLSearchParams(location.search);
let { due, fresh } = parseDue(params.toString());

const style = document.createElement("style");
style.textContent = `
  * { box-sizing:border-box; margin:0; padding:0; }
  html, body { height:100%; overflow:hidden; }
  body {
    font-family:-apple-system,BlinkMacSystemFont,"SF Pro Text","PingFang SC",sans-serif;
    font-size:13px; -webkit-font-smoothing:antialiased; user-select:none;
    background:rgba(0,0,0,0);
  }
  .rem { height:100%; display:flex; flex-direction:column; gap:9px; padding:13px 15px;
    background:#fff; border:1px solid rgba(0,0,0,.1); border-radius:12px;
    box-shadow:0 8px 32px rgba(0,0,0,.16); }
  @media (prefers-color-scheme: dark) { .rem { background:#26262b; border-color:rgba(255,255,255,.12);
    color:#f2f2f5; box-shadow:0 8px 32px rgba(0,0,0,.5); } }
  .rem-t { font-size:13.5px; font-weight:600; letter-spacing:-.01em; }
  .rem-s { font-size:12px; color:var(--fg2,#6e6e76); margin-top:-3px; }
  .rem-b { display:flex; gap:7px; margin-top:auto; }
  .btn { flex:1; font:inherit; font-size:12px; border:1px solid rgba(0,0,0,.16); background:transparent;
    color:inherit; border-radius:7px; padding:5px 0; cursor:default; }
  .btn:hover { background:rgba(128,128,128,.12); }
  .btn.primary { background:#5b52e0; border-color:transparent; color:#fff; font-weight:500; }
  .btn.primary:hover { filter:brightness(1.1); }
`;
document.head.appendChild(style);

const root = document.getElementById("reminder")!;
const box = document.createElement("div");
box.className = "rem";

const title = document.createElement("div");
title.className = "rem-t";
function renderTitle() {
  const base = `该复习单词了 · ${due} 个到期`;
  title.textContent = fresh > 0 ? `${base}（新词 ${fresh}）` : base;
}
renderTitle();
const sub = document.createElement("div");
sub.className = "rem-s";
sub.textContent = "花两分钟清一下队列？";
box.append(title, sub);

const btns = document.createElement("div");
btns.className = "rem-b";

function mkBtn(text: string, cls: string, fn: () => void): HTMLButtonElement {
  const b = document.createElement("button");
  b.className = cls;
  b.textContent = text;
  b.onclick = fn;
  return b;
}

btns.appendChild(mkBtn("暂停今日", "btn", () => {
  api.reminderPauseToday().catch(() => undefined);
  window.close();
}));
btns.appendChild(mkBtn("稍后", "btn", () => {
  api.reminderSnooze().catch(() => undefined);
  window.close();
}));
btns.appendChild(mkBtn("开始复习", "btn primary", () => {
  api.reminderStartReview().catch(() => undefined);
  window.close();
}));
box.appendChild(btns);
root.appendChild(box);
// 非按钮区域可拖动提醒窗口
enableWindowDrag(box);

// 首次：内容已就绪 → 通知后端显示（不激活、不抢焦点）。
// 复用路径：后端带新查询串再次触发 → 更新文案并重新通知显示（幂等）。
listen<string>("popup-ready", (ev) => {
  if (ev.payload) {
    const p = parseDue(ev.payload);
    due = p.due;
    fresh = p.fresh;
    renderTitle();
  }
  api.popupReady("reminder").catch(() => undefined);
}).catch(() => undefined);
api.popupReady("reminder").catch(() => undefined);
