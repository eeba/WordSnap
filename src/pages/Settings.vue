<script setup lang="ts">
import { onMounted, ref } from "vue";
import { open, message } from "@tauri-apps/plugin-dialog";
import { api, errMsg, type Settings } from "../ipc";
import { store, toast, refreshSettings } from "../store";
import { applyTheme, speak } from "../theme";

const s = ref<Settings | null>(null);
const perms = ref<{ screenCapture: boolean; accessibility: boolean } | null>(null);
const version = ref("");
const dataDirStr = ref("");
const recording = ref(false);
const hotkeyText = ref("");
const testing = ref(false);

onMounted(async () => {
  await refreshSettings();
  s.value = store.settings;
  dndOn.value = s.value?.dndStartMinute != null;
  try {
    perms.value = await api.checkPermissions();
    version.value = await api.getVersion();
    dataDirStr.value = await api.dataDir();
  } catch (e) {
    toast(errMsg(e));
  }
});

async function patch(p: Partial<Settings>) {
  if (!s.value) return;
  const optimistic = { ...s.value, ...p };
  s.value = optimistic;
  if (p.theme) applyTheme(p.theme);
  try {
    s.value = await api.updateSettings(p);
  } catch (e) {
    toast(errMsg(e));
    await refreshSettings();
    s.value = store.settings;
  }
}

// ------- 快捷键录制 -------
function comboFromEvent(e: KeyboardEvent): string | null {
  const mods: string[] = [];
  if (e.altKey) mods.push("Alt");
  if (e.ctrlKey) mods.push("Ctrl");
  if (e.metaKey) mods.push("Cmd");
  if (e.shiftKey) mods.push("Shift");
  const key = e.key;
  if (["Alt", "Control", "Meta", "Shift"].includes(key)) return null;
  if (!mods.length) return null; // 必须有修饰键
  const k = key.length === 1 ? key.toUpperCase() : key;
  return [...mods, k].join("+");
}
function prettyCombo(c: string) {
  return c
    .replace(/Alt/g, "⌥").replace(/Ctrl/g, "⌃").replace(/Cmd/g, "⌘").replace(/Shift/g, "⇧")
    .replace(/\+/g, "");
}
function startRecord() {
  recording.value = true;
  hotkeyText.value = "按下新快捷键…（Esc 取消）";
  window.addEventListener("keydown", onRecordKey, true);
}
async function onRecordKey(e: KeyboardEvent) {
  e.preventDefault();
  e.stopPropagation();
  if (e.key === "Escape") return stopRecord();
  const combo = comboFromEvent(e);
  if (!combo) {
    hotkeyText.value = "请包含至少一个修饰键（⌥⇧⌘⌃）";
    return;
  }
  stopRecord();
  hotkeyText.value = prettyCombo(combo);
  await patch({ shortcut: combo });
  toast("快捷键已更新");
}
function stopRecord() {
  recording.value = false;
  hotkeyText.value = s.value ? prettyCombo(s.value.shortcut) : "";
  window.removeEventListener("keydown", onRecordKey, true);
}
onMounted(() => {
  if (s.value) hotkeyText.value = prettyCombo(s.value.shortcut);
});

// ------- 权限 -------
async function reqScreen() {
  await api.requestScreenCapture();
  await message(
    "已打开「系统设置 → 隐私与安全性 → 屏幕录制」。请允许 WordSnap；若列表中没有 WordSnap，点列表下方的 + 添加。授权后应用会自动重启生效。",
    { title: "屏幕录制权限" },
  );
  setTimeout(async () => (perms.value = await api.checkPermissions()), 1500);
}
async function reqAx() {
  await api.requestAccessibility();
  await message("请在「系统设置 → 隐私与安全性 → 辅助功能」中勾选 WordSnap。", { title: "辅助功能权限" });
  setTimeout(async () => (perms.value = await api.checkPermissions()), 1500);
}

