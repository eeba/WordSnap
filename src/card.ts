// 单词卡片窗口：OCR 结果 → 勾选 → 查词典 → 保存。
import { convertFileSrc } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { api, errMsg, type CardData, type DictEntry } from "./ipc";
import { speak } from "./theme";
import { enableWindowDrag } from "./drag";

interface Item {
  raw: string;
  lemma: string;
  known: boolean;
  count: number;
  checked: boolean;
  entry?: DictEntry;
  manualTrans?: string;
}

const style = document.createElement("style");
style.textContent = `
  :root { color-scheme: light dark; }
  * { box-sizing:border-box; margin:0; padding:0; }
  html, body { height:100%; }
  #card { height:100%; }
  body {
    font-family:-apple-system,BlinkMacSystemFont,"SF Pro Text","PingFang SC",sans-serif;
    font-size:13px; color:var(--fg); background:var(--bg);
    -webkit-font-smoothing:antialiased; overflow:hidden;
  }
  :root { --accent:#5b52e0; --accent-soft:rgba(91,82,224,.12); --bg:#fff; --bg-s:#f2f2f5;
    --fg:#1d1d1f; --fg2:#6e6e76; --fg3:#a0a0a8; --line:rgba(0,0,0,.08); --line2:rgba(0,0,0,.14);
    --green:#30a46c; --amber:#d97706; --red:#dc2626; }
  @media (prefers-color-scheme: dark) { :root { --accent:#8079ff; --accent-soft:rgba(128,121,255,.16);
    --bg:#212125; --bg-s:#17171a; --fg:#f2f2f5; --fg2:#a1a1aa; --fg3:#6b6b74;
    --line:rgba(255,255,255,.09); --line2:rgba(255,255,255,.16); --green:#4ade80; --amber:#fbbf24; --red:#f87171; } }
  .card { display:flex; flex-direction:column; height:100%; }
  .card-head { display:flex; align-items:center; gap:8px; padding:12px 14px 8px;
    -webkit-app-region:drag; }
  .card-head > * { -webkit-app-region:no-drag; }
  .card-head h1 { font-size:15px; font-weight:700; letter-spacing:-.01em; }
  .spacer { flex:1; }
  .btn { font:inherit; border:1px solid var(--line2); background:var(--bg); color:var(--fg);
    border-radius:6px; padding:4px 11px; cursor:default; white-space:nowrap; }
  .btn:hover { background:var(--bg-s); }
  .btn.primary { background:var(--accent); border-color:transparent; color:#fff; }
  .btn.primary:hover { filter:brightness(1.08); }
  .btn.ghost { border-color:transparent; background:transparent; color:var(--fg2); }
  .btn.sm { padding:2px 8px; font-size:12px; }
  .btn:disabled { opacity:.45; }
  .shot { margin:0 14px 8px; border:1px solid var(--line); border-radius:8px; overflow:hidden;
    max-height:130px; background:var(--bg-s); cursor:zoom-in; flex-shrink:0; }
  .shot img { display:block; width:100%; max-height:130px; object-fit:cover; object-position:top left; }
  .ocrtext { margin:0 14px 8px; font-size:11.5px; color:var(--fg2); background:var(--bg-s);
    border:1px solid var(--line); border-radius:8px; padding:7px 10px; max-height:64px; overflow-y:auto;
    user-select:text; line-height:1.5; flex-shrink:0; white-space:pre-wrap; }
  .words { flex:1; min-height:60px; overflow-y:auto; border-top:1px solid var(--line); border-bottom:1px solid var(--line); }
  .wrow { display:flex; align-items:center; gap:9px; padding:7px 14px; cursor:default;
    border-bottom:1px solid var(--line); }
  .wrow:hover { background:var(--bg-s); }
  .wrow.active { background:var(--accent-soft); }
  .wrow input[type=checkbox] { width:14px; height:14px; accent-color:var(--accent); margin:0; }
  .wrow .w { font-size:14px; font-weight:600; }
  .wrow .w .orig { font-weight:400; color:var(--fg2); font-size:12px; }
  .wrow .t { font-size:11.5px; color:var(--fg2); flex:1; overflow:hidden; text-overflow:ellipsis;
    white-space:nowrap; }
  .wrow .unknown { color:var(--amber); font-size:10.5px; border:1px solid var(--amber);
    border-radius:8px; padding:0 6px; }
  .wrow .cnt { color:var(--fg3); font-size:11px; font-variant-numeric:tabular-nums; }
  .detail { max-height:34%; min-height:0; overflow-y:auto; padding:10px 14px; border-bottom:1px solid var(--line);
    flex-shrink:0; user-select:text; }
  .detail .hw { font-size:19px; font-weight:700; display:flex; align-items:center; gap:6px; }
  .detail .ph { color:var(--fg2); font-size:13px; font-weight:400; }
  .detail .tr { margin-top:5px; white-space:pre-wrap; line-height:1.6; }
  .detail .ex { margin-top:6px; font-size:12px; color:var(--fg2); background:var(--bg-s);
    border-radius:6px; padding:6px 9px; }
  .detail .src-tag { font-size:10px; color:var(--fg3); margin-top:6px; }
  .detail textarea { width:100%; font:inherit; background:var(--bg-s); color:var(--fg);
    border:1px solid var(--line2); border-radius:6px; padding:5px 8px; margin-top:5px; resize:vertical;
    outline:none; }
  .card-foot { display:flex; align-items:center; gap:8px; padding:10px 14px; flex-shrink:0; }
  .toast { position:fixed; bottom:52px; left:50%; transform:translateX(-50%); background:var(--fg);
    color:var(--bg); padding:5px 14px; border-radius:7px; font-size:12px; font-weight:500;
    box-shadow:0 6px 24px rgba(0,0,0,.25); z-index:9; opacity:0; transition:opacity .2s;
    pointer-events:none; }
  .toast.show { opacity:1; }
  .loading { flex:1; display:flex; align-items:center; justify-content:center; color:var(--fg3); }
  .exists { color:var(--green); font-size:10.5px; }
`;
document.head.appendChild(style);

