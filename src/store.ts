// 轻量全局状态：到期数、当前设置、toast。
import { reactive } from "vue";
import { api, type Settings } from "./ipc";
import { applyTheme } from "./theme";

export const store = reactive({
  dueCount: 0,
  settings: null as Settings | null,
  toast: "",
});

let toastTimer: number | undefined;
export function toast(msg: string) {
  store.toast = msg;
  clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => (store.toast = ""), 2400);
}

export async function refreshDue() {
  try {
    const r = await api.reviewSummary();
    store.dueCount = r.dueLeft;
  } catch {
    /* ignore */
  }
}

export async function refreshSettings() {
  try {
    store.settings = await api.getSettings();
    applyTheme(store.settings.theme);
  } catch {
    /* ignore */
  }
}