// ------- 备份 / 恢复 -------
async function doBackup() {
  const path = await open({
    title: "选择备份保存位置",
    defaultPath: `wordsnap-backup-${new Date().toISOString().slice(0, 10)}.db`,
    filters: [{ name: "SQLite 数据库", extensions: ["db"] }],
  });
  if (!path || typeof path !== "string") return;
  try {
    await api.backupDb(path);
    toast("备份完成");
  } catch (e) {
    toast("备份失败：" + errMsg(e));
  }
}
async function doRestore() {
  const path = await open({
    title: "选择备份文件",
    multiple: false,
    filters: [{ name: "SQLite 数据库", extensions: ["db"] }],
  });
  if (!path || typeof path !== "string") return;
  const r = await message("恢复将覆盖当前全部单词数据（截图文件不受影响）。继续？", { title: "恢复备份", kind: "warning", buttons: "OkCancel" });
  if (r !== "Ok") return;
  try {
    await api.restoreDb(path);
    toast("恢复完成");
    await refreshSettings();
  } catch (e) {
    toast("恢复失败：" + errMsg(e));
  }
}

// ------- 提醒测试 -------
async function testReminder() {
  testing.value = true;
  try {
    await api.schedTriggerNow();
  } catch (e) {
    const m = errMsg(e);
    if (!m.includes("没有到期")) toast(m);
    else toast("先在单词库里让几个词到期，再测提醒");
  } finally {
    testing.value = false;
  }
}

const dndOn = ref(false);
function toggleDnd(on: boolean) {
  dndOn.value = on;
  patch({
    dndStartMinute: on ? s.value?.dndStartMinute ?? 1380 : null,
    dndEndMinute: on ? s.value?.dndEndMinute ?? 480 : null,
  });
}
function minToHHMM(m: number | null | undefined, def = "23:00") {
  if (m == null) return def;
  const h = Math.floor(m / 60), mm = m % 60;
  return `${String(h).padStart(2, "0")}:${String(mm).padStart(2, "0")}`;
}
function hhmmToMin(v: string): number {
  const [h, m] = v.split(":").map(Number);
  return (h || 0) * 60 + (m || 0);
}
</script>

