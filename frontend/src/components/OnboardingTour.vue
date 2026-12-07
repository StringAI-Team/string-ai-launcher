<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { intersectRect, placeTour, type TourRect } from '../tourPosition'

const props = defineProps<{ targetSelector: string; fallbackSelector: string; label: string }>()
const emit = defineEmits<{ (e: 'close'): void; (e: 'resize', height: number): void; (e: 'keydown', event: KeyboardEvent): void }>()
const panel = ref<HTMLElement | null>(null)
const rect = ref<TourRect | null>(null)
const viewport = ref({ width: window.innerWidth, height: window.innerHeight })
const panelHeight = ref(240)
let resizeObserver: ResizeObserver | undefined
let mutationObserver: MutationObserver | undefined
let frame = 0
let target: HTMLElement | null = null
let disposed = false
const position = computed(() => placeTour(rect.value, viewport.value, panelHeight.value))
const panelStyle = computed(() => Object.fromEntries(Object.entries(position.value).map(([key, value]) => [key, `${value}px`])))
const focusStyle = computed(() => rect.value ? {
  left: `${rect.value.left - 4}px`, top: `${rect.value.top - 4}px`,
  width: `${rect.value.right - rect.value.left + 8}px`, height: `${rect.value.bottom - rect.value.top + 8}px`,
} : { display: 'none' })

function measure() {
  if (disposed) return
  const next = document.querySelector<HTMLElement>(props.targetSelector) ?? document.querySelector<HTMLElement>(props.fallbackSelector)
  if (next !== target) {
    if (target) resizeObserver?.unobserve(target)
    target = next
    if (target) resizeObserver?.observe(target)
  }
  viewport.value = { width: window.innerWidth, height: window.innerHeight }
  let visible: TourRect | null = target?.getBoundingClientRect() ?? null
  for (let parent = target?.parentElement; parent && visible; parent = parent.parentElement) {
    const style = getComputedStyle(parent)
    if (/(auto|scroll|hidden|clip)/.test(`${style.overflow} ${style.overflowY} ${style.overflowX}`)) visible = intersectRect(visible, parent.getBoundingClientRect())
    // The fixed modal escapes the client page's scroll area beside the sidebar.
    if (style.position === 'fixed') break
  }
  rect.value = visible && intersectRect(visible, { left: 8, top: 8, right: window.innerWidth - 8, bottom: window.innerHeight - 8 })
  if (panel.value?.scrollHeight) {
    const height = panel.value.scrollHeight + 2
    if (height !== panelHeight.value) { panelHeight.value = height; emit('resize', height) }
  }
}

function schedule() {
  cancelAnimationFrame(frame)
  frame = requestAnimationFrame(measure)
}

async function locate() {
  await nextTick()
  if (disposed) return
  const element = document.querySelector<HTMLElement>(props.targetSelector) ?? document.querySelector<HTMLElement>(props.fallbackSelector)
  element?.scrollIntoView?.({ block: 'nearest', inline: 'nearest', behavior: 'instant' })
  measure()
}

function focusTarget() {
  void locate().then(() => {
    const control = target?.matches('button:not(:disabled), [tabindex="0"]') ? target : target?.querySelector<HTMLElement>('button:not(:disabled), [tabindex="0"]')
    control?.focus({ preventScroll: true })
  })
}

function onEscape(event: KeyboardEvent) {
  if (event.key !== 'Escape' || document.querySelector('dialog[open], [role=listbox]')) return
  event.preventDefault()
  event.stopImmediatePropagation()
  emit('close')
  focusTarget()
}

watch(() => [props.targetSelector, props.fallbackSelector], () => void locate(), { flush: 'post' })
onMounted(() => {
  if (typeof ResizeObserver !== 'undefined') {
    resizeObserver = new ResizeObserver(schedule)
    if (panel.value) resizeObserver.observe(panel.value)
  }
  mutationObserver = new MutationObserver((records) => {
    if (records.some((record) => !(record.target as Element).closest?.('.tour-layer'))) schedule()
  })
  mutationObserver.observe(document.body, { childList: true, subtree: true })
  window.addEventListener('resize', schedule)
  window.addEventListener('scroll', schedule, true)
  window.addEventListener('keydown', onEscape, true)
  void locate()
})
onBeforeUnmount(() => {
  disposed = true
  cancelAnimationFrame(frame)
  resizeObserver?.disconnect()
  mutationObserver?.disconnect()
  window.removeEventListener('resize', schedule)
  window.removeEventListener('scroll', schedule, true)
  window.removeEventListener('keydown', onEscape, true)
})
</script>

<template>
  <Teleport to="body">
    <div class="tour-layer">
      <svg class="tour-mask" :viewBox="`0 0 ${viewport.width} ${viewport.height}`" aria-hidden="true">
        <defs><mask id="launcher-tour-mask">
          <rect width="100%" height="100%" fill="white" />
          <rect v-if="rect" :x="rect.left - 4" :y="rect.top - 4" :width="rect.right - rect.left + 8" :height="rect.bottom - rect.top + 8" rx="8" fill="black" />
        </mask></defs>
        <rect width="100%" height="100%" fill="rgba(5, 7, 12, 0.48)" mask="url(#launcher-tour-mask)" />
      </svg>
      <div class="tour-focus" :style="focusStyle" aria-hidden="true" />
      <section id="launcher-setup-tour" ref="panel" class="tour-dialog setup-guide" :style="panelStyle" role="dialog" :aria-label="label" @keydown="emit('keydown', $event)">
        <slot :focus-target="focusTarget" />
      </section>
    </div>
  </Teleport>
</template>

<style scoped>
.tour-layer { position: fixed; inset: 0; z-index: 80; pointer-events: none; }
.tour-mask { position: fixed; inset: 0; width: 100%; height: 100%; }
.tour-focus { position: fixed; border: 1px solid var(--accent); border-radius: 8px; }
.tour-dialog { position: fixed; pointer-events: auto; box-sizing: border-box; padding: 16px; overflow-y: auto; overscroll-behavior: contain; border: 1px solid var(--border); border-radius: 8px; background: var(--surface); color: var(--text); box-shadow: var(--shadow-modal); }
@media (forced-colors: active) { .tour-focus { outline: 2px dashed Highlight; } }
</style>
