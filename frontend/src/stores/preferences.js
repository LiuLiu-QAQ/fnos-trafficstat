import { defineStore } from 'pinia';

// 界面偏好（localStorage 持久化）。
// 硬件监控页默认隐藏：只在开关打开时显示顶部入口与页面；
// 后台监控采样与历史记录不受此开关影响。
function loadMonitorVisible() {
  return localStorage.getItem('trafficstat.monitorVisible') === '1';
}

export const usePreferencesStore = defineStore('preferences', {
  state: () => ({ monitorVisible: loadMonitorVisible() }),
  actions: {
    setMonitorVisible(visible) {
      this.monitorVisible = !!visible;
      localStorage.setItem('trafficstat.monitorVisible', visible ? '1' : '0');
    },
  },
});
