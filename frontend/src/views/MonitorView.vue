<script setup>
import { computed, onMounted, onUnmounted, ref } from 'vue';
import { useRouter } from 'vue-router';
import VChart from 'vue-echarts';
import { use } from 'echarts/core';
import { CanvasRenderer } from 'echarts/renderers';
import { LineChart } from 'echarts/charts';
import { GridComponent, LegendComponent, TooltipComponent } from 'echarts/components';
import { useMonitorStore } from '@/stores/monitor';
import { formatReading, formatTime } from '@/utils/format';
import { monitorCsvUrl } from '@/utils/api';

use([CanvasRenderer, LineChart, GridComponent, LegendComponent, TooltipComponent]);

const store = useMonitorStore();
const router = useRouter();
const openPanel = ref('temperature');

const CATEGORY_LABEL = { temperature: '温度', load: '负载', power: '功耗', frequency: '频率' };
const DEVICE_LABEL = { cpu: 'CPU', gpu: 'GPU' };

const sample = computed(() => (store.live && store.live.sample) || {});
const hourMax = computed(() => (store.live && store.live.hourMax) || {});
const categories = computed(() => (store.live && store.live.categories) || ['temperature', 'load', 'power', 'frequency']);
const devices = computed(() => (store.live && store.live.devices) || ['cpu', 'gpu']);

function tileValue(category, device) {
  return formatReading((sample.value[category] || {})[device]);
}

function tileMax(category, device) {
  const entry = hourMax.value[category + '.' + device];
  if (!entry) return '最近一小时最高 --';
  return '最近一小时最高 ' + Number(entry.value).toFixed(1) + (entry.unit ? ' ' + entry.unit : '');
}

// 表格：最新 / 平均 / 最高 / 最低 / 有效样本数
function rows() {
  const series = (store.history && store.history.series) || [];
  return series.map((item) => {
    const points = item.points || [];
    const values = points.map((p) => Number(p.value));
    const has = values.length > 0;
    return {
      label: (CATEGORY_LABEL[item.category] || item.category) + ' · ' + (DEVICE_LABEL[item.device] || item.device),
      latest: has ? values[values.length - 1] : null,
      avg: has ? values.reduce((a, b) => a + b, 0) / values.length : null,
      max: has ? Math.max(...values) : null,
      min: has ? Math.min(...values) : null,
      count: values.length,
      unit: item.unit || '',
    };
  });
}

function unitText(value, unit) {
  if (value === null || value === undefined || Number.isNaN(value)) return '不支持';
  const n = Number(value);
  if (unit === '%') return n.toFixed(1) + '%';
  if (unit === 'MHz') return Math.round(n) + ' MHz';
  if (unit === 'W') return n.toFixed(2) + ' W';
  if (unit === '°C') return n.toFixed(1) + ' °C';
  return n + (unit ? ' ' + unit : '');
}

// 图表：当前选中分类的 CPU/GPU 曲线。
const chartOption = computed(() => {
  const series = (store.history && store.history.series) || [];
  const related = series.filter((s) => s.category === openPanel.value);
  const lines = related.map((s) => ({
    name: DEVICE_LABEL[s.device] || s.device,
    type: 'line',
    showSymbol: false,
    smooth: true,
    data: (s.points || []).map((p) => [p.t * 1000, Number(p.value)]),
  }));
  return {
    tooltip: { trigger: 'axis' },
    legend: { textStyle: { color: '#9d9d9d' } },
    grid: { left: 48, right: 16, top: 40, bottom: 32 },
    xAxis: { type: 'time', axisLabel: { formatter: (v) => formatTime(v / 1000) } },
    yAxis: { type: 'value', scale: true },
    series: lines,
  };
});

let timer = null;

onMounted(() => {
  store.refresh();
  // 仅在打开监控界面时每秒刷新一次；页面隐藏时暂停。
  timer = setInterval(() => {
    if (!document.hidden) store.refresh();
  }, 1000);
});

onUnmounted(() => {
  if (timer) clearInterval(timer);
});
</script>

<template>
  <section class="view">
    <div class="monitor-head">
      <div class="monitor-live">
        <div v-for="category in categories" :key="category" class="tile-group">
          <template v-for="device in devices" :key="category + device">
            <div class="metric-tile">
              <div class="tile-title">{{ CATEGORY_LABEL[category] }} · {{ DEVICE_LABEL[device] }}</div>
              <div class="tile-value" :class="tileValue(category, device).cls">
                {{ tileValue(category, device).text }}
              </div>
              <div class="tile-sub">{{ tileMax(category, device) }}</div>
            </div>
          </template>
        </div>
      </div>
    </div>

    <div class="monitor-toolbar">
      <nav class="ranges">
        <button
          v-for="range in [
            { span: 3600, label: '1 小时' },
            { span: 86400, label: '24 小时' },
            { span: 604800, label: '7 天' },
          ]"
          :key="range.span"
          class="range-tab"
          :class="{ active: store.span === range.span }"
          type="button"
          @click="store.setSpan(range.span)"
        >
          {{ range.label }}
        </button>
      </nav>
      <span class="toolbar-spacer"></span>
      <button class="action" type="button" @click="window.location.href = monitorCsvUrl(store.span)">
        导出 CSV
      </button>
      <button class="action" type="button" @click="router.push('/settings')">备份与恢复</button>
    </div>

    <nav class="tabs tabs-inline">
      <button
        v-for="category in categories"
        :key="category"
        class="tab"
        :class="{ active: openPanel === category }"
        type="button"
        @click="openPanel = category"
      >
        {{ CATEGORY_LABEL[category] }}
      </button>
    </nav>

    <section class="chart-panel">
      <VChart class="chart" :option="chartOption" autoresize />
    </section>

    <section class="table-wrap monitor-table-wrap">
      <table class="stats monitor-stats">
        <thead>
          <tr>
            <th>指标 (Metric)</th>
            <th class="num">最新 (Latest)</th>
            <th class="num">平均 (Avg)</th>
            <th class="num">最高 (Max)</th>
            <th class="num">最低 (Min)</th>
            <th class="num">有效样本 (Samples)</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="row in rows()" :key="row.label">
            <td class="period">{{ row.label }}</td>
            <td class="num">{{ unitText(row.latest, row.unit) }}</td>
            <td class="num">{{ unitText(row.avg, row.unit) }}</td>
            <td class="num">{{ unitText(row.max, row.unit) }}</td>
            <td class="num">{{ unitText(row.min, row.unit) }}</td>
            <td class="num">{{ row.count }}</td>
          </tr>
        </tbody>
      </table>
      <div v-if="store.error" class="placeholder">{{ store.error }}</div>
      <div v-else-if="store.unavailable" class="placeholder">还没有采样数据，等待后台完成第一轮探测。</div>
    </section>

    <footer class="footer">
      数据来源：{{ (store.history && store.history.source) === 'memory' ? '内存缓冲（含未提交样本）' : 'SQLite 历史库' }}
      · 有效样本 {{ (store.history && store.history.count) || 0 }} 组
    </footer>
  </section>
</template>