const root = document.getElementById("card")!;
{
  const loading = document.createElement("div");
  loading.className = "card";
  const inner = document.createElement("div");
  inner.className = "loading";
  inner.textContent = "识别中…";
  loading.appendChild(inner);
  root.appendChild(loading);
}

let data: CardData | null = null;
let items: Item[] = [];
let activeIdx = -1;
let editOpen = false;

function toast(m: string) {
  let t = root.querySelector(".toast");
  if (!t) {
    t = document.createElement("div");
    t.className = "toast";
    root.appendChild(t);
  }
  t.textContent = m;
  t.classList.add("show");
  setTimeout(() => t!.classList.remove("show"), 2000);
}

function fmtEntryShort(e?: DictEntry) {
  if (!e || e.source === "none") return "";
  return e.translation.split("\n").filter(Boolean)[0] ?? "";
}

function render() {
  if (!data) return;
  const nChecked = items.filter((i) => i.checked).length;
  root.innerHTML = "";
  const card = document.createElement("div");
  card.className = "card";

  // 头部
  const head = document.createElement("div");
  head.className = "card-head";
  const h1 = document.createElement("h1");
  h1.textContent = "取词卡片";
  head.appendChild(h1);
  head.appendChild(mkSpacer());
  const retryBtn = mkBtn("重新识别", "btn sm ghost", async () => {
    try {
      data = await api.retryOcr(data!.screenshot);
      await hydrate();
      render();
    } catch (e) {
      toast(errMsg(e));
    }
  });
  head.appendChild(retryBtn);
  const closeBtn = mkBtn("关闭", "btn sm", () => api.closeWindow());
  head.appendChild(closeBtn);
  card.appendChild(head);
  // 卡片头部空白区可拖动窗口（WKWebView 不支持 -webkit-app-region）
  enableWindowDrag(head);

  // 截图
  if (data.thumb) {
    const shot = document.createElement("div");
    shot.className = "shot";
    const im = document.createElement("img");
    im.src = convertFileSrc(data.thumb);
    im.onclick = () => {
      shot.dataset.zoom = shot.dataset.zoom === "1" ? "" : "1";
      const zoomed = shot.dataset.zoom === "1";
      im.style.maxHeight = zoomed ? "260px" : "130px";
      im.style.objectFit = zoomed ? "contain" : "cover";
    };
    shot.appendChild(im);
    card.appendChild(shot);
  }

  // OCR 文本
  if (data.text.trim()) {
    const txt = document.createElement("div");
    txt.className = "ocrtext";
    txt.textContent = data.text;
    card.appendChild(txt);
  }

  // 词列表
  const list = document.createElement("div");
  list.className = "words";
  items.forEach((it, i) => {
    const row = document.createElement("div");
    row.className = "wrow" + (i === activeIdx ? " active" : "");
    const cb = document.createElement("input");
    cb.type = "checkbox";
    cb.checked = it.checked;
    cb.onchange = () => (it.checked = cb.checked);
    row.appendChild(cb);
    const w = document.createElement("span");
    w.className = "w";
    w.textContent = it.lemma;
    if (it.raw.toLowerCase() !== it.lemma) {
      w.appendChild(document.createTextNode(" "));
      const orig = document.createElement("span");
      orig.className = "orig";
      orig.textContent = `(${it.raw})`;
      w.appendChild(orig);
    }
    row.appendChild(w);
    const t = document.createElement("span");
    t.className = "t";
    t.textContent = fmtEntryShort(it.entry);
    row.appendChild(t);
    if (!it.known) {
      const u = document.createElement("span");
      u.className = "unknown";
      u.textContent = "疑似生词/专有名词";
      row.appendChild(u);
    }
    if (it.count > 1) {
      const c = document.createElement("span");
      c.className = "cnt";
      c.textContent = `×${it.count}`;
      row.appendChild(c);
    }
    row.onclick = async (e) => {
      if ((e.target as HTMLElement).tagName === "INPUT") return;
      activeIdx = i;
      editOpen = false;
      render();
      if (!items[i].entry) {
        try {
          items[i].entry = await api.lookupWord(it.raw);
          render();
        } catch {
          /* ignore */
        }
      }
    };
    list.appendChild(row);
  });
  if (!items.length) {
    const empty = document.createElement("div");
    empty.style.cssText = "padding:26px;text-align:center;color:var(--fg3)";
    empty.textContent = "未识别到英文单词，试试重新框选更大的区域";
    list.appendChild(empty);
  }
  card.appendChild(list);

  // 选中词详情
  if (activeIdx >= 0 && items[activeIdx]) {
    card.appendChild(detailEl(items[activeIdx]));
  }

  // 底部操作
  const foot = document.createElement("div");
  foot.className = "card-foot";
  const selAll = mkBtn(items.length && nChecked === items.length ? "取消全选" : "全选", "btn sm ghost", () => {
    const all = nChecked !== items.length;
    items.forEach((i) => (i.checked = all));
    render();
  });
  foot.appendChild(selAll);
  foot.appendChild(mkSpacer());
  const saveBtn = mkBtn(`收录 ${nChecked || ""}`.trim(), "btn primary", saveChecked);
  saveBtn.disabled = nChecked === 0;
  foot.appendChild(saveBtn);
  card.appendChild(foot);

  root.appendChild(card);
}

