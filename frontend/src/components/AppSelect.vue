<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useId, watch } from 'vue'
import { Check, ChevronDown } from 'lucide-vue-next'

const props = defineProps<{
  modelValue: string | null
  options: ReadonlyArray<{ value: string; label: string }>
  label: string
  placeholder?: string
  disabled?: boolean
}>()
const emit = defineEmits<{ 'update:modelValue': [value: string] }>()
const id = useId()
const trigger = ref<HTMLButtonElement | null>(null)
const menu = ref<HTMLElement | null>(null)
const open = ref(false)
const active = ref(-1)
const menuStyle = ref<Record<string, string>>({})
const unavailable = computed(() => props.disabled || !props.options.length)
const selected = computed(() => props.options.findIndex((option) => option.value === props.modelValue))
const text = computed(() => props.options[selected.value]?.label ?? props.placeholder ?? '')
let search = ''
let lastSearch = 0

function close() {
  open.value = false
  search = ''
}

function positionMenu() {
  if (!open.value || !trigger.value) return
  const rect = trigger.value.getBoundingClientRect()
  const below = window.innerHeight - rect.bottom - 14
  const above = rect.top - 14
  const upwards = below < Math.min(240, props.options.length * 38 + 10) && above > below
  const width = Math.min(rect.width, window.innerWidth - 16)
  menuStyle.value = {
    width: `${width}px`,
    left: `${Math.max(8, Math.min(rect.left, window.innerWidth - width - 8))}px`,
    maxHeight: `${Math.max(0, Math.min(240, upwards ? above : below))}px`,
    ...(upwards ? { bottom: `${window.innerHeight - rect.top + 6}px` } : { top: `${rect.bottom + 6}px` }),
  }
}

function revealActive() {
  void nextTick(() => menu.value?.querySelector<HTMLElement>(`[data-active="true"]`)?.scrollIntoView?.({ block: 'nearest' }))
}

function show(index = selected.value >= 0 ? selected.value : 0) {
  if (unavailable.value) return
  active.value = index
  open.value = true
  positionMenu()
  revealActive()
}

function choose(index: number) {
  if (unavailable.value || !props.options[index]) return
  if (props.modelValue !== props.options[index].value) emit('update:modelValue', props.options[index].value)
  close()
  trigger.value?.focus()
}

function onKeydown(event: KeyboardEvent) {
  if (unavailable.value) return
  if (event.key === 'Tab') { close(); return }
  if (event.key === 'Escape') {
    if (open.value) { event.preventDefault(); event.stopPropagation(); close() }
    return
  }
  if (['ArrowDown', 'ArrowUp', 'Home', 'End', 'Enter', ' '].includes(event.key)) {
    event.preventDefault()
    event.stopPropagation()
    if (!open.value) {
      show(event.key === 'End' || event.key === 'ArrowUp' ? props.options.length - 1 : event.key === 'Home' ? 0 : undefined)
    } else if (event.key === 'Enter' || event.key === ' ') {
      choose(active.value)
    } else {
      active.value = event.key === 'Home' ? 0 : event.key === 'End' ? props.options.length - 1
        : (active.value + (event.key === 'ArrowDown' ? 1 : -1) + props.options.length) % props.options.length
      revealActive()
    }
  } else if (event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey && !event.isComposing) {
    event.preventDefault()
    if (!open.value) show()
    search = Date.now() - lastSearch > 600 ? event.key : search + event.key
    lastSearch = Date.now()
    const match = props.options.findIndex((option) => option.label.toLocaleLowerCase().startsWith(search.toLocaleLowerCase()))
    if (match >= 0) { active.value = match; revealActive() }
  }
}

function onPointerDown(event: PointerEvent) {
  if (!trigger.value?.contains(event.target as Node) && !menu.value?.contains(event.target as Node)) close()
}

watch(unavailable, (value) => { if (value) close() })
watch(() => props.options, () => {
  if (open.value) { active.value = Math.max(0, selected.value); positionMenu(); revealActive() }
})
onMounted(() => {
  document.addEventListener('pointerdown', onPointerDown)
  window.addEventListener('resize', positionMenu)
  window.addEventListener('scroll', positionMenu, true)
})
onBeforeUnmount(() => {
  document.removeEventListener('pointerdown', onPointerDown)
  window.removeEventListener('resize', positionMenu)
  window.removeEventListener('scroll', positionMenu, true)
})
</script>

<template>
  <div class="app-select">
    <button
      ref="trigger" type="button" class="select-trigger" role="combobox" aria-haspopup="listbox"
      :aria-label="label" :aria-expanded="open" :aria-controls="open ? `${id}-list` : undefined"
      :aria-activedescendant="open && active >= 0 ? `${id}-option-${active}` : undefined"
      :disabled="unavailable" :title="text" @click="open ? close() : show()" @keydown="onKeydown" @blur="close"
    >
      <slot name="leading" />
      <span class="select-value" :class="{ placeholder: selected < 0 }">{{ text }}</span>
      <ChevronDown class="select-chevron" :class="{ open }" :size="16" aria-hidden="true" />
    </button>
    <Teleport to="body">
      <div v-if="open" :id="`${id}-list`" ref="menu" class="select-options" role="listbox" :aria-label="label" :style="menuStyle" @pointerdown.prevent>
        <div
          v-for="(option, index) in options" :id="`${id}-option-${index}`" :key="option.value"
          class="select-option" role="option" :aria-selected="option.value === modelValue"
          :data-active="index === active" @pointermove="active = index" @click="choose(index)"
        >
          <span>{{ option.label }}</span>
          <Check v-if="option.value === modelValue" :size="16" aria-hidden="true" />
        </div>
      </div>
    </Teleport>
  </div>
</template>

<style scoped>
.app-select { min-width: 0; width: 100%; }
.select-trigger {
  width: 100%; min-width: 0; min-height: 40px; display: flex; align-items: center; gap: 10px;
  padding: 8px 12px; border: 1px solid var(--border); border-radius: var(--radius-control);
  background: var(--surface-soft); color: var(--text); font-size: 13px; text-align: left; cursor: pointer;
  box-shadow: inset 0 1px 0 var(--edge-highlight);
}
.select-trigger:hover:not(:disabled), .select-trigger[aria-expanded="true"] { border-color: var(--border-strong); }
.select-trigger:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
.select-trigger:disabled { color: var(--text-secondary); cursor: not-allowed; }
.select-value { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.placeholder { color: var(--text-secondary); }
.select-chevron { flex-shrink: 0; color: var(--text-secondary); }
.select-chevron.open { transform: rotate(180deg); }
.select-options {
  position: fixed; z-index: 100; overflow-y: auto; overscroll-behavior: contain; padding: 4px;
  border: 1px solid var(--border-strong); border-radius: var(--radius-control);
  background: var(--surface); color: var(--text); box-shadow: var(--shadow-card-hover);
}
.select-option {
  min-height: 36px; display: flex; align-items: center; justify-content: space-between; gap: 12px;
  padding: 8px 10px; border-radius: 4px; font-size: 13px; line-height: 1.5; cursor: pointer;
}
.select-option span { min-width: 0; overflow-wrap: anywhere; }
.select-option svg { flex-shrink: 0; }
.select-option[aria-selected="true"] { background: var(--accent-softer); color: var(--accent); font-weight: 600; }
.select-option[data-active="true"] { background: var(--accent-soft); color: var(--text); }
</style>
