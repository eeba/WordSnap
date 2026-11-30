<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { useRouter } from "vue-router";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { api, errMsg, type HomeStats, type Word } from "../ipc";
import { store, toast } from "../store";

const stats = ref<HomeStats | null>(null);
const recent = ref<Word[]>([]);
const loading = ref(true);
const router = useRouter();
let unlisten: UnlistenFn | undefined;

const hotkey = computed(() => {
  const sc = store.settings?.shortcut ?? "Alt+Shift+S";
  return sc
    .replace(/Alt/g, "⌥")
    .replace(/Option/g, "⌥")
    .replace(/Shift/g, "⇧")
    .replace(/Cmd|Command/g, "⌘")
    .replace(/Ctrl|Control/g, "⌃")
    .replace(/\+/g, "");
});

async function load() {
  try {
    const r = await api.homeStats();
    stats.value = r.stats;
    recent.value = r.recent;
  } catch (e) {
    toast(errMsg(e));
  } finally {
    loading.value = false;
  }
}

onMounted(async () => {
  await load();
  // 取词卡片收录后由后端推送 word-added，刷新首页统计与最近收录
  unlisten = await listen("word-added", load);
});
onBeforeUnmount(() => unlisten?.());

function ago(ts: number): string {
  const d = Math.floor(Date.now() / 1000 - ts);
  if (d < 3600) return "刚刚";
  if (d < 86400) return `${Math.floor(d / 3600)} 小时前`;
  const days = Math.floor(d / 86400);
  if (days === 1) return "昨天";
  if (days < 30) return `${days} 天前`;
  return new Date(ts * 1000).toLocaleDateString("zh-CN");
}

async function startCapture() {
  try {
    await api.startCapture();
  } catch (e) {
    const msg = errMsg(e);
    if (msg.includes("权限")) {
      // 后端已自动发起系统授权并打开设置，授权后应用会自动重启生效
      toast("需要屏幕录制权限：请在系统设置 → 隐私与安全性 → 屏幕录制中允许 WordSnap，授权后自动生效");
    } else {
      toast(msg);
    }
  }
}
</script>

<template>
  <div class="page">
    <div class="topbar" style="padding:0;margin-bottom:8px">
      <div class="title" style="font-size:21px;font-weight:700;letter-spacing:-.02em">首页</div>
      <div class="spacer" />
      <button class="btn primary" @click="startCapture">
        <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M23 19a2 2 0 0 1-2 2H3a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4l2-3h6l2 3h4a2 2 0 0 1 2 2z"/><circle cx="12" cy="13" r="4"/></svg>
        截屏取词
        <kbd style="opacity:.75;font-size:11px;font-family:inherit">{{ hotkey }}</kbd>
      </button>
    </div>

    <div v-if="stats" class="stat-grid" style="margin-bottom:26px">
      <div class="stat"><div class="num">{{ stats.total }}</div><div class="lbl">词库总量</div></div>
      <div class="stat"><div class="num">{{ stats.todayAdded }}</div><div class="lbl">今日收录</div></div>
      <div class="stat"><div class="num" :style="{ color: stats.dueCount > 0 ? 'var(--amber)' : undefined }">{{ stats.dueCount }}</div><div class="lbl">待复习</div></div>
      <div class="stat"><div class="num">{{ stats.todayReviewed }}</div><div class="lbl">今日已复习</div></div>
      <div class="stat"><div class="num" style="color:var(--green)">{{ stats.mastered }}</div><div class="lbl">已掌握</div></div>
    </div>

    <template v-if="stats && stats.total > 0">
      <div class="row" style="margin-bottom:8px">
        <div style="font-size:15px;font-weight:600">掌握进度</div>
        <div class="spacer" />
        <span class="sub mono-num" style="font-size:12px">
          已掌握 {{ stats.mastered }} / {{ stats.total }}
        </span>
      </div>
      <div style="height:8px;border-radius:4px;background:var(--bg-sunken);overflow:hidden;display:flex;margin-bottom:26px">
        <div :style="{ width: (stats.mastered / Math.max(1, stats.total)) * 100 + '%', background: 'var(--green)' }" />
        <div :style="{ width: (stats.learning / Math.max(1, stats.total)) * 100 + '%', background: 'var(--amber)' }" />
      </div>
    </template>

    <div class="row" style="margin-bottom:6px">
      <div style="font-size:15px;font-weight:600">最近收录</div>
      <div class="spacer" />
      <RouterLink to="/words" class="btn ghost sm">全部单词 →</RouterLink>
    </div>
    <div v-if="!loading && recent.length === 0" class="faint" style="padding:30px 0;text-align:center">
      还没有单词。按 <b>{{ hotkey }}</b> 截屏取词，或在单词库里手动添加。
    </div>
    <div>
      <div v-for="w in recent" :key="w.id" class="list-row" style="padding-left:2px"
           @click="router.push('/words')">
        <div class="word-main">
          <div class="w">{{ w.word }} <span class="faint" style="font-weight:400;font-size:12px">{{ w.phonetic }}</span></div>
          <div class="t">{{ w.translation.split("\n")[0] }}</div>
        </div>
        <div class="spacer" />
        <span class="badge" :class="'s' + w.status">{{ ["待学习", "学习中", "已掌握"][w.status] }}</span>
        <span class="faint mono-num" style="font-size:12px">{{ ago(w.createdAt) }}</span>
      </div>
    </div>

    <div v-if="stats && stats.dueCount > 0" class="row" style="margin-top:26px;gap:12px;background:var(--accent-soft);padding:14px 16px;border-radius:var(--radius)">
      <div style="flex:1">
        <div style="font-weight:600">有 {{ stats.dueCount }} 个单词到期待复习</div>
        <div class="sub" style="font-size:12px">花 2 分钟过一遍，记忆更牢固</div>
      </div>
      <button class="btn primary sm" @click="router.push('/review')">开始复习</button>
    </div>
  </div>
</template>