function detailEl(it: Item) {
  const wrap = document.createElement("div");
  wrap.className = "detail";
  const e = it.entry;
  if (!e || e.source === "none") {
    wrap.textContent = it.known
      ? "点击该行加载词典释义"
      : "本地词典未收录该词——可能是专有名词或拼写变体。可手动填写释义后收录。";
    if (!it.known) {
      const ta = document.createElement("textarea");
      ta.rows = 2;
      ta.placeholder = "手动填写中文释义（可选）";
      wrap.appendChild(ta);
      ta.oninput = () => (it.manualTrans = ta.value);
    }
    return wrap;
  }
  const hw = document.createElement("div");
  hw.className = "hw";
  hw.textContent = e.word;
  const ph = document.createElement("span");
  ph.className = "ph";
  ph.textContent = e.phonetic;
  hw.appendChild(ph);
  hw.appendChild(mkSpeakBtn(e.word));
  wrap.appendChild(hw);
  if (e.translation) {
    const tr = document.createElement("div");
    tr.className = "tr";
    tr.textContent = e.translation;
    wrap.appendChild(tr);
  }
  if (e.definition) {
    const df = document.createElement("div");
    df.className = "tr";
    df.style.fontSize = "12px";
    df.style.color = "var(--fg2)";
    df.textContent = e.definition;
    wrap.appendChild(df);
  }
  if (e.exampleEn) {
    const ex = document.createElement("div");
    ex.className = "ex";
    ex.textContent = e.exampleEn + (e.exampleCn ? "\n" + e.exampleCn : "");
    const b = mkSpeakBtn(e.exampleEn);
    b.style.marginLeft = "4px";
    ex.appendChild(b);
    wrap.appendChild(ex);
  }
  const tag = document.createElement("div");
  tag.className = "src-tag";
  tag.textContent = { local: "本地词典", online: "在线词典", cache: "缓存", manual: "手动" }[e.source] ?? e.source;
  wrap.appendChild(tag);
  const editBtn = mkBtn(editOpen ? "收起编辑" : "编辑释义", "btn sm ghost", async () => {
    editOpen = !editOpen;
    render();
  });
  wrap.appendChild(editBtn);
  if (editOpen) {
    const mk = (label: string, key: keyof DictEntry, rows = 1) => {
      const lb = document.createElement("div");
      lb.style.cssText = "font-size:11px;color:var(--fg2);margin-top:6px";
      lb.textContent = label;
      wrap.appendChild(lb);
      const ta = rows > 1 ? document.createElement("textarea") : Object.assign(document.createElement("input"), { type: "text" });
      (ta as HTMLTextAreaElement).rows = rows;
      (ta as HTMLTextAreaElement).value = String(e[key] ?? "");
      ta.oninput = () => ((e[key] as string) = (ta as HTMLTextAreaElement).value);
      wrap.appendChild(ta);
    };
    mk("音标", "phonetic");
    mk("中文释义（每行一条）", "translation", 3);
    const ok = mkBtn("保存释义（应用到词库该词）", "btn primary sm", async () => {
      try {
        await api.updateDictEntry({ ...e, source: "manual" });
        it.entry = { ...e, source: "manual" };
        editOpen = false;
        toast("释义已更新");
        render();
      } catch (err) {
        toast(errMsg(err));
      }
    });
    ok.style.marginTop = "8px";
    wrap.appendChild(ok);
  }
  return wrap;
}

