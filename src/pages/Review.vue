<script setup lang="ts">
import ReviewFlow from "../components/ReviewFlow.vue";
</script>

<template>
  <div class="page" style="padding:26px 34px 20px;display:flex;flex-direction:column">
    <div class="topbar" style="padding:0;margin-bottom:14px">
      <div class="title" style="font-size:21px;font-weight:700;letter-spacing:-.02em">复习</div>
      <div class="spacer" />
      <span class="faint" style="font-size:12px;-webkit-app-region:no-drag">
        空格显示释义 · 1 / 2 / 3 评分
      </span>
    </div>
    <div class="review-host" style="flex:1;min-height:0;display:flex">
      <ReviewFlow />
    </div>
  </div>
</template>

<style scoped>
/* 页面已有 26/34 缩进，去掉 ReviewFlow 自带 padding 避免双重缩进
   （独立复习窗口没有 .page，保留其自身内边距） */
.review-host :deep(.rf) {
  padding: 0;
}
</style>
