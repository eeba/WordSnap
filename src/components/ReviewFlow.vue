<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, errMsg, type Word } from "../ipc";
import { store, toast, refreshDue } from "../store";
import { speak } from "../theme";

let unlistenOpen: UnlistenFn | undefined;
let unlistenAdded: UnlistenFn | undefined;

const queue = ref<Word[]>([]);
const idx = ref(0);
const revealed = ref(false);
const done = ref(false); // 本次全部到期词已复习完
const batchDone = ref(false); // 一批完成、仍有剩余
const dueLeft = ref(0);
const loading = ref(true);
const busy = ref(false); // 评分请求进行中，防止重复提交
const flash = ref(""); // 上次评分反馈

// 本次复习会话（跨批次累计）
interface ReviewResult {
  word: string;
  q: number; // 0 不认识 / 1 模糊 / 2 认识
}
const results = ref<ReviewResult[]>([]);
const sessionStart = ref<number | null>(null);
const doneAt = ref<number | null>(null);
const todayStats = ref<{ count: number; correct: number } | null>(null);

const current = computed(() => queue.value[idx.value] ?? null);
const progress = computed(() =>
  queue.value.length ? Math.round((idx.value / queue.value.length) * 100) : 0,
);

const showSummary = computed(() => batchDone.value || done.value);
const totalCount = computed(() => results.value.length);
const knowCount = computed(() => results.value.filter((r) => r.q === 2).length);
const fuzzyCount = computed(() => results.value.filter((r) => r.q === 1).length);
const againCount = computed(() => results.value.filter((r) => r.q === 0).length);
const accuracy = computed(() =>
  totalCount.value ? Math.round((knowCount.value / totalCount.value) * 100) : 0,
);
const elapsedText = computed(() => {
  if (!sessionStart.value) return "不到 1 分钟";
  const end = doneAt.value ?? Date.now();
  const s = Math.max(1, Math.round((end - sessionStart.value) / 1000));
  if (s < 60) return `不到 1 分钟`;
  const m = Math.round(s / 60);
  return m >= 60 ? `${Math.floor(m / 60)} 小时 ${m % 60} 分钟` : `${m} 分钟`;
});
const resultsReversed = computed(() => [...results.value].reverse());
const isReviewWindow = getCurrentWindow().label === "review";

function resetSession() {
  results.value = [];
  sessionStart.value = null;
  doneAt.value = null;
  batchDone.value = false;
  dueLeft.value = 0;
  flash.value = "";
}

async function load() {
  loading.value = true;
  try {
    const batch = store.settings?.reviewBatchSize ?? 5;
    queue.value = await api.dueWords(batch);
    idx.value = 0;
    revealed.value = false;
    batchDone.value = false;
    flash.value = "";
    done.value = queue.value.length === 0;
    if (done.value) doneAt.value = Date.now();
  } catch (e) {
    toast(errMsg(e));
    done.value = true;
  } finally {
    loading.value = false;
  }
}

async function loadToday() {
  try {
    const r = await api.reviewSummary();
    todayStats.value = { count: r.todayCount, correct: r.todayCorrect };
  } catch {
    todayStats.value = null;
  }
}

/** 完成一批后继续下一批；本次会话数据继续累计。 */
async function continueSession() {
  if (!batchDone.value) return;
  await load();
  if (done.value && results.value.length) {
    // 剩余词在拉取前已被别的入口处理掉：直接展示总结
    await loadToday();
  }
}

/** 重新开始一次全新会话（清空本次统计）。 */
async function restart() {
  resetSession();
  await load();
}

onMounted(async () => {
  await load();
  // 提醒弹窗点「开始复习」→ 视为一次新会话
  unlistenOpen = await listen("review-open", async () => {
    resetSession();
    await load();
  });
  // 新收录的词：空闲（本轮完成/无到期）时刷新队列，进行中的复习不打断
  unlistenAdded = await listen("word-added", () => {
    if (done.value || batchDone.value) load();
  });
});
onBeforeUnmount(() => {
  unlistenOpen?.();
  unlistenAdded?.();
});

