<script lang="ts" setup>
withDefaults(defineProps<{
  size?: number
  label?: string
}>(), {
  size: 16,
  label: 'Loading',
})
</script>

<template>
  <svg
    class="pixel-loader"
    :style="{ width: `${size}px`, height: `${size}px` }"
    viewBox="0 0 100 100"
    role="img"
    :aria-label="label"
  >
    <g fill="currentColor" aria-hidden="true">
      <rect x="20" y="20" width="16" height="16" rx="3"><animate attributeName="opacity" values="0;1;0" dur="1.5s" begin="0s" repeatCount="indefinite" /></rect>
      <rect x="42" y="20" width="16" height="16" rx="3"><animate attributeName="opacity" values="0;1;0" dur="1.5s" begin="0.2s" repeatCount="indefinite" /></rect>
      <rect x="64" y="20" width="16" height="16" rx="3"><animate attributeName="opacity" values="0;1;0" dur="1.5s" begin="0.4s" repeatCount="indefinite" /></rect>
      <rect x="20" y="42" width="16" height="16" rx="3"><animate attributeName="opacity" values="0;1;0" dur="1.5s" begin="0.1s" repeatCount="indefinite" /></rect>
      <rect x="42" y="42" width="16" height="16" rx="3"><animate attributeName="opacity" values="0;1;0" dur="1.5s" begin="0.3s" repeatCount="indefinite" /></rect>
      <rect x="64" y="42" width="16" height="16" rx="3"><animate attributeName="opacity" values="0;1;0" dur="1.5s" begin="0.5s" repeatCount="indefinite" /></rect>
      <rect x="20" y="64" width="16" height="16" rx="3"><animate attributeName="opacity" values="0;1;0" dur="1.5s" begin="0.2s" repeatCount="indefinite" /></rect>
      <rect x="42" y="64" width="16" height="16" rx="3"><animate attributeName="opacity" values="0;1;0" dur="1.5s" begin="0.4s" repeatCount="indefinite" /></rect>
      <rect x="64" y="64" width="16" height="16" rx="3"><animate attributeName="opacity" values="0;1;0" dur="1.5s" begin="0.6s" repeatCount="indefinite" /></rect>
    </g>
  </svg>
</template>

<style scoped>
.pixel-loader {
  display: inline-block;
  flex: none;
  color: currentColor;
  vertical-align: middle;
}

@media (prefers-reduced-motion: reduce) {
  .pixel-loader rect {
    opacity: 0.7;
  }
}
</style>