<template>
  <div class="page" v-if="s">
    <div class="topbar" style="padding:0;margin-bottom:8px">
      <div class="title" style="font-size:21px;font-weight:700;letter-spacing:-.02em">设置</div>
    </div>

    <!-- 权限 -->
    <template v-if="perms && (!perms.screenCapture || !perms.accessibility)">
      <div class="section-title">系统权限</div>
      <div class="setting-row" v-if="!perms.screenCapture">
        <div style="flex:1">
          <div class="s-label">屏幕录制</div>
          <div class="s-desc">截屏取词必需。授权后应用会自动重启生效。</div>
        </div>
        <button class="btn primary sm" @click="reqScreen">去授权</button>
      </div>
      <div class="setting-row" v-if="!perms.accessibility">
        <div style="flex:1">
          <div class="s-label">辅助功能</div>
          <div class="s-desc">用于全屏检测与前台应用判断，可选。</div>
        </div>
        <button class="btn sm" @click="reqAx">去授权</button>
      </div>
    </template>

    <div class="section-title" v-else-if="perms">系统权限</div>
    <div class="setting-row" v-if="perms">
      <div style="flex:1"><div class="s-label">运行状态</div>
        <div class="s-desc">屏幕录制 {{ perms.screenCapture ? "已授权" : "未授权" }} · 辅助功能 {{ perms.accessibility ? "已授权" : "未授权" }}</div></div>
      <span v-if="perms.screenCapture && perms.accessibility" style="color:var(--green);display:inline-flex;align-items:center;gap:4px">
        <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m4.5 12.5 5 5 10-11"/></svg>
        就绪
      </span>
    </div>

    <!-- 快捷键 -->
    <div class="section-title">截屏取词</div>
    <div class="setting-row">
      <div style="flex:1"><div class="s-label">全局快捷键</div>
        <div class="s-desc">任意应用中按下即可开始框选截图</div></div>
      <button class="btn sm" :class="{ primary: recording }" @click="recording ? stopRecord() : startRecord()">
        {{ hotkeyText || prettyCombo(s.shortcut) }}
      </button>
    </div>
    <div class="setting-row">
      <div style="flex:1"><div class="s-label">OCR 包含中文</div>
        <div class="s-desc">中英混排文本时开启，识别稍慢</div></div>
      <div class="switch" :class="{ on: s.ocrWithChinese }" @click="patch({ ocrWithChinese: !s.ocrWithChinese })" />
    </div>
    <div class="setting-row">
      <div style="flex:1"><div class="s-label">在线词典补充</div>
        <div class="s-desc">本地词库查不到时查询在线词典（仅发送单词本身）</div></div>
      <div class="switch" :class="{ on: s.dictOnlineFallback }" @click="patch({ dictOnlineFallback: !s.dictOnlineFallback })" />
    </div>

    <!-- 复习提醒 -->
    <div class="section-title">复习提醒</div>
    <div class="setting-row">
      <div style="flex:1"><div class="s-label">定时复习提醒</div>
        <div class="s-desc">到期单词较多时弹出轻量提醒，不打断操作</div></div>
      <div class="switch" :class="{ on: s.timedReviewEnabled }" @click="patch({ timedReviewEnabled: !s.timedReviewEnabled })" />
    </div>
    <div class="setting-row">
      <div style="flex:1"><div class="s-label">提醒间隔</div>
        <div class="s-desc">两次提醒之间的最短间隔</div></div>
      <select :value="s.reminderIntervalMin" @change="patch({ reminderIntervalMin: Number(($event.target as HTMLSelectElement).value) })">
        <option :value="15">15 分钟</option>
        <option :value="30">30 分钟</option>
        <option :value="60">1 小时</option>
        <option :value="120">2 小时</option>
      </select>
    </div>
    <div class="setting-row">
      <div style="flex:1"><div class="s-label">每次复习批大小</div>
        <div class="s-desc">一批复习的单词数</div></div>
      <select :value="s.reviewBatchSize" @change="patch({ reviewBatchSize: Number(($event.target as HTMLSelectElement).value) })">
        <option :value="3">3 个</option>
        <option :value="5">5 个</option>
        <option :value="10">10 个</option>
        <option :value="20">20 个</option>
      </select>
    </div>
    <div class="setting-row">
      <div style="flex:1"><div class="s-label">活跃时段</div>
        <div class="s-desc">仅在此时段内提醒</div></div>
      <div class="row">
        <input type="time" :value="minToHHMM(s.activeStartHour * 60, '09:00')" style="width:92px"
               @change="patch({ activeStartHour: Math.floor(hhmmToMin(($event.target as HTMLInputElement).value) / 60) })" />
        <span class="faint">—</span>
        <input type="time" :value="minToHHMM(s.activeEndHour * 60, '22:00')" style="width:92px"
               @change="patch({ activeEndHour: Math.floor(hhmmToMin(($event.target as HTMLInputElement).value) / 60) })" />
      </div>
    </div>
    <div class="setting-row">
      <div style="flex:1"><div class="s-label">免打扰时段</div>
        <div class="s-desc">如午休 12:00–14:00 不提醒</div></div>
      <div class="switch" :class="{ on: dndOn }" @click="toggleDnd(!dndOn)" />
    </div>
    <div class="setting-row" v-if="dndOn">
      <div style="flex:1"><div class="s-desc">免打扰时间范围（可跨零点）</div></div>
      <div class="row">
        <input type="time" :value="minToHHMM(s.dndStartMinute, '12:00')" style="width:92px"
               @change="patch({ dndStartMinute: hhmmToMin(($event.target as HTMLInputElement).value) })" />
        <span class="faint">—</span>
        <input type="time" :value="minToHHMM(s.dndEndMinute, '14:00')" style="width:92px"
               @change="patch({ dndEndMinute: hhmmToMin(($event.target as HTMLInputElement).value) })" />
      </div>
    </div>
    <div class="setting-row">
      <div style="flex:1"><div class="s-label">直接打开复习窗口</div>
        <div class="s-desc">默认只弹轻量提醒；开启后到点直接打开复习窗口</div></div>
      <div class="switch" :class="{ on: s.autoOpenReview }" @click="patch({ autoOpenReview: !s.autoOpenReview })" />
    </div>
    <div class="setting-row">
      <div style="flex:1"><div class="s-label">全屏时不打扰</div>
        <div class="s-desc">检测到你在全屏应用（视频/演示/游戏）时推迟提醒</div></div>
      <div class="switch" :class="{ on: s.skipFullscreen }" @click="patch({ skipFullscreen: !s.skipFullscreen })" />
    </div>
    <div class="setting-row">
      <div style="flex:1"><div class="s-label">测试提醒</div>
        <div class="s-desc">立即弹一次复习提醒（需有到期单词）</div></div>
      <button class="btn sm" :disabled="testing" @click="testReminder">发送测试提醒</button>
    </div>

    <!-- 通用 -->
    <div class="section-title">通用</div>
    <div class="setting-row">
      <div style="flex:1"><div class="s-label">开机自动启动</div>
        <div class="s-desc">登录时后台静默启动，随时待命</div></div>
      <div class="switch" :class="{ on: s.autostart }" @click="patch({ autostart: !s.autostart })" />
    </div>
    <div class="setting-row">
      <div style="flex:1"><div class="s-label">主题</div></div>
      <div class="seg">
        <button v-for="t in ([['auto', '跟随系统'], ['light', '浅色'], ['dark', '深色']] as const)" :key="t[0]"
                :class="{ on: s.theme === t[0] }" @click="patch({ theme: t[0] })">{{ t[1] }}</button>
      </div>
    </div>
    <div class="setting-row">
      <div style="flex:1"><div class="s-label">发音语速</div>
        <div class="s-desc">{{ s.speechRate }}</div></div>
      <div class="row">
        <input type="range" min="120" max="240" step="10" :value="s.speechRate"
               @change="patch({ speechRate: Number(($event.target as HTMLInputElement).value) })"
               style="width:130px;accent-color:var(--accent)" />
        <button class="btn ghost sm" @click="speak('pronunciation', s.speechRate)">试听</button>
      </div>
    </div>

    <!-- 数据 -->
    <div class="section-title">数据</div>
    <div class="setting-row">
      <div style="flex:1"><div class="s-label">备份数据库</div>
        <div class="s-desc">导出完整词库为 SQLite 文件</div></div>
      <button class="btn sm" @click="doBackup">选择位置…</button>
    </div>
    <div class="setting-row">
      <div style="flex:1"><div class="s-label">从备份恢复</div>
        <div class="s-desc">覆盖当前词库（不可撤销）</div></div>
      <button class="btn sm danger" @click="doRestore">选择文件…</button>
    </div>
    <div class="setting-row">
      <div style="flex:1"><div class="s-label">数据目录</div>
        <div class="s-desc" style="user-select:text;word-break:break-all">{{ dataDirStr }}</div></div>
    </div>

    <!-- 关于 -->
    <div class="section-title">关于</div>
    <div class="setting-row">
      <div style="flex:1">
        <div class="s-label">WordSnap <span class="faint mono-num">v{{ version }}</span></div>
        <div class="s-desc">截图取词的生词本。所有数据仅保存在本机，截图与词库不会上传。</div>
        <div class="s-desc">OCR 由 macOS 系统 Vision 框架完成 · 内置 ECDICT 精简词典</div>
      </div>
    </div>
  </div>
  <div v-else class="page faint" style="display:flex;align-items:center;justify-content:center">加载中…</div>
</template>

<style scoped>
kbd {
  font-family: inherit;
  font-size: 11px;
  background: var(--bg-sunken);
  border: 1px solid var(--line);
  border-bottom-width: 2px;
  border-radius: 4px;
  padding: 0 5px;
}
</style>
