import { defineStore } from 'pinia';
import { fetchMonitorHistory, fetchMonitorLive } from '@/utils/api';

export const useMonitorStore = defineStore('monitor', {
  state: () => ({
    span: 3600,
    live: null,
    history: null,
    loading: false,
    error: '',
  }),
  getters: {
    unavailable(state) {
      return !state.live || !state.live.available;
    },
  },
  actions: {
    async refresh() {
      this.loading = true;
      this.error = '';
      try {
        const [live, history] = await Promise.all([
          fetchMonitorLive(),
          fetchMonitorHistory(this.span),
        ]);
        this.live = live;
        this.history = history;
      } catch (err) {
        // 非管理员访问管理接口会得到 403，这里给明确提示而不是内部错误。
        this.error = err.status === 403 ? '硬件监控仅对管理员开放' : err.message;
      } finally {
        this.loading = false;
      }
    },
    setSpan(span) {
      this.span = span;
      this.refresh();
    },
  },
});
