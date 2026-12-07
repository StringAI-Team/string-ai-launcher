<script setup lang="ts">
import { onBeforeUnmount, ref, watch, nextTick } from 'vue'
import { useI18n } from 'vue-i18n'
import { ExternalLink } from 'lucide-vue-next'
import { siteConfirmation, resolveSiteConfirmation } from '../siteNavigation'

const { t } = useI18n()
const dialog = ref<HTMLDialogElement | null>(null)
const cancel = ref<HTMLButtonElement | null>(null)
let previousFocus: HTMLElement | null = null
watch(siteConfirmation, async (value) => {
  if (value) {
    previousFocus = document.activeElement as HTMLElement | null
    await nextTick()
    if (siteConfirmation.value !== value) return
    dialog.value?.showModal()
    cancel.value?.focus()
  } else {
    dialog.value?.close()
    previousFocus?.focus()
  }
}, { immediate: true })
onBeforeUnmount(() => resolveSiteConfirmation(false))
</script>

<template>
  <dialog ref="dialog" class="site-dialog" aria-labelledby="site-title" aria-describedby="site-body" @cancel.prevent="resolveSiteConfirmation(false)">
    <h2 id="site-title">{{ t('experience.site.title') }}</h2>
    <p id="site-body">{{ t('experience.site.body') }}</p>
    <p class="site-destination">{{ siteConfirmation ? t(`experience.site.${siteConfirmation}`) : '' }}</p>
    <code>https://www.string.ink</code>
    <footer>
      <button ref="cancel" class="btn-secondary sm" @click="resolveSiteConfirmation(false)">{{ t('common.cancel') }}</button>
      <button class="btn-primary sm" @click="resolveSiteConfirmation(true)"><ExternalLink :size="14" />{{ t('experience.site.confirm') }}</button>
    </footer>
  </dialog>
</template>

<style scoped>
.site-dialog { width: min(420px, calc(100vw - 48px)); padding: 24px; border: 1px solid var(--border); border-radius: 8px; background: var(--surface); color: var(--text); box-shadow: var(--shadow-modal); }
.site-dialog::backdrop { background: rgba(8, 10, 15, .5); }
h2 { font-size: 18px; margin: 0 0 14px; }
p { font-size: 13px; line-height: 1.6; }
.site-destination { color: var(--text-secondary); }
code { display: block; overflow-wrap: anywhere; }
footer { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 10px; margin-top: 22px; }
button { display: inline-flex; align-items: center; gap: 6px; }
</style>