function mkSpacer(): HTMLDivElement {
  const d = document.createElement("div");
  d.className = "spacer";
  return d;
}

function mkBtn(text: string, cls: string, fn: () => void): HTMLButtonElement {
  const b = document.createElement("button");
  b.className = cls;
  b.textContent = text;
  b.onclick = fn;
  return b;
}

/** 朗读按钮（扬声器图标，SVG 而非 emoji）。 */
function mkSpeakBtn(target: string): HTMLButtonElement {
  const b = document.createElement("button");
  b.className = "btn sm ghost";
  b.title = "朗读";
  b.style.cssText = "display:inline-flex;align-items:center;padding:2px 6px";
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("width", "13");
  svg.setAttribute("height", "13");
  svg.setAttribute("fill", "none");
  svg.setAttribute("stroke", "currentColor");
  svg.setAttribute("stroke-width", "1.8");
  svg.setAttribute("stroke-linecap", "round");
  svg.setAttribute("stroke-linejoin", "round");
  for (const d of ["M11 5 6 9H2v6h4l5 4V5Z", "M15.5 8.5a5 5 0 0 1 0 7"]) {
    const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
    path.setAttribute("d", d);
    svg.appendChild(path);
  }
  b.appendChild(svg);
  b.onclick = () => speak(target);
  return b;
}

function manualEntry(it: Item): DictEntry {
  return {
    word: it.lemma, phonetic: "", translation: it.manualTrans ?? "",
    definition: "", pos: "", exampleEn: "", exampleCn: "", source: "manual",
  };
}

async function saveChecked() {
  const chosen = items.filter((i) => i.checked);
  if (!chosen.length || !data) return;
  try {
    if (chosen.length === 1) {
      const it = chosen[0];
      const entry = it.entry && it.entry.source !== "none" ? it.entry : manualEntry(it);
      await api.saveWord({
        word: it.lemma, lemma: it.lemma, entry,
        screenshot: data.screenshot, context: data.text,
      });
      // 手动填写/编辑过的释义写回词典缓存（source=manual，之后不被覆盖）
      if (entry.source === "manual") {
        await api.updateDictEntry(entry).catch(() => undefined);
      }
    } else {
      await api.batchSave({
        items: chosen.map((i) => ({
          word: i.lemma,
          lemma: i.lemma,
          entry: i.entry && i.entry.source !== "none" ? i.entry : manualEntry(i),
        })),
        screenshot: data.screenshot,
        context: data.text,
      });
      for (const i of chosen) {
        if (!i.entry || i.entry.source === "none") {
          await api.updateDictEntry(manualEntry(i)).catch(() => undefined);
        }
      }
    }
    items.forEach((i) => (i.checked = false));
    // 收录完成即收起卡片；主界面各页由后端 word-added 事件自动刷新
    await api.closeWindow().catch(() => undefined);
  } catch (e) {
    toast(errMsg(e));
  }
}

async function hydrate() {
  items = data!.words.map((w) => ({ ...w, checked: w.known }));
  activeIdx = items.findIndex((i) => i.checked);
  if (activeIdx < 0) activeIdx = items.length ? 0 : -1;
  // 预载选中词的释义
  for (const it of items) {
    if (!it.known) continue;
    try {
      it.entry = await api.lookupWord(it.raw);
    } catch {
      /* 保持空 */
    }
  }
}

// 数据由后端状态取（卡片窗口可能复用，避免 emit 竞态）。
// 页面 JS 比后端写状态稍慢启动时轮询几秒。
let shown = false;
function show() {
  if (shown) return;
  shown = true;
  api.cardReady().catch(() => undefined);
}

function emptyState() {
  root.textContent = "";
  const d = document.createElement("div");
  d.className = "card";
  const inner = document.createElement("div");
  inner.className = "loading";
  inner.textContent = "未收到识别结果";
  d.appendChild(inner);
  root.appendChild(d);
}

let tries = 0;
async function pull() {
  if (data) return;
  try {
    const d = await api.cardConsume();
    if (d) {
      data = d;
      await hydrate();
      render();
      show();
      return;
    }
  } catch {
    /* 后端还没写好，继续等 */
  }
  if (++tries < 40) setTimeout(pull, 150);
  else {
    emptyState();
    show();
  }
}
pull();

// 窗口复用时后端 emit card-refresh：重新拉取新一批识别结果。
listen("card-refresh", () => {
  data = null;
  tries = 0;
  pull();
}).catch(() => undefined);
