import { createRouter, createWebHashHistory } from "vue-router";

const routes = [
  { path: "/", component: () => import("./pages/Home.vue") },
  { path: "/words", component: () => import("./pages/Words.vue") },
  { path: "/review", component: () => import("./pages/Review.vue") },
  { path: "/stats", component: () => import("./pages/Stats.vue") },
  { path: "/settings", component: () => import("./pages/Settings.vue") },
];

export default createRouter({
  history: createWebHashHistory(),
  routes,
});
