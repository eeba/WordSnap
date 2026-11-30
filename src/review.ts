// 独立复习窗口入口：复用主窗口的 ReviewFlow 组件。
import { createApp } from "vue";
import ReviewFlow from "./components/ReviewFlow.vue";
import { initTheme } from "./theme";
import { refreshSettings } from "./store";
import { enableWindowDragTopStrip } from "./drag";
import "./styles.css";

initTheme();
const app = createApp(ReviewFlow);
app.mount("#review");
// 顶部安全区（红绿灯下方的空白条）可拖动复习窗口
enableWindowDragTopStrip(38);
// ReviewFlow 按 batch 大小取队列，先加载设置
refreshSettings().catch(() => undefined);
