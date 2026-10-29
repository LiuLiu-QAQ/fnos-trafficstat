import { createApp } from 'vue';
import { createPinia } from 'pinia';
import { createRouter, createWebHashHistory } from 'vue-router';

import App from './App.vue';
import TrafficView from './views/TrafficView.vue';
import MonitorView from './views/MonitorView.vue';
import SettingsView from './views/SettingsView.vue';
import { usePreferencesStore } from './stores/preferences';
import './styles/main.css';

const pinia = createPinia();

// 用 hash 路由：iframe 里的深链接不需要后端额外配置回退规则。
const router = createRouter({
  history: createWebHashHistory(),
  routes: [
    { path: '/', redirect: '/traffic' },
    { path: '/traffic', name: 'traffic', component: TrafficView },
    { path: '/monitor', name: 'monitor', component: MonitorView },
    { path: '/settings', name: 'settings', component: SettingsView },
  ],
});

// 硬件监控页被设置隐藏时，直接访问该路由回到流量页。
router.beforeEach((to) => {
  if (to.path === '/monitor' && !usePreferencesStore(pinia).monitorVisible) {
    return '/traffic';
  }
});

createApp(App).use(pinia).use(router).mount('#app');
