import { defineConfig } from 'vitest/config'
import vue from '@vitejs/plugin-vue'

export default defineConfig({
  plugins: [vue()],
  test: { environment: 'jsdom', environmentOptions: { jsdom: { pretendToBeVisual: true } }, clearMocks: true, include: ['src/**/*.spec.ts', 'tests/**/*.test.ts'] },
})
