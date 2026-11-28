// 独立复习窗口入口：复用主窗口的 ReviewFlow 组件。
import { createApp } from "vue";
import ReviewFlow from "./components/ReviewFlow.vue";
import { initTheme } from "./theme";
import { refreshSettings } from "./store";
import "./styles.css";

initTheme();
const app = createApp(ReviewFlow);
app.mount("#review");
// ReviewFlow 按 batch 大小取队列，先加载设置
refreshSettings().catch(() => undefined);
