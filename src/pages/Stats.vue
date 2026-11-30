<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { api, type DayPoint, type HomeStats } from "../ipc";
import { errMsg } from "../ipc";
import { toast } from "../store";

const trend = ref<DayPoint[]>([]);
const streak = ref(0);
const totals = ref<HomeStats | null>(null);
const days = ref(30);
const loading = ref(true);
let unlisten: UnlistenFn | undefined;

onMounted(async () => {
  await load();
  // 取词卡片收录后刷新统计
  unlisten = await listen("word-added", load);
});
onBeforeUnmount(() => unlisten?.());

async function load() {
  loading.value = true;
  try {
    const r = await api.learningStats(days.value);
    trend.value = r.trend;
    streak.value = r.streak;
    totals.value = r.totals;
  } catch (e) {
    toast(errMsg(e));
  } finally {
    loading.value = false;
  }
}

function setDays(n: number) {
  days.value = n;
  load();
}

const maxVal = () =>
  Math.max(1, ...trend.value.map((d) => Math.max(d.added, d.reviewed)));

const totalReviewed = () => trend.value.reduce((s, d) => s + d.reviewed, 0);
const totalCorrect = () => trend.value.reduce((s, d) => s + d.correct, 0);
const accuracy = () => {
  const r = totalReviewed();
  return r ? Math.round((totalCorrect() / r) * 100) : 0;
};

function bar(day: DayPoint, kind: "added" | "reviewed") {
  return `${Math.max(2, (day[kind] / maxVal()) * 100)}%`;
}
</script>

<template>
  <div class="page">
    <div class="topbar" style="padding:0;margin-bottom:14px">
      <div class="title" style="font-size:21px;font-weight:700;letter-spacing:-.02em">统计</div>
      <div class="spacer" />
      <div class="seg">
        <button :class="{ on: days === 7 }" @click="setDays(7)">7 天</button>
        <button :class="{ on: days === 30 }" @click="setDays(30)">30 天</button>
        <button :class="{ on: days === 90 }" @click="setDays(90)">90 天</button>
      </div>
    </div>

    <div v-if="totals" class="stat-grid" style="margin-bottom:24px">
      <div class="stat"><div class="num" style="color:var(--accent)">{{ streak }}</div><div class="lbl">连续学习天数</div></div>
      <div class="stat"><div class="num">{{ accuracy() }}%</div><div class="lbl">近期复习正确率</div></div>
      <div class="stat"><div class="num">{{ totalReviewed() }}</div><div class="lbl">区间复习次数</div></div>
      <div class="stat"><div class="num">{{ totals.total }}</div><div class="lbl">词库总量</div></div>
    </div>

    <div style="font-size:15px;font-weight:600;margin-bottom:12px">每日趋势</div>
    <div v-if="!loading && !trend.length" class="faint" style="padding:30px;text-align:center">暂无数据</div>
    <div v-else class="chart-wrap">
      <div class="chart">
        <div v-for="d in trend" :key="d.day" class="col" :title="`${d.day}\n收录 ${d.added} · 复习 ${d.reviewed} · 认识 ${d.correct}`">
          <div class="bars">
            <div class="bar added" :style="{ height: bar(d, 'added') }" />
            <div class="bar reviewed" :style="{ height: bar(d, 'reviewed') }" />
          </div>
        </div>
      </div>
      <div class="row faint" style="justify-content:space-between;font-size:11px;margin-top:6px">
        <span>{{ trend[0]?.day }}</span>
        <span class="row" style="gap:14px">
          <span class="row" style="gap:5px"><i class="dot" style="background:var(--accent)"></i>收录</span>
          <span class="row" style="gap:5px"><i class="dot" style="background:var(--green)"></i>复习</span>
        </span>
        <span>{{ trend[trend.length - 1]?.day }}</span>
      </div>
    </div>
  </div>
</template>

<style scoped>
.chart-wrap { padding: 4px 0; }
.chart {
  display: flex;
  align-items: flex-end;
  gap: 3px;
  height: 200px;
  border-bottom: 1px solid var(--line-strong);
  padding: 0 2px;
}
.col { flex: 1; display: flex; flex-direction: column; justify-content: flex-end; height: 100%; min-width: 0; }
.bars { display: flex; gap: 1.5px; align-items: flex-end; height: 100%; }
.bar { flex: 1; border-radius: 2px 2px 0 0; min-width: 2px; transition: height 0.3s ease; }
.bar.added { background: var(--accent); opacity: 0.85; }
.bar.reviewed { background: var(--green); opacity: 0.85; }
.col:hover .bar { opacity: 1; }
.dot { width: 8px; height: 8px; border-radius: 50%; display: inline-block; }
</style>
