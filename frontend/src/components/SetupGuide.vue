<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import { ArrowLeft, ArrowRight, CheckCircle2, LoaderCircle, MousePointerClick, X } from 'lucide-vue-next'
import GuideProgress from './GuideProgress.vue'
import OnboardingTour from './OnboardingTour.vue'

defineProps<{ step: number; page: number; busy: boolean; failed: boolean; completed: boolean; startStage?: 'test' | 'open'; description: string; targetSelector: string; fallbackSelector: string }>()
const emit = defineEmits<{ (e: 'close'): void; (e: 'back'): void; (e: 'next'): void; (e: 'resize', height: number): void; (e: 'keydown', event: KeyboardEvent): void }>()
const { t } = useI18n()
const pages = ['login', 'client', 'key', 'start'] as const
</script>

<template>
  <OnboardingTour :target-selector="targetSelector" :fallback-selector="fallbackSelector" :label="t('experience.guide.title')" @close="emit('close')" @resize="emit('resize', $event)" @keydown="emit('keydown', $event)" v-slot="{ focusTarget }">
    <header>
      <h2>{{ t('experience.guide.title') }}</h2>
      <button class="btn-ghost sm" type="button" :aria-label="t('common.close')" :title="t('common.close')" @click="emit('close'); focusTarget()"><X :size="16" /></button>
    </header>
    <GuideProgress compact :step="step" :active-step="page" :busy="busy" :failed="failed" :completed="completed" />
    <h3 class="guide-page-title">{{ t(page === 3 && step === 3 && !completed ? (startStage === 'open' ? 'experience.guide.launch' : 'experience.connection.title') : `experience.guide.${pages[page]}`) }}</h3>
    <p class="guide-cue" role="status">
      <CheckCircle2 v-if="completed && page === step" :size="16" />
      <LoaderCircle v-else-if="busy && page === step" :size="16" class="spinning" />
      <MousePointerClick v-else :size="16" />
      <span>{{ t(description) }}</span>
    </p>
    <footer>
      <span class="guide-page-count">{{ t('experience.guide.pageCount', { current: page + 1, total: pages.length }) }}</span>
      <button class="btn-ghost sm guide-back" type="button" :disabled="page === 0" @click="emit('back')"><ArrowLeft :size="14" />{{ t('experience.guide.back') }}</button>
      <button v-if="page < pages.length - 1" class="btn-primary sm guide-next" type="button" @click="emit('next')">{{ t('experience.guide.next') }}<ArrowRight :size="14" /></button>
      <button v-else class="btn-primary sm guide-finish" type="button" @click="emit('close'); focusTarget()">{{ t('experience.guide.endTutorial') }}</button>
    </footer>
  </OnboardingTour>
</template>

<style scoped>
header { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
h2 { margin: 0; font-size: 14px; }
.guide-page-title { margin: 0 0 10px; font-size: 14px; }
header button { display: grid; place-items: center; width: 30px; height: 30px; padding: 0; }
.guide-cue { display: flex; align-items: flex-start; gap: 8px; margin: 0; color: var(--accent); font-size: 13px; line-height: 1.6; overflow-wrap: anywhere; }
.guide-cue svg { flex-shrink: 0; margin-top: 2px; }
footer { display: flex; align-items: center; justify-content: flex-end; flex-wrap: wrap; gap: 8px; margin-top: 14px; }
footer button { display: inline-flex; align-items: center; gap: 6px; }
.guide-page-count { margin-right: auto; font-size: 12px; color: var(--text-secondary); }
.spinning { animation: spin 1s linear infinite; }
@keyframes spin { to { transform: rotate(360deg); } }
@media (prefers-reduced-motion: reduce) { .spinning { animation: none; } }
</style>
