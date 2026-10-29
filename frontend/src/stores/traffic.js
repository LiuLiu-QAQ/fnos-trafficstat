import { defineStore } from 'pinia';
import { fetchOverview, fetchReport } from '@/utils/api';

export const VIEWS = [
  { id: 'day', label: '日报 (Day)', unit: '日' },
  { id: 'week', label: '周报 (Week)', unit: '周' },
  { id: 'month', label: '月报 (Month)', unit: '月' },
  { id: 'quarter', label: '季报 (Quarter)', unit: '季' },
  { id: 'year', label: '年报 (Year)', unit: '年' },
];

// 报表分页：每页条数可选项；localStorage 持久化，非法值回退 30。
export const PAGE_OPTIONS = [30, 60, 90];

function loadPageSize() {
  const saved = Number(localStorage.getItem('trafficstat.pageSize'));
  return PAGE_OPTIONS.includes(saved) ? saved : 30;
}

// 页面数据刷新频率的可选项；localStorage 持久化，非法值回退 15s。
export const REFRESH_OPTIONS = [
  { secs: 1, label: '1s' },
  { secs: 5, label: '5s' },
  { secs: 15, label: '15s' },
  { secs: 30, label: '30s' },
  { secs: 60, label: '1min' },
];

function loadRefreshSecs() {
  const saved = Number(localStorage.getItem('trafficstat.refreshSecs'));
  return REFRESH_OPTIONS.some((o) => o.secs === saved) ? saved : 15;
}

export const useTrafficStore = defineStore('traffic', {
  state: () => ({
    view: 'day',
    nic: 'all',
    nics: [],
    refreshSecs: loadRefreshSecs(),
    pageSize: loadPageSize(),
    page: 1,
    overview: null,
    report: null,
    loading: false,
    error: '',
  }),
  getters: {
    // 当前页要展示的周期（数据按新到旧排序，取对应分片）。
    pagedPeriods(state) {
      const periods = (state.report && state.report.periods) || [];
      const start = (state.page - 1) * state.pageSize;
      return periods.slice(start, start + state.pageSize);
    },
    // 按已取回的数据量计算总页数；取满请求量时允许向下再探一页。
    totalPages(state) {
      const total = ((state.report && state.report.periods) || []).length;
      const asked = state.page * state.pageSize;
      const pages = Math.max(1, Math.ceil(total / state.pageSize));
      return total >= asked ? pages + 1 : pages;
    },
  },
  actions: {
    async refresh() {
      this.loading = true;
      this.error = '';
      try {
        // 一次取回当前页之前的全部数据，翻页时才有更早的周期可看。
        const limit = this.page * this.pageSize;
        const [overview, report] = await Promise.all([
          fetchOverview(this.nic),
          fetchReport(this.view, this.nic, limit),
        ]);
        this.overview = overview;
        this.report = report;
        const names = overview.nics || [];
        this.nics = names;
        if (!names.includes(this.nic) && this.nic !== 'all') this.nic = 'all';
        // 请求的页超出实际数据时收回（例如切换视图后周期数变少）。
        const total = (report.periods || []).length;
        const maxPage = Math.max(1, Math.ceil(total / this.pageSize));
        if (this.page > maxPage) this.page = maxPage;
      } catch (err) {
        this.error = err.message;
      } finally {
        this.loading = false;
      }
    },
    setView(view) {
      this.view = view;
      this.page = 1;
      this.refresh();
    },
    setNic(nic) {
      this.nic = nic;
      this.page = 1;
      this.refresh();
    },
    setPage(page) {
      if (page < 1 || page === this.page) return;
      this.page = page;
      this.refresh();
    },
    setPageSize(size) {
      if (!PAGE_OPTIONS.includes(size)) return;
      this.pageSize = size;
      this.page = 1;
      localStorage.setItem('trafficstat.pageSize', String(size));
      this.refresh();
    },
    setRefreshSecs(secs) {
      if (!REFRESH_OPTIONS.some((o) => o.secs === secs)) return;
      this.refreshSecs = secs;
      localStorage.setItem('trafficstat.refreshSecs', String(secs));
      this.refresh();
    },
  },
});
