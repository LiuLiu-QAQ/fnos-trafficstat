<script setup>
import { computed } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import { usePreferencesStore } from '@/stores/preferences';
import { REFRESH_OPTIONS, useTrafficStore } from '@/stores/traffic';

const route = useRoute();
const router = useRouter();
const traffic = useTrafficStore();
const prefs = usePreferencesStore();

const section = computed(() => {
  if (route.path.startsWith('/monitor')) return 'monitor';
  if (route.path.startsWith('/settings')) return 'settings';
  return 'traffic';
});

function go(name) {
  if (route.name !== name) router.push({ name });
}

function nicChanged(event) {
  traffic.setNic(event.target.value);
}

function refreshChanged(event) {
  traffic.setRefreshSecs(Number(event.target.value));
}

const collectorText = computed(() => {
  const collector = traffic.overview && traffic.overview.collector;
  if (!collector) return '';
  if (collector.state === 'error') return '采集异常：' + (collector.error || '未知错误');
  if (collector.warn) return collector.warn;
  const parts = [];
  parts.push(collector.type === 'demo' ? '演示模式' : '采集正常');
  if (collector.ifaces && collector.ifaces.length) parts.push('网口 ' + collector.ifaces.join(', '));
  parts.push(collector.interval + 's');
  return parts.join(' · ');
});
</script>

<template>
  <div class="app">
    <header class="toolbar">
      <nav class="sections">
        <button
          class="section-tab"
          :class="{ active: section === 'traffic' }"
          type="button"
          @click="go('traffic')"
        >
          流量统计
        </button>
        <button
          v-if="prefs.monitorVisible"
          class="section-tab"
          :class="{ active: section === 'monitor' }"
          type="button"
          @click="go('monitor')"
        >
          硬件监控
        </button>
        <button
          class="section-tab"
          :class="{ active: section === 'settings' }"
          type="button"
          @click="go('settings')"
        >
          系统设置
        </button>
      </nav>
      <span class="toolbar-divider"></span>

      <template v-if="section === 'traffic'">
        <span class="toolbar-label">网卡 (NIC):</span>
        <select class="nic-select" :value="traffic.nic" @change="nicChanged">
          <option value="all">所有网卡 (All)</option>
          <option v-for="name in traffic.nics" :key="name" :value="name">{{ name }}</option>
        </select>
        <span class="toolbar-label">刷新:</span>
        <select class="nic-select refresh-select" :value="traffic.refreshSecs" @change="refreshChanged">
          <option v-for="opt in REFRESH_OPTIONS" :key="opt.secs" :value="opt.secs">{{ opt.label }}</option>
        </select>
      </template>

      <span class="toolbar-spacer"></span>
      <span v-if="section === 'traffic'" class="collector" :class="{ error: traffic.error }">
        {{ traffic.error || collectorText }}
      </span>
    </header>

    <RouterView />
  </div>
</template>
