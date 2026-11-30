<script setup lang="ts">
import { onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { message, open, save } from "@tauri-apps/plugin-dialog";
import { api, errMsg, type Word, type WordSource } from "../ipc";
import { toast, refreshDue } from "../store";
import { speak } from "../theme";

const words = ref<Word[]>([]);
const total = ref(0);
const loading = ref(false);
const search = ref("");
const status = ref<number | null>(null);
const sort = ref<"created" | "due" | "reviewed" | "word">("created");
const desc = ref(true);
const selected = ref<Set<number>>(new Set());

// 详情
const detail = ref<Word | null>(null);
const sources = ref<WordSource[]>([]);
const editForm = reactive<Record<string, string>>({});
const editing = ref(false);

// 手动添加
const addOpen = ref(false);
const addWord = ref("");
const addTrans = ref("");

const PAGE = 200;

async function load() {
  loading.value = true;
  try {
    const r = await api.listWords({
      search: search.value || null,
      status: status.value,
      sort: sort.value,
      desc: desc.value,
      offset: 0,
      limit: PAGE,
    });
    words.value = r.words;
    total.value = r.total;
    // 清理已不在列表中的选择
    const ids = new Set(r.words.map((w) => w.id));
    selected.value = new Set([...selected.value].filter((i) => ids.has(i)));
  } catch (e) {
    toast(errMsg(e));
  } finally {
    loading.value = false;
  }
}

let debounce = 0;
watch(search, () => {
  clearTimeout(debounce);
  debounce = window.setTimeout(load, 250);
});
watch([status, sort, desc], load);
let unlisten: UnlistenFn | undefined;
onMounted(load);
// 取词卡片收录后刷新词库列表
onMounted(async () => {
  unlisten = await listen("word-added", load);
});
onBeforeUnmount(() => unlisten?.());

async function openDetail(w: Word) {
  detail.value = w;
  editing.value = false;
  try {
    const r = await api.getWord(w.id);
    detail.value = r.word;
    sources.value = r.sources;
    Object.assign(editForm, {
      phonetic: r.word.phonetic,
      translation: r.word.translation,
      definition: r.word.definition,
      pos: r.word.pos,
      exampleEn: r.word.exampleEn,
      exampleCn: r.word.exampleCn,
    });
  } catch (e) {
    toast(errMsg(e));
  }
}

async function saveEdit() {
  if (!detail.value) return;
  try {
    const w = await api.editWord(detail.value.id, { ...editForm });
    detail.value = w;
    Object.assign(editForm, {
      phonetic: w.phonetic, translation: w.translation, definition: w.definition,
      pos: w.pos, exampleEn: w.exampleEn, exampleCn: w.exampleCn,
    });
    editing.value = false;
    toast("已保存");
    load();
  } catch (e) {
    toast(errMsg(e));
  }
}

function toggle(id: number, ev: MouseEvent) {
  if ((ev.target as HTMLElement).closest(".btn")) return;
  const s = new Set(selected.value);
  s.has(id) ? s.delete(id) : s.add(id);
  selected.value = s;
}

function toggleAll() {
  selected.value =
    selected.value.size === words.value.length
      ? new Set()
      : new Set(words.value.map((w) => w.id));
}

async function bulkStatus(st: number) {
  const ids = [...selected.value];
  if (!ids.length) return;
  await api.setStatusMany(ids, st);
  toast(`已更新 ${ids.length} 个单词`);
  selected.value = new Set();
  load();
  refreshDue();
}

async function bulkDelete() {
  const ids = [...selected.value];
  if (!ids.length) return;
  if ((await message(`确定删除 ${ids.length} 个单词？此操作不可撤销。`, { title: "删除单词", kind: "warning", buttons: "OkCancel" })) !== "Ok") return;
  await api.deleteWords(ids);
  toast(`已删除 ${ids.length} 个单词`);
  selected.value = new Set();
  detail.value && ids.includes(detail.value.id) && (detail.value = null);
  load();
  refreshDue();
}

async function delOne(w: Word) {
  if ((await message(`删除「${w.word}」？`, { title: "删除单词", kind: "warning", buttons: "OkCancel" })) !== "Ok") return;
  await api.deleteWords([w.id]);
  detail.value = null;
  toast("已删除");
  load();
  refreshDue();
}

async function manualAdd() {
  if (!addWord.value.trim()) return;
  try {
    const r = await api.manualAdd(addWord.value.trim(), addTrans.value.trim());
    toast(r.fresh ? "已添加" : "该词已存在，出现次数 +1");
    addOpen.value = false;
    addWord.value = "";
    addTrans.value = "";
    load();
    refreshDue();
  } catch (e) {
    toast(errMsg(e));
  }
}

async function doExport() {
  const path = await save({
    defaultPath: `wordsnap-${new Date().toISOString().slice(0, 10)}.csv`,
    filters: [{ name: "CSV", extensions: ["csv"] }],
  });
  if (!path) return;
  const content = await api.exportCsv();
  try {
    await api.writeTextFile(path, content);
    toast("已导出");
  } catch (e) {
    toast(errMsg(e));
  }
}

async function doImport() {
  const path = await open({
    multiple: false,
    filters: [{ name: "CSV", extensions: ["csv", "txt"] }],
  });
  if (!path) return;
  try {
    const content = await api.readTextFile(path);
    const r = await api.importCsv(content);
    toast(`导入 ${r.imported} 个，跳过 ${r.skipped} 个`);
    load();
    refreshDue();
  } catch (e) {
    toast(errMsg(e));
  }
}

function fmtDue(ts: number): string {
  const d = ts - Date.now() / 1000;
  if (d <= 0) return "现在";
  if (d < 3600) return `${Math.round(d / 60)} 分后`;
  if (d < 86400) return `${Math.round(d / 3600)} 小时后`;
  return `${Math.round(d / 86400)} 天后`;
}

function firstTrans(t: string) {
  return t.split("\n").filter(Boolean).slice(0, 2).join("；");
}

function imgSrc(p: string) {
  if (!p) return "";
  return p.startsWith("http") ? p : convert(p);
}
import { convertFileSrc } from "@tauri-apps/api/core";
const convert = convertFileSrc;
</script>

<template>
  <div class="page">
    <div class="topbar" style="padding:0;margin-bottom:14px">
      <div class="title" style="font-size:21px;font-weight:700;letter-spacing:-.02em">
        单词库 <span class="faint mono-num" style="font-size:14px;font-weight:500">{{ total }}</span>
      </div>
      <div class="spacer" />
      <button class="btn ghost sm" @click="doImport">导入 CSV</button>
      <button class="btn ghost sm" @click="doExport">导出 CSV</button>
      <button class="btn primary sm" @click="addOpen = true">+ 手动添加</button>
    </div>

    <div class="row" style="margin-bottom:10px">
      <input v-model="search" placeholder="搜索单词或释义…" style="width:220px" />
      <div class="seg">
        <button :class="{ on: status === null }" @click="status = null">全部</button>
        <button :class="{ on: status === 0 }" @click="status = 0">待学习</button>
        <button :class="{ on: status === 1 }" @click="status = 1">学习中</button>
        <button :class="{ on: status === 2 }" @click="status = 2">已掌握</button>
      </div>
      <div class="spacer" />
      <select v-model="sort" style="width:auto">
        <option value="created">按添加时间</option>
        <option value="due">按复习到期</option>
        <option value="reviewed">按最近复习</option>
        <option value="word">按字母</option>
      </select>
      <button class="btn ghost sm" @click="desc = !desc" :title="desc ? '降序' : '升序'">
        {{ desc ? "↓" : "↑" }}
      </button>
    </div>

    <!-- 批量操作条 -->
    <div v-if="selected.size" class="row" style="background:var(--accent-soft);padding:7px 12px;border-radius:8px;margin-bottom:8px">
      <span style="font-weight:500">已选 {{ selected.size }} 项</span>
      <div class="spacer" />
      <button class="btn sm" @click="bulkStatus(0)">标记待学习</button>
      <button class="btn sm" @click="bulkStatus(1)">标记学习中</button>
      <button class="btn sm" @click="bulkStatus(2)">标记已掌握</button>
      <button class="btn sm danger" @click="bulkDelete">删除</button>
      <button class="btn ghost sm" @click="selected = new Set()">取消</button>
    </div>

    <div class="row faint" style="padding:4px 20px 4px 2px;font-size:11.5px;border-bottom:1px solid var(--line)">
      <input type="checkbox" style="width:14px;accent-color:var(--accent)"
             :checked="words.length > 0 && selected.size === words.length" @change="toggleAll" />
      全选
    </div>

    <div v-if="loading && !words.length" class="faint" style="padding:40px;text-align:center">加载中…</div>
    <div v-else-if="!words.length" class="faint" style="padding:40px;text-align:center">没有匹配的单词</div>

    <div v-for="w in words" :key="w.id" class="list-row"
         :class="{ selected: selected.has(w.id), active: detail?.id === w.id }"
         @click="toggle(w.id, $event)" @dblclick="openDetail(w)">
      <input type="checkbox" style="width:14px;accent-color:var(--accent)" :checked="selected.has(w.id)"
             @click.stop="toggle(w.id, $event)" />
      <div class="word-main" style="flex:1" @dblclick.stop="openDetail(w)">
        <div class="w">{{ w.word }}
          <span class="faint" style="font-weight:400;font-size:12px">{{ w.phonetic }}</span>
          <button class="btn ghost speak-ic" @click.stop="speak(w.word)" title="朗读"><svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M11 5 6 9H2v6h4l5 4V5Z"/><path d="M15.5 8.5a5 5 0 0 1 0 7"/></svg></button>
        </div>
        <div class="t">{{ firstTrans(w.translation) }}</div>
      </div>
      <span v-if="w.occurrenceCount > 1" class="faint mono-num" style="font-size:11.5px"
            :title="`出现 ${w.occurrenceCount} 次，来源 ${w.sourceCount} 处`">×{{ w.occurrenceCount }}</span>
      <span class="badge" :class="'s' + w.status">{{ ["待学习", "学习中", "已掌握"][w.status] }}</span>
      <span v-if="w.status < 2" class="faint mono-num" style="font-size:11.5px;width:64px;text-align:right">{{ fmtDue(w.dueAt) }}</span>
      <button class="btn ghost sm" @click.stop="openDetail(w)">详情</button>
    </div>

    <!-- 详情弹层 -->
    <div v-if="detail" class="overlay-mask" @click.self="detail = null">
      <div class="dialog" style="width:520px">
        <div class="row" style="margin-bottom:10px">
          <div style="font-size:22px;font-weight:700;letter-spacing:-.02em">{{ detail.word }}</div>
          <span class="faint" style="font-size:14px">{{ detail.phonetic }}</span>
          <button class="btn ghost speak-ic" @click="speak(detail.word)" title="朗读"><svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M11 5 6 9H2v6h4l5 4V5Z"/><path d="M15.5 8.5a5 5 0 0 1 0 7"/></svg></button>
          <div class="spacer" />
          <span class="badge" :class="'s' + detail.status">{{ ["待学习", "学习中", "已掌握"][detail.status] }}</span>
          <button class="btn sm" @click="editing = !editing">{{ editing ? "取消" : "编辑" }}</button>
          <button class="btn ghost sm" @click="detail = null">关闭</button>
        </div>
        <div class="row faint" style="font-size:11.5px;margin-bottom:12px">
          <span>出现 {{ detail.occurrenceCount }} 次</span><span>·</span>
          <span>复习 {{ detail.reps }} 次</span><span>·</span>
          <span>遗忘 {{ detail.lapses }} 次</span><span>·</span>
          <span>下次复习 {{ fmtDue(detail.dueAt) }}</span>
        </div>

        <template v-if="!editing">
          <div class="field"><label>释义</label>
            <div style="white-space:pre-wrap;user-select:text">{{ detail.translation || "—" }}</div></div>
          <div class="field" v-if="detail.definition"><label>英文释义</label>
            <div style="white-space:pre-wrap;user-select:text" class="sub">{{ detail.definition }}</div></div>
          <div class="field" v-if="detail.exampleEn"><label>例句</label>
            <div style="user-select:text">{{ detail.exampleEn }}
              <button class="btn ghost speak-ic" @click="speak(detail.exampleEn)" title="朗读"><svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M11 5 6 9H2v6h4l5 4V5Z"/><path d="M15.5 8.5a5 5 0 0 1 0 7"/></svg></button></div>
            <div class="sub" style="font-size:12px;user-select:text">{{ detail.exampleCn }}</div></div>
        </template>
        <template v-else>
          <div class="field"><label>音标</label><input v-model="editForm.phonetic" /></div>
          <div class="field"><label>中文释义（每行一条）</label>
            <textarea v-model="editForm.translation" rows="3"></textarea></div>
          <div class="field"><label>英文释义</label><textarea v-model="editForm.definition" rows="2"></textarea></div>
          <div class="field"><label>词性</label><input v-model="editForm.pos" /></div>
          <div class="field"><label>英文例句</label><input v-model="editForm.exampleEn" /></div>
          <div class="field"><label>中文例句</label><input v-model="editForm.exampleCn" /></div>
          <div class="field"><label>状态</label>
            <select v-model.number="editForm.status" style="width:auto">
              <option :value="0">待学习</option><option :value="1">学习中</option><option :value="2">已掌握</option>
            </select></div>
          <div class="row"><div class="spacer" /><button class="btn primary" @click="saveEdit">保存</button></div>
        </template>

        <template v-if="sources.length">
          <div class="divider" />
          <div class="faint" style="font-size:12px;margin-bottom:8px">来源截图（{{ sources.length }}）</div>
          <div style="display:flex;gap:8px;flex-wrap:wrap;max-height:180px;overflow-y:auto">
            <img v-for="(s, i) in sources.filter(s => s.screenshot)" :key="i" :src="imgSrc(s.screenshot)"
                 style="max-height:86px;max-width:150px;border-radius:6px;border:1px solid var(--line);object-fit:cover;object-position:top left" />
          </div>
          <div v-if="sources[0]?.context" class="sub" style="font-size:12px;margin-top:8px;user-select:text;max-height:60px;overflow-y:auto;white-space:pre-wrap">
            {{ sources[0].context }}
          </div>
        </template>

        <div class="divider" />
        <div class="row">
          <button class="btn sm danger" @click="delOne(detail)">删除该词</button>
          <div class="spacer" />
        </div>
      </div>
    </div>

    <!-- 手动添加弹层 -->
    <div v-if="addOpen" class="overlay-mask" @click.self="addOpen = false">
      <div class="dialog">
        <h3>手动添加单词</h3>
        <div class="field"><label>英文单词</label>
          <input v-model="addWord" placeholder="如：serendipity" autofocus @keyup.enter="manualAdd" /></div>
        <div class="field"><label>中文释义（可选，词典查到时自动填充）</label>
          <input v-model="addTrans" placeholder="如：机缘巧合" @keyup.enter="manualAdd" /></div>
        <div class="row"><div class="spacer" />
          <button class="btn" @click="addOpen = false">取消</button>
          <button class="btn primary" @click="manualAdd">添加</button></div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.list-row.active { background: var(--bg-sunken); }
.list-row { cursor: pointer; }
</style>
