<script setup lang="ts">
import { useI18n } from 'vue-i18n'
const { t } = useI18n()
defineProps<{ enabled: boolean; disabled?: boolean; busy?: boolean; name: string }>()
defineEmits<{ toggle: [] }>()
</script>
<template>
  <button class="resource-toggle" type="button" role="switch" :aria-checked="enabled" :aria-busy="busy || undefined" :disabled="disabled" :aria-label="t(enabled ? 'resources.disableItem' : 'resources.enableItem', { name })" :title="t(enabled ? 'resources.disableItem' : 'resources.enableItem', { name })" @click="$emit('toggle')"><span /></button>
</template>
<style scoped>
.resource-toggle { width:34px; height:20px; flex:0 0 34px; border:1px solid var(--border-strong); border-radius:20px; background:var(--surface-wash); padding:2px; display:flex; align-items:center; transition:background .15s; }
.resource-toggle span { display:block; width:14px; height:14px; border-radius:50%; background:var(--text-secondary); transition:transform .15s; }
.resource-toggle[aria-checked=true] { background:var(--success); border-color:var(--success); }.resource-toggle[aria-checked=true] span { background:var(--surface); transform:translateX(14px); }
.resource-toggle:focus-visible { outline:2px solid var(--accent); outline-offset:3px; }.resource-toggle:disabled { opacity:.5; cursor:wait; }
@media (prefers-reduced-motion:reduce) { .resource-toggle, .resource-toggle span { transition:none; } }
</style>
