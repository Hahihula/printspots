import { createApp } from "vue";
import App from "./App.vue";
import router from "./router";
import "./assets/printspots.css";

import { createPinia } from "pinia";
import { loadFeatures } from "./features";

const app = createApp(App);
app.use(createPinia());
app.use(router);
loadFeatures().then(() => app.mount("#app"));
