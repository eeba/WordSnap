// 与 Rust 命令层的一一对应封装。camelCase 参数自动映射到 snake_case。
import { invoke } from "@tauri-apps/api/core";

export interface DictEntry {
  word: string;
  phonetic: string;
  translation: string;
  definition: string;
  pos: string;
  exampleEn: string;
  exampleCn: string;
  source: "local" | "online" | "cache" | "manual" | "none" | string;
}

export interface Word {
  id: number;
  word: string;
  lemma: string;
  phonetic: string;
  translation: string;
  definition: string;
  pos: string;
  exampleEn: string;
  exampleCn: string;
  status: number; // 0 待学习 1 学习中 2 已掌握
  sourceCount: number;
  occurrenceCount: number;
  ease: number;
  reps: number;
  lapses: number;
  intervalMin: number;
  dueAt: number;
  lastReviewAt: number | null;
  createdAt: number;
  lastSeenAt: number;
}

export interface Settings {
  shortcut: string;
  timedReviewEnabled: boolean;
  reminderIntervalMin: number;
  reviewBatchSize: number;
  activeStartHour: number;
  activeEndHour: number;
  dndStartMinute: number | null;
  dndEndMinute: number | null;
  autoOpenReview: boolean;
  skipFullscreen: boolean;
  autostart: boolean;
  speechVoice: string;
  speechRate: number;
  theme: "auto" | "light" | "dark";
  dictOnlineFallback: boolean;
  ocrWithChinese: boolean;
}

export interface HomeStats {
  total: number;
  todayAdded: number;
  todayReviewed: number;
  dueCount: number;
  mastered: number;
  learning: number;
  pendingNew: number;
}

export interface DayPoint {
  day: string;
  added: number;
  reviewed: number;
  correct: number;
}

export interface CardState {
  reps: number;
  lapses: number;
  ease: number;
  intervalMin: number;
}

export interface WordSource {
  screenshot: string;
  context: string;
  createdAt: number;
}

export interface OcrCandidate {
  raw: string;
  lemma: string;
  known: boolean;
  count: number;
}

export interface CardData {
  text: string;
  words: OcrCandidate[];
  screenshot: string;
  thumb: string;
}

export const api = {
  // 权限
  checkPermissions: () =>
    invoke<{ screenCapture: boolean; accessibility: boolean }>("check_permissions"),
  requestScreenCapture: () => invoke<void>("request_screen_capture"),
  requestAccessibility: () => invoke<void>("request_accessibility"),

  // 设置
  getSettings: () => invoke<Settings>("get_settings"),
  updateSettings: (patch: Partial<Settings>) => invoke<Settings>("update_settings", { patch }),

  // 截图
  startCapture: () => invoke<void>("start_capture"),
  overlayReady: (label: string) => invoke<void>("overlay_ready", { label }),
  overlayShot: () => invoke<string>("overlay_shot"),
  overlayInfo: () => invoke<{ di: number; w: number; h: number; scale: number }>("overlay_info"),
  captureCancel: () => invoke<void>("capture_cancel"),
  finishCapture: (rect: { x: number; y: number; w: number; h: number }) =>
    invoke<{ ok: boolean }>("finish_capture", { rect }),
  retryOcr: (screenshotPath: string) => invoke<CardData>("retry_ocr", { screenshotPath }),

  // 词典 / 卡片
  lookupWord: (word: string) => invoke<DictEntry>("lookup_word", { word }),
  saveWord: (args: {
    word: string;
    lemma: string;
    entry: DictEntry;
    screenshot: string;
    context: string;
  }) => invoke<{ id: number; fresh: boolean }>("save_word", args),
  batchSave: (args: {
    items: { word: string; lemma: string; entry?: DictEntry }[];
    screenshot: string;
    context: string;
  }) => invoke<{ ids: number[]; fresh: number }>("batch_save", args),
  updateDictEntry: (entry: DictEntry) => invoke<void>("update_dict_entry", { entry }),
  wordExists: (word: string) => invoke<Word | null>("word_exists", { word }),

  // 词库
  listWords: (params: {
    search?: string | null;
    status?: number | null;
    sort?: string | null;
    desc?: boolean | null;
    offset?: number | null;
    limit?: number | null;
  }) => invoke<{ words: Word[]; total: number }>("list_words", { params }),
  getWord: (id: number) => invoke<{ word: Word; sources: WordSource[] }>("get_word", { id }),
  editWord: (id: number, edit: Record<string, unknown>) => invoke<Word>("edit_word", { id, edit }),
  deleteWords: (ids: number[]) => invoke<number>("delete_words", { ids }),
  setStatusMany: (ids: number[], status: number) =>
    invoke<number>("set_status_many", { ids, status }),
  manualAdd: (word: string, translation: string) =>
    invoke<{ id: number; fresh: boolean }>("manual_add", { word, translation }),

  // CSV / 备份
  exportCsv: () => invoke<string>("export_csv"),
  importCsv: (content: string) =>
    invoke<{ imported: number; skipped: number }>("import_csv", { content }),
  writeTextFile: (path: string, content: string) =>
    invoke<void>("write_text_file", { path, content }),
  readTextFile: (path: string) => invoke<string>("read_text_file", { path }),
  backupDb: (dest: string) => invoke<void>("backup_db", { dest }),
  restoreDb: (srcPath: string) => invoke<void>("restore_db", { srcPath }),

  // 统计
  homeStats: () => invoke<{ stats: HomeStats; recent: Word[] }>("home_stats"),
  learningStats: (days: number) =>
    invoke<{ trend: DayPoint[]; streak: number; totals: HomeStats }>("learning_stats", { days }),

  // 复习
  dueWords: (limit: number) => invoke<Word[]>("due_words", { limit }),
  answerWord: (wordId: number, quality: number) =>
    invoke<CardState>("answer_word", { wordId, quality }),
  reviewSummary: () =>
    invoke<{ todayCount: number; todayCorrect: number; dueLeft: number }>("review_summary"),

  // 提醒
  reminderSnooze: () => invoke<void>("reminder_snooze"),
  reminderPauseToday: () => invoke<void>("reminder_pause_today"),
  reminderStartReview: () => invoke<void>("reminder_start_review"),
  popupReady: (label: string) => invoke<void>("popup_ready", { label }),

  // 窗口
  cardReady: () => invoke<void>("card_ready"),
  cardConsume: () => invoke<CardData | null>("card_consume"),
  closeWindow: () => invoke<void>("close_window"),
  mainReady: () => invoke<void>("main_ready"),
  showMain: () => invoke<void>("show_main"),

  // 调度器 / 杂项
  schedState: () => invoke<Record<string, number>>("sched_state"),
  schedTriggerNow: () => invoke<void>("sched_trigger_now"),
  getVersion: () => invoke<string>("get_version"),
  dataDir: () => invoke<string>("data_dir"),
};

export function errMsg(e: unknown): string {
  if (typeof e === "string") return e;
  if (e && typeof e === "object" && "message" in e) return String((e as { message: unknown }).message);
  return "操作失败";
}

export const STATUS_LABEL = ["待学习", "学习中", "已掌握"];