async function answer(q: number) {
  if (!current.value || busy.value) return;
  busy.value = true;
  try {
    await api.answerWord(current.value.id, q);
    if (sessionStart.value == null) sessionStart.value = Date.now();
    results.value.push({ word: current.value.word, q });
    flash.value = q === 0 ? "5 分钟后再见" : q === 1 ? "10 分钟后强化" : intervalHint(q);
    revealed.value = false;
    if (idx.value + 1 >= queue.value.length) {
      // 一批完成，看看还有没有到期的
      const more = await api.dueWords(1);
      if (more.length > 0) {
        const r = await api.reviewSummary();
        dueLeft.value = r.dueLeft;
        batchDone.value = true;
        await loadToday();
      } else {
        doneAt.value = Date.now();
        done.value = true;
        await loadToday();
      }
    }
    idx.value++;
    refreshDue();
  } catch (e) {
    toast(errMsg(e));
  } finally {
    busy.value = false;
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

function closeWindow() {
  getCurrentWindow().close();
}

/** 总结页主操作：继续 / 关闭窗口 / 再查一次。 */
function primaryAction() {
  if (batchDone.value) return continueSession();
  if (isReviewWindow) return closeWindow();
  return restart();
}

const key = (e: KeyboardEvent) => {
  if (loading.value) return;
  if (showSummary.value) {
    if (e.code === "Space" || e.code === "Enter") {
      e.preventDefault();
      primaryAction();
    }
    return;
  }
  if (!current.value) return;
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

    <!-- 本次复习总结 / 一批完成 -->
    <div v-else-if="showSummary" class="rf-sum">
      <template v-if="totalCount > 0">
        <div class="sum-hero">
          <div class="sum-badge">
            <svg viewBox="0 0 24 24" width="30" height="30" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
              <path d="m5 12.5 4.2 4.2L19 7.6" />
            </svg>
          </div>
          <div class="sum-title">{{ batchDone ? "本批完成" : "本次复习完成" }}</div>
          <div class="sum-sub">
            {{ batchDone ? `还剩 ${dueLeft} 个到期单词` : `共复习 ${totalCount} 个单词 · 用时 ${elapsedText}` }}
          </div>
        </div>

        <div class="sum-stats">
          <div class="stat">
            <div class="v">{{ totalCount }}</div>
            <div class="k">复习</div>
          </div>
          <div class="stat good">
            <div class="v">{{ knowCount }}</div>
            <div class="k">认识</div>
          </div>
          <div class="stat mid">
            <div class="v">{{ fuzzyCount }}</div>
            <div class="k">模糊</div>
          </div>
          <div class="stat bad">
            <div class="v">{{ againCount }}</div>
            <div class="k">不认识</div>
          </div>
        </div>

        <div class="sum-acc">
          <div class="sum-acc-head">
            <span class="faint">正确率</span>
            <span class="spacer" />
            <b class="mono-num">{{ accuracy }}%</b>
          </div>
          <div class="sum-acc-track">
            <div class="sum-acc-fill" :style="{ width: accuracy + '%' }" />
          </div>
          <div v-if="todayStats" class="faint sum-today">
            今日累计复习 {{ todayStats.count }} 个 · 正确 {{ todayStats.correct }} 个
          </div>
        </div>

        <div class="sum-list">
          <div class="sum-list-head faint">本次单词</div>
          <div v-for="(r, i) in resultsReversed" :key="i" class="sum-row">
            <span class="sum-w">{{ r.word }}</span>
            <span class="spacer" />
            <span class="sum-pill" :class="['again', 'fuzzy', 'know'][r.q]">
              {{ ["不认识", "模糊", "认识"][r.q] }}
            </span>
          </div>
        </div>

        <div class="sum-actions">
          <button v-if="batchDone" class="btn primary" @click="continueSession">
            继续复习 · 还剩 {{ dueLeft }} 个
            <kbd style="opacity: .7">回车</kbd>
          </button>
          <template v-else>
            <button v-if="isReviewWindow" class="btn primary" @click="closeWindow">完成</button>
            <button class="btn" :class="{ primary: !isReviewWindow }" @click="restart">再查一次</button>
          </template>
        </div>
      </template>

      <!-- 没有可复习的词：空状态 -->
      <div v-else class="rf-empty">
        <div class="sum-badge" style="margin-bottom: 12px">
          <svg viewBox="0 0 24 24" width="30" height="30" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20V3H6.5A2.5 2.5 0 0 0 4 5.5v14z"/><path d="M4 19.5A2.5 2.5 0 0 0 6.5 22H20v-5"/></svg>
        </div>
        <div class="sum-title">当前没有到期单词</div>
        <div class="sub faint" style="margin-top: 4px; font-size: 12.5px">保持节奏，到时间我会提醒你</div>
        <button class="btn" style="margin-top: 16px" @click="restart">再查一次</button>
      </div>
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
          <button class="btn ghost speak-ic" @click.stop="speak(current.word)" title="朗读">
            <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M11 5 6 9H2v6h4l5 4V5Z"/><path d="M15.5 8.5a5 5 0 0 1 0 7"/></svg>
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
              <button class="btn ghost speak-ic" @click.stop="speak(current.exampleEn)" title="朗读">
                <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M11 5 6 9H2v6h4l5 4V5Z"/><path d="M15.5 8.5a5 5 0 0 1 0 7"/></svg>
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

    <!-- 兜底：任何中间态都不留空白窗口 -->
    <div v-else class="rf-empty faint">正在准备下一批…</div>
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

/* —— 本次复习总结 —— */
.rf-sum {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 14px;
  padding: 6px 2px 4px;
}
.sum-hero { display: flex; flex-direction: column; align-items: center; gap: 6px; padding: 10px 0 2px; }
.sum-badge {
  width: 56px; height: 56px; border-radius: 50%;
  display: grid; place-items: center;
  color: var(--accent); background: var(--accent-soft);
  margin-bottom: 4px;
}
.sum-title { font-size: 18px; font-weight: 700; letter-spacing: -0.01em; }
.sum-sub { font-size: 12.5px; color: var(--fg-2); }
.sum-stats { display: grid; grid-template-columns: repeat(4, 1fr); gap: 10px; }
.stat {
  background: var(--bg); border: 1px solid var(--line); border-radius: 10px;
  padding: 12px 6px 10px; text-align: center;
}
.stat .v { font-size: 22px; font-weight: 700; font-variant-numeric: tabular-nums; line-height: 1.2; }
.stat .k { font-size: 11.5px; color: var(--fg-2); margin-top: 2px; }
.stat.good .v { color: var(--green); }
.stat.mid .v { color: var(--amber); }
.stat.bad .v { color: var(--red); }
.sum-acc { display: flex; flex-direction: column; gap: 6px; }
.sum-acc-head { display: flex; align-items: baseline; font-size: 12px; }
.sum-acc-head b { font-size: 13px; }
.sum-acc-track { height: 6px; border-radius: 3px; background: var(--bg-sunken); overflow: hidden; }
.sum-acc-fill {
  height: 100%; border-radius: 3px;
  background: linear-gradient(90deg, var(--accent), var(--green));
  transition: width 0.4s ease;
}
.sum-today { font-size: 11.5px; }
.sum-list {
  background: var(--bg); border: 1px solid var(--line); border-radius: 10px;
  padding: 4px 12px; max-height: 190px; overflow-y: auto;
}
.sum-list-head { font-size: 11px; padding: 7px 0 3px; position: sticky; top: 0; background: var(--bg); }
.sum-row { display: flex; align-items: center; gap: 8px; padding: 7px 0; border-top: 1px solid var(--line); font-size: 13px; }
.sum-row:first-of-type { border-top: none; }
.sum-w { font-weight: 550; letter-spacing: -0.01em; }
.sum-pill {
  font-size: 10.5px; padding: 1px 8px; border-radius: 9px; font-weight: 500;
}
.sum-pill.know { color: var(--green); background: rgba(48, 164, 108, 0.12); }
.sum-pill.fuzzy { color: var(--amber); background: rgba(217, 119, 6, 0.12); }
.sum-pill.again { color: var(--red); background: rgba(220, 38, 38, 0.1); }
.sum-actions { display: flex; gap: 10px; justify-content: center; padding-top: 2px; }
.sum-actions .btn { padding: 7px 18px; }
</style>
