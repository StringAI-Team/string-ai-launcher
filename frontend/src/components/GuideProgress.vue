<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { Check, CircleAlert, LoaderCircle } from 'lucide-vue-next'

const props = defineProps<{ step: number; activeStep?: number; busy: boolean; failed: boolean; completed: boolean; compact?: boolean }>()
const { t } = useI18n()
const names = ['login', 'client', 'key', 'start'] as const
const completedCount = computed(() => props.completed ? names.length : props.step)
const activeStep = computed(() => props.activeStep ?? (props.completed ? -1 : props.step))
function status(index: number) {
  if (props.completed || index < props.step) return 'complete'
  if (index > props.step) return 'pending'
  if (props.failed) return 'failed'
  return props.busy ? 'running' : 'current'
}
</script>

<template>
  <nav :class="{ compact }" :aria-label="t('experience.guide.progressLabel')">
    <ol class="steps">
      <li v-for="(name, index) in names" :key="name" :class="[{ [status(index)]: status(index) !== 'current', current: activeStep === index }]" :aria-current="activeStep === index ? 'step' : undefined" :data-status="status(index)">
        <span class="step-marker" aria-hidden="true">
          <Check v-if="status(index) === 'complete'" :size="16" />
          <CircleAlert v-else-if="status(index) === 'failed'" :size="16" />
          <LoaderCircle v-else-if="status(index) === 'running'" class="spinning" :size="16" />
          <span v-else>{{ index + 1 }}</span>
        </span>
        <span class="step-name">{{ t(`experience.guide.${name}`) }}</span>
        <span class="step-state">{{ t(`experience.guide.states.${status(index)}`) }}</span>
      </li>
    </ol>
    <p class="progress-summary" role="status">{{ t('experience.guide.progress', { count: completedCount, total: names.length }) }}</p>
  </nav>
</template>

<style scoped>
.steps { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); list-style: none; padding: 0; margin: 22px 0 10px; }
li { position: relative; display: grid; justify-items: center; align-content: start; gap: 5px; text-align: center; color: var(--text-secondary); min-width: 0; padding: 0 4px; }
li:not(:last-child)::after { content: ''; position: absolute; top: 15px; left: calc(50% + 19px); width: calc(100% - 38px); height: 2px; background: var(--border); }
.step-marker { width: 30px; height: 30px; display: grid; place-items: center; border: 1px solid var(--border); border-radius: 50%; font-size: 12px; font-weight: 650; }
.step-name { font-size: 12px; line-height: 1.4; overflow-wrap: anywhere; }
.step-state { font-size: 11px; line-height: 1.4; }
.current { color: var(--accent); }
.current .step-marker { border-color: var(--accent); background: var(--accent-softer); box-shadow: 0 0 0 3px var(--accent-soft); }
.complete { color: var(--success); }
.complete .step-marker { border-color: var(--success-border); background: var(--success-soft); }
.complete::after { background: var(--success) !important; }
.failed { color: var(--danger); }
.failed .step-marker { border-color: var(--danger); box-shadow: none; }
.progress-summary { margin: 10px 0 16px; text-align: center; color: var(--text-secondary); font-size: 12px; }
.spinning { animation: spin 1s linear infinite; }
.compact .steps { margin: 12px 0 8px; }
.compact .step-marker { width: 24px; height: 24px; }
.compact li:not(:last-child)::after { top: 12px; }
.compact .step-state { display: none; }
.compact .progress-summary { margin: 8px 0 12px; }
@keyframes spin { to { transform: rotate(360deg); } }
@media (prefers-reduced-motion: reduce) { .spinning { animation: none; } }
</style>
