<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { listen } from "@tauri-apps/api/event";
import { api, errMsg, type Word } from "../ipc";
import { store, toast, refreshDue } from "../store";
import { speak } from "../theme";

const queue = ref<Word[]>([]);
const idx = ref(0);
const revealed = ref(false);
const done = ref(false);
const loading = ref(true);
const answeredCount = ref(0);
const correctCount = ref(0);
const flash = ref(""); // 上次评分反馈

const current = computed(() => queue.value[idx.value] ?? null);
const progress = computed(() =>
  queue.value.length ? Math.round((idx.value / queue.value.length) * 100) : 0,
);

async function load() {
  loading.value = true;
  try {
    const batch = store.settings?.reviewBatchSize ?? 5;
    queue.value = await api.dueWords(batch);
    idx.value = 0;
    revealed.value = false;
    done.value = queue.value.length === 0;
    answeredCount.value = 0;
    correctCount.value = 0;
  } catch (e) {
    toast(errMsg(e));
    done.value = true;
  } finally {
    loading.value = false;
  }
}

onMounted(async () => {
  await load();
  // 提醒弹窗点「开始复习」→ 已开着的复习窗口重新拉队列
  listen("review-open", () => load());
});

async function answer(q: number) {
  if (!current.value) return;
  try {
    await api.answerWord(current.value.id, q);
    answeredCount.value++;
    if (q === 2) correctCount.value++;
    flash.value = q === 0 ? "5 分钟后再见" : q === 1 ? "10 分钟后强化" : intervalHint(q);
    revealed.value = false;
    if (idx.value + 1 >= queue.value.length) {
      // 一批完成，看看还有没有到期的
      const more = await api.dueWords(1);
      if (more.length > 0) {
        const r = await api.reviewSummary();
        flash.value = `本批完成 · 还剩 ${r.dueLeft} 个`;
      } else {
        done.value = true;
      }
    }
    idx.value++;
    refreshDue();
  } catch (e) {
    toast(errMsg(e));
  }
}

function intervalHint(q: number): string {
  const w = current.value;
  if (!w) return "";
  const ladder = [10, 1440, 4320, 10080, 21600, 43200];
  const next = ladder[Math.min(w.reps + 1, ladder.length - 1)];
  if (next >= 43200) return "一个月后见";
  if (next >= 1440) return `${Math.round(next / 1440)} 天后见`;
  return `${Math.round(next / 60)} 分钟后再过一遍`;
}

function reveal() {
  revealed.value = true;
  if (current.value) speak(current.value.word);
}

const key = (e: KeyboardEvent) => {
  if (done.value || !current.value) return;
  if (!revealed.value) {
    if (e.code === "Space" || e.code === "Enter") reveal();
  } else {
    if (e.key === "1") answer(0);
    if (e.key === "2") answer(1);
    if (e.key === "3") answer(2);
  }
};
onMounted(() => window.addEventListener("keydown", key));
</script>

