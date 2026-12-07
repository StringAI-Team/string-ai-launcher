<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { ClientStatus } from '../bridge'
import { clientName } from '../clientPresentation'

const props = defineProps<{ clients: ClientStatus[] }>()
const { t, te } = useI18n()
const unavailable = computed(() => props.clients.filter((client) => client.installed && !client.enabled && client.status !== 'coming_soon' && client.id !== 'claude_desktop'))
const reasons = computed(() => [...new Set(unavailable.value.map((client) => client.availabilityError).filter((code) => code && te(`experience.availability.${code}`)))])
</script>

<template>
  <div v-if="unavailable.length" class="unavailable-clients" role="status">
    <p v-if="!reasons.length">{{ t('experience.clientAvailability', { names: unavailable.map(clientName).join(', ') }) }}</p>
    <p v-for="reason in reasons" :key="reason">{{ t(`experience.availability.${reason}`) }}</p>
  </div>
</template>

<style scoped>
.unavailable-clients { margin: 12px 0; padding: 10px 12px; color: var(--warning); background: var(--warning-soft); border-left: 2px solid var(--warning); font-size: 13px; line-height: 1.6; overflow-wrap: anywhere; }
p { margin: 0; }
p + p { margin-top: 8px; }
</style>
