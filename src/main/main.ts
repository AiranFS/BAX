import "../shared/theme.css";
import "../shared/skins/index.css";
import "./main.css";

import { initLanguage } from "../i18n/desktop";
import { createApp, watch } from "vue";
import { snapshotFeed } from "../shared/efficiency";

import { reportErrors } from "../shared/diagnostics";
import { restoreSkin } from "../shared/skin";
import MainApp from "./MainApp.vue";

initLanguage();
restoreSkin();
const app = createApp(MainApp);
snapshotFeed.watchMain(document);
const stopMotion = watch(snapshotFeed.lightweight, active => {
  document.documentElement.toggleAttribute("data-lightweight", active);
}, { immediate: true });
app.onUnmount(() => { stopMotion(); snapshotFeed.stop(); });
reportErrors(app);
app.mount("#app");
