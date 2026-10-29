<script setup>
import { computed, onMounted, onUnmounted, watch } from 'vue';
import { PAGE_OPTIONS, VIEWS, useTrafficStore } from '@/stores/traffic';
import { formatBytes } from '@/utils/format';

const store = useTrafficStore();

const overview = computed(() => store.overview || {});
const report = computed(() => store.report || { periods: [], summary: {} });
const summary = computed(() => report.value.summary || { up: 0, down: 0, total: 0 });
const scopeText = computed(() => (store.nic === 'all' ? '所有网卡' : store.nic));
const viewUnit = computed(() => (VIEWS.find((v) => v.id === store.view) || VIEWS[0]).unit);

// 流量占比＝该时段内部上传/下载各自占总量的比例（与其它行的最大值无关）。
// 百分比文字直接放在色块内部；太窄的色块（<15%）放不下文字，留空。
function ratioParts(period) {
  const total = period.total || 0;
  const upPct = total > 0 ? (period.up / total) * 100 : 0;
  const downPct = total > 0 ? 100 - upPct : 0;
  const fmt = (v) => v.toFixed(1) + '%';
  return {
    upPct,
    downPct,
    upLabel: upPct >= 15 ? '\u2191 ' + fmt(upPct) : '',
    downLabel: downPct >= 15 ? '\u2193 ' + fmt(downPct) : '',
  };
}

let timer = null;

function startTimer() {
  if (timer) clearInterval(timer);
  timer = setInterval(() => {
    if (!document.hidden) store.refresh();
  }, store.refreshSecs * 1000);
}

onMounted(() => {
  store.refresh();
  startTimer();
});

// 刷新频率在工具栏里改了以后立即按新节奏轮询。
watch(() => store.refreshSecs, startTimer);

onUnmounted(() => {
  if (timer) clearInterval(timer);
});
</script>

<template>
  <section class="view">
    <section class="summary">
      <div class="summary-cell">
        <div class="summary-title">本次运行 <span class="en">(Current Session)</span></div>
        <div class="summary-values">
          <div class="metric">
            <span class="value up">{{ formatBytes((overview.session || {}).up) }}</span>
            <span class="label up">&#8593; 上传 (Upload)</span>
          </div>
          <div class="metric">
            <span class="value down">{{ formatBytes((overview.session || {}).down) }}</span>
            <span class="label down">&#8595; 下载 (Download)</span>
          </div>
        </div>
      </div>
      <div class="summary-cell">
        <div class="summary-title">今日汇总 <span class="en">(Today Total)</span></div>
        <div class="summary-values">
          <div class="metric">
            <span class="value up">{{ formatBytes((overview.today || {}).up) }}</span>
            <span class="label up">&#8593; 上传 (Upload)</span>
          </div>
          <div class="metric">
            <span class="value down">{{ formatBytes((overview.today || {}).down) }}</span>
            <span class="label down">&#8595; 下载 (Download)</span>
          </div>
        </div>
      </div>
    </section>

    <nav class="tabs tabs-inline">
      <button
        v-for="view in VIEWS"
        :key="view.id"
        class="tab"
        :class="{ active: store.view === view.id }"
        type="button"
        @click="store.setView(view.id)"
      >
        {{ view.label }}
      </button>
      <span class="toolbar-spacer"></span>
      <div class="pager">
        <button
          class="pager-btn"
          type="button"
          :disabled="store.page <= 1 || store.loading"
          @click="store.setPage(store.page - 1)"
        >&#8249;</button>
        <span class="pager-info">第 {{ store.page }} / {{ store.totalPages }} 页</span>
        <button
          class="pager-btn"
          type="button"
          :disabled="store.page >= store.totalPages || store.loading"
          @click="store.setPage(store.page + 1)"
        >&#8250;</button>
        <select
          class="pager-size"
          :value="store.pageSize"
          @change="store.setPageSize(Number($event.target.value))"
        >
          <option v-for="size in PAGE_OPTIONS" :key="size" :value="size">每页 {{ size }} 条</option>
        </select>
      </div>
    </nav>

    <section class="table-wrap">
      <table class="stats">
        <colgroup>
          <col class="col-period" />
          <col class="col-num" />
          <col class="col-num" />
          <col class="col-num" />
          <col class="col-ratio" />
        </colgroup>
        <thead>
          <tr>
            <th>时间段 (Period)</th>
            <th class="num">上传 (Up)</th>
            <th class="num">下载 (Down)</th>
            <th class="num">总计 (Total)</th>
            <th>流量占比 (Ratio)</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="period in store.pagedPeriods" :key="period.key">
            <td class="period">{{ period.label }}</td>
            <td class="num up">{{ formatBytes(period.up) }}</td>
            <td class="num down">{{ formatBytes(period.down) }}</td>
            <td class="num total">{{ formatBytes(period.total) }}</td>
            <td>
              <div class="ratio-track">
                <div class="ratio-bar">
                  <span class="seg-up" :style="{ width: ratioParts(period).upPct + '%' }">{{ ratioParts(period).upLabel }}</span>
                  <span class="seg-down" :style="{ width: ratioParts(period).downPct + '%' }">{{ ratioParts(period).downLabel }}</span>
                </div>
              </div>
            </td>
          </tr>
        </tbody>
      </table>
      <div v-if="!store.pagedPeriods.length" class="placeholder">
        {{ store.loading ? '正在加载…' : '还没有数据，等第一次采样完成后再刷新。' }}
      </div>
    </section>

    <footer class="footer">
      <span class="scope">{{ scopeText }}</span>
      {{ viewUnit }}视图总计 (View Total):
      <span class="up">&#8593; {{ formatBytes(summary.up) }}</span>
      <span class="sep">|</span>
      <span class="down">&#8595; {{ formatBytes(summary.down) }}</span>
      <span class="sep">(&#931; {{ formatBytes(summary.total) }})</span>
    </footer>
  </section>
</template>
