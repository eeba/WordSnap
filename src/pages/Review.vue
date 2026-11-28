<script setup lang="ts">
import ReviewFlow from "../components/ReviewFlow.vue";
</script>

<template>
  <div class="page" style="padding:0;display:flex;flex-direction:column">
    <div class="topbar" style="padding:0">
      <div class="title" style="font-size:21px;font-weight:700;letter-spacing:-.02em">复习</div>
      <div class="spacer" />
      <span class="faint" style="font-size:12px;-webkit-app-region:no-drag">
        独立复习窗口：菜单或提醒弹窗中打开
      </span>
    </div>
    <div style="flex:1;min-height:0;display:flex">
      <div style="flex:1;min-height:0;display:flex">
        <ReviewFlow />
      </div>
    </div>
  </div>
</template>
