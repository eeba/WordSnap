<script setup lang="ts">
import { onMounted } from "vue";
import { useRouter } from "vue-router";
import { store, refreshDue, refreshSettings, toast } from "./store";
import { api } from "./ipc";
import { enableWindowDragOn } from "./drag";
import { listen } from "@tauri-apps/api/event";

const router = useRouter();

onMounted(async () => {
  // 页面已挂载、样式已应用后再让后端显示主窗口（setup 不再自动显示），避免启动黑屏。
  // 注意不要用 requestAnimationFrame：隐藏窗口的 rAF 会被 WebKit 节流，可能永不触发。
  api.mainReady().catch(() => undefined);
  // 侧栏与顶栏空白区可拖动主窗口（WKWebView 不支持 -webkit-app-region）
  enableWindowDragOn(".sidebar, .topbar");
  await refreshSettings();
  await refreshDue();
  // 后端推送：新词入库 / 复习进度 → 刷新角标
  listen("word-added", () => refreshDue());
  listen("review-progress", () => refreshDue());
  // 快捷键 / 托盘触发取词但缺少权限时，后端把主窗口带到前台并推送提示
  listen<string>("capture-error", (ev) => toast(ev.payload));
  const t = window.setInterval(refreshDue, 60_000);
  window.addEventListener("beforeunload", () => clearInterval(t));
});
</script>

<template>
  <div class="shell">
    <aside class="sidebar">
      <div class="brand">
        <img src="/src/assets/icon-64.png" alt="" />
        <span>WordSnap</span>
      </div>
      <RouterLink class="nav-item" :class="{ active: $route.path === '/' }" to="/">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 10.5 12 3l9 7.5"/><path d="M5 9.5V21h14V9.5"/></svg>
        首页
      </RouterLink>
      <RouterLink class="nav-item" :class="{ active: $route.path === '/words' }" to="/words">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20V3H6.5A2.5 2.5 0 0 0 4 5.5v14z"/><path d="M4 19.5A2.5 2.5 0 0 0 6.5 22H20v-5"/></svg>
        单词库
      </RouterLink>
      <RouterLink class="nav-item" :class="{ active: $route.path === '/review' }" to="/review">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 1 1-3-6.7"/><path d="M21 3v6h-6"/></svg>
        复习
        <span v-if="store.dueCount" class="count mono-num">{{ store.dueCount }}</span>
      </RouterLink>
      <RouterLink class="nav-item" :class="{ active: $route.path === '/stats' }" to="/stats">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4 20V10"/><path d="M10 20V4"/><path d="M16 20v-8"/><path d="M22 20H2"/></svg>
        统计
      </RouterLink>
      <div class="spacer" />
      <RouterLink class="nav-item" :class="{ active: $route.path === '/settings' }" to="/settings">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.6 1.6 0 0 0 .32 1.77l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.6 1.6 0 0 0-1.77-.32 1.6 1.6 0 0 0-.97 1.47V21a2 2 0 1 1-4 0v-.1a1.6 1.6 0 0 0-1.05-1.46 1.6 1.6 0 0 0-1.77.32l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.6 1.6 0 0 0 .32-1.77 1.6 1.6 0 0 0-1.47-.97H3a2 2 0 1 1 0-4h.1a1.6 1.6 0 0 0 1.46-1.05 1.6 1.6 0 0 0-.32-1.77l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.6 1.6 0 0 0 1.77.32h.08A1.6 1.6 0 0 0 9.85 3.1V3a2 2 0 1 1 4 0v.1a1.6 1.6 0 0 0 .97 1.47 1.6 1.6 0 0 0 1.77-.32l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.6 1.6 0 0 0-.32 1.77v.08a1.6 1.6 0 0 0 1.47.97H21a2 2 0 1 1 0 4h-.1a1.6 1.6 0 0 0-1.5 1z"/></svg>
        设置
      </RouterLink>
    </aside>
    <main class="content">
      <RouterView v-slot="{ Component }">
        <Transition name="fade" mode="out-in">
          <component :is="Component" />
        </Transition>
      </RouterView>
    </main>
    <Transition name="fade"><div v-if="store.toast" class="toast">{{ store.toast }}</div></Transition>
  </div>
</template>