<template>
  <div class="rf">
    <div v-if="loading" class="rf-empty faint">加载到期单词…</div>

    <div v-else-if="done" class="rf-empty">
      <div style="margin-bottom:12px;color:var(--accent)">
        <svg viewBox="0 0 24 24" width="40" height="40" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="m8.5 12.2 2.4 2.4 4.6-4.9"/></svg>
      </div>
      <div style="font-weight:600;font-size:16px">
        {{ answeredCount ? "本轮完成" : "当前没有到期单词" }}
      </div>
      <div class="sub" style="margin-top:4px;font-size:12.5px" v-if="answeredCount">
        复习 {{ answeredCount }} 个 · 认识 {{ correctCount }} 个
      </div>
      <div class="sub" style="margin-top:4px;font-size:12.5px" v-else>
        保持节奏，到时间我会提醒你
      </div>
      <button class="btn" style="margin-top:14px" @click="load">再查一次</button>
    </div>

    <template v-else-if="current">
      <div class="rf-progress">
        <div class="rf-progress-bar" :style="{ width: progress + '%' }" />
      </div>
      <div class="row faint" style="font-size:11.5px;padding:6px 2px 0">
        <span>{{ idx + 1 }} / {{ queue.length }}</span>
        <div class="spacer" />
        <span>{{ ["待学习", "学习中"][current.status] }} · 第 {{ current.reps + 1 }} 次复习</span>
      </div>

      <div class="rf-card" @click="!revealed && reveal()">
        <div class="rf-word">{{ current.word }}</div>
        <div class="rf-meta">
          <span>{{ current.phonetic }}</span>
          <button class="btn ghost sm" @click.stop="speak(current.word)" title="朗读">
            <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M11 5 6 9H2v6h4l5 4V5Z"/><path d="M15.5 8.5a5 5 0 0 1 0 7"/></svg>
          </button>
        </div>

        <Transition name="fade">
          <div v-if="revealed" class="rf-answer">
            <div class="divider" />
            <div v-if="current.pos" class="rf-pos">{{ current.pos }}</div>
            <div class="rf-trans">{{ current.translation || "（无释义，请到单词库补充）" }}</div>
            <div v-if="current.definition" class="sub" style="white-space:pre-wrap;font-size:12.5px;margin-top:6px">
              {{ current.definition }}
            </div>
            <div v-if="current.exampleEn" class="rf-example">
              {{ current.exampleEn }}
              <button class="btn ghost sm" style="padding:0 5px" @click.stop="speak(current.exampleEn)" title="朗读">
                <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M11 5 6 9H2v6h4l5 4V5Z"/><path d="M15.5 8.5a5 5 0 0 1 0 7"/></svg>
              </button>
              <div class="sub" style="font-size:12px">{{ current.exampleCn }}</div>
            </div>
          </div>
        </Transition>

        <div v-if="!revealed" class="faint rf-hint">点击卡片或按空格显示释义</div>
      </div>

      <div class="rf-actions">
        <template v-if="revealed">
          <button class="btn ans again" @click="answer(0)">不认识 <kbd>1</kbd></button>
          <button class="btn ans fuzzy" @click="answer(1)">模糊 <kbd>2</kbd></button>
          <button class="btn ans know" @click="answer(2)">认识 <kbd>3</kbd></button>
        </template>
        <button v-else class="btn primary" style="padding:7px 22px" @click="reveal">
          显示释义 <kbd style="opacity:.7">空格</kbd>
        </button>
      </div>
      <div v-if="flash" class="rf-flash sub">{{ flash }}</div>
    </template>
  </div>
</template>

<style scoped>
.rf { display: flex; flex-direction: column; height: 100%; flex: 1; min-width: 0; padding: 18px 22px 20px; }
.rf-progress { height: 3px; border-radius: 2px; background: var(--bg-sunken); overflow: hidden; }
.rf-progress-bar { height: 100%; background: var(--accent); transition: width 0.3s ease; }
.rf-empty { flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; text-align: center; }
.rf-card {
  flex: 1;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  text-align: center;
  cursor: pointer;
  min-height: 0;
  overflow-y: auto;
  padding: 18px 4px;
}
.rf-word { font-size: 40px; font-weight: 700; letter-spacing: -0.025em; }
.rf-meta { display: flex; align-items: center; gap: 4px; color: var(--fg-2); margin-top: 4px; font-size: 15px; }
.rf-answer { width: 100%; max-width: 420px; margin-top: 6px; user-select: text; }
.rf-answer .divider { margin: 12px 0; }
.rf-pos { display: inline-block; font-size: 11px; color: var(--accent); background: var(--accent-soft); padding: 1px 8px; border-radius: 10px; margin-bottom: 6px; }
.rf-trans { font-size: 15px; font-weight: 500; white-space: pre-wrap; line-height: 1.7; }
.rf-example { margin-top: 12px; font-size: 13.5px; background: var(--bg); border: 1px solid var(--line); border-radius: 8px; padding: 9px 12px; text-align: left; }
.rf-hint { font-size: 12px; margin-top: 18px; }
.rf-actions { display: flex; gap: 10px; justify-content: center; padding-top: 6px; }
.btn.ans { padding: 7px 18px; font-weight: 500; }
.btn.ans kbd, .btn.primary kbd { font-family: inherit; font-size: 10.5px; opacity: .55; }
.ans.again { border-color: rgba(220, 38, 38, 0.4); color: var(--red); }
.ans.again:hover { background: rgba(220, 38, 38, 0.08); }
.ans.fuzzy { border-color: rgba(217, 119, 6, 0.4); color: var(--amber); }
.ans.fuzzy:hover { background: rgba(217, 119, 6, 0.08); }
.ans.know { border-color: rgba(48, 164, 108, 0.4); color: var(--green); }
.ans.know:hover { background: rgba(48, 164, 108, 0.08); }
.rf-flash { text-align: center; font-size: 11.5px; padding-top: 8px; }
</style>
