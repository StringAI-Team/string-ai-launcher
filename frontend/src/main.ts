import { createApp } from "vue"
import App from "./App.vue"
import { i18n, initLocaleFromStorage } from "./i18n"
import { initThemeFromStorage } from "./theme"
import "./style.css"

initThemeFromStorage()
initLocaleFromStorage()

createApp(App).use(i18n).mount("#app")
