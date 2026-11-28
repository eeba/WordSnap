// 主题应用：auto 跟随系统，light/dark 强制。
import { api } from "./ipc";

export function applyTheme(theme: string) {
  if (theme === "light" || theme === "dark") {
    document.documentElement.dataset.theme = theme;
  } else {
    delete document.documentElement.dataset.theme;
  }
}

let mq: MediaQueryList | null = null;

export async function initTheme() {
  try {
    const s = await api.getSettings();
    applyTheme(s.theme);
  } catch {
    /* 后端未就绪时保持 auto */
  }
  mq?.removeEventListener("change", onSystem);
  mq = window.matchMedia("(prefers-color-scheme: dark)");
  mq.addEventListener("change", onSystem);
}

function onSystem() {
  // auto 模式下 :root 的 media query 自动生效；强制模式无需处理
}

export function speak(text: string, rate = 180, voiceHint = "en") {
  try {
    speechSynthesis.cancel();
    const u = new SpeechSynthesisUtterance(text);
    const voices = speechSynthesis.getVoices();
    const wanted = voices.find(
      (v) => v.lang.startsWith(voiceHint) && /en[-_]?(US|GB)/i.test(v.lang),
    ) || voices.find((v) => v.lang.startsWith(voiceHint));
    if (wanted) u.voice = wanted;
    u.lang = wanted?.lang ?? "en-US";
    u.rate = Math.max(0.5, Math.min(2, rate / 170));
    speechSynthesis.speak(u);
  } catch {
    /* WebKit 偶发失败忽略 */
  }
}
