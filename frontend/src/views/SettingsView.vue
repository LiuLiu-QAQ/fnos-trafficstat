<script setup>
import { computed, onMounted, ref } from 'vue';
import { usePreferencesStore } from '@/stores/preferences';
import { useTrafficStore } from '@/stores/traffic';
import { createBackup, fetchBackups, fetchSettings, restoreBackup, updateSettings } from '@/utils/api';
import { formatBytes, formatDateTime } from '@/utils/format';

const SECTIONS = [
  { id: 'general', label: '通用' },
  { id: 'backup', label: '备份' },
  { id: 'update', label: '更新' },
  { id: 'about', label: '关于' },
];

const INTERVAL_OPTIONS = [
  { hours: 0, label: '关闭自动备份' },
  { hours: 6, label: '每 6 小时' },
  { hours: 12, label: '每 12 小时（默认）' },
  { hours: 24, label: '每天' },
  { hours: 48, label: '每 2 天' },
  { hours: 168, label: '每周' },
];

const traffic = useTrafficStore();
const prefs = usePreferencesStore();
const section = ref('general');

const hint = ref('');
const busy = ref(false);
const version = ref('');
const intervalHours = ref(12);
const keepCount = ref(10);
const keepDays = ref(20);
const lastRun = ref(0);
const backups = ref([]);

const repoInput = ref(localStorage.getItem('trafficstat.updateRepo') || '');
const checking = ref(false);
const updateError = ref('');
const release = ref(null);

const collector = computed(() => (traffic.overview && traffic.overview.collector) || {});

const latestVersion = computed(() => (release.value ? String(release.value.tag_name || '').replace(/^v/, '') : ''));
const fpkAsset = computed(() => {
  const assets = (release.value && release.value.assets) || [];
  return assets.find((a) => String(a.name || '').toLowerCase().endsWith('.fpk')) || null;
});
const hasUpdate = computed(() => {
  const latest = parseVersion(latestVersion.value);
  const current = parseVersion(version.value);
  return latest && current && isNewer(latest, current);
});

function parseVersion(text) {
  const match = String(text || '').match(/(\d+)\.(\d+)\.(\d+)/);
  return match ? [+match[1], +match[2], +match[3]] : null;
}

function isNewer(a, b) {
  for (let i = 0; i < 3; i += 1) {
    if (a[i] !== b[i]) return a[i] > b[i];
  }
  return false;
}

async function loadSettings() {
  try {
    const data = await fetchSettings();
    version.value = data.version || '';
    const backup = data.backup || {};
    intervalHours.value = backup.intervalHours ?? 12;
    keepCount.value = backup.keepCount ?? 10;
    keepDays.value = backup.keepDays ?? 20;
    lastRun.value = backup.lastRun || 0;
  } catch (err) {
    hint.value = '读取设置失败：' + err.message;
  }
}

async function loadBackups() {
  try {
    const data = await fetchBackups();
    backups.value = data.backups || [];
  } catch {
    backups.value = [];
  }
}

async function saveSettings() {
  busy.value = true;
  hint.value = '正在保存…';
  try {
    const data = await updateSettings({
      intervalHours: Number(intervalHours.value),
      keepCount: Number(keepCount.value),
      keepDays: Number(keepDays.value),
    });
    const backup = data.backup || {};
    intervalHours.value = backup.intervalHours ?? intervalHours.value;
    keepCount.value = backup.keepCount ?? keepCount.value;
    keepDays.value = backup.keepDays ?? keepDays.value;
    hint.value = '设置已保存。';
  } catch (err) {
    hint.value = '保存失败：' + err.message;
  } finally {
    busy.value = false;
  }
}

async function makeBackup() {
  busy.value = true;
  hint.value = '正在生成备份…';
  try {
    const data = await createBackup();
    hint.value = '已生成备份：' + data.backup.name;
    await loadBackups();
  } catch (err) {
    hint.value = '备份失败：' + err.message;
  } finally {
    busy.value = false;
  }
}

async function doRestore(name) {
  if (!window.confirm('恢复会用该备份覆盖当前历史数据，确定继续？')) return;
  busy.value = true;
  hint.value = '正在恢复…';
  try {
    const data = await restoreBackup(name);
    hint.value = '已恢复：' + data.restored;
  } catch (err) {
    hint.value = '恢复失败：' + err.message;
  } finally {
    busy.value = false;
  }
}

async function checkUpdate() {
  const repo = repoInput.value
    .trim()
    .replace(/^https?:\/\/github\.com\//i, '')
    .replace(/\.git$/, '')
    .replace(/\/+$/, '');
  if (!repo.includes('/')) {
    updateError.value = '请先填写仓库地址（形如 owner/repo）。';
    return;
  }
  repoInput.value = repo;
  localStorage.setItem('trafficstat.updateRepo', repo);
  checking.value = true;
  updateError.value = '';
  release.value = null;
  try {
    const res = await fetch('https://api.github.com/repos/' + repo + '/releases/latest', {
      headers: { Accept: 'application/vnd.github+json' },
    });
    if (!res.ok) {
      throw new Error(res.status === 404 ? '仓库不存在或还没有发布 Release' : 'GitHub 返回 HTTP ' + res.status);
    }
    release.value = await res.json();
  } catch (err) {
    updateError.value = '检查更新失败：' + err.message;
  } finally {
    checking.value = false;
  }
}

function monitorChanged(event) {
  prefs.setMonitorVisible(event.target.checked);
}

onMounted(() => {
  loadSettings();
  loadBackups();
});
</script>

<template>
  <section class="view settings-page">
    <nav class="settings-tabs">
      <button
        v-for="item in SECTIONS"
        :key="item.id"
        class="tab"
        :class="{ active: section === item.id }"
        type="button"
        @click="section = item.id"
      >
        {{ item.label }}
      </button>
    </nav>

    <!-- 通用 -->
    <section v-if="section === 'general'" class="settings-section">
      <h4 class="settings-title">页面</h4>
      <div class="form-row">
        <span class="field-label">硬件监控页</span>
        <label class="switch-row">
          <input
            type="checkbox"
            :checked="prefs.monitorVisible"
            @change="monitorChanged"
          />
          <span>{{ prefs.monitorVisible ? '已显示' : '已隐藏' }}</span>
        </label>
      </div>
      <p class="settings-note">
        默认隐藏：关闭时顶部不显示「硬件监控」入口，直接访问其地址也会回到流量页；
        后台的监控采样与历史数据仍会照常记录。
      </p>
    </section>

    <!-- 备份 -->
    <section v-else-if="section === 'backup'" class="settings-section">
      <h4 class="settings-title">自动备份策略</h4>
      <div class="form-row">
        <span class="field-label">备份周期</span>
        <select v-model="intervalHours" class="form-input">
          <option v-for="opt in INTERVAL_OPTIONS" :key="opt.hours" :value="opt.hours">{{ opt.label }}</option>
        </select>
      </div>
      <div class="form-row">
        <span class="field-label">保留份数</span>
        <input v-model.number="keepCount" class="form-input" type="number" min="1" max="50" />
        <span class="field-suffix">份（1～50）</span>
      </div>
      <div class="form-row">
        <span class="field-label">保留天数</span>
        <input v-model.number="keepDays" class="form-input" type="number" min="1" max="365" />
        <span class="field-suffix">天（1～365）</span>
      </div>
      <div class="form-actions">
        <button class="action" type="button" :disabled="busy" @click="saveSettings">保存设置</button>
        <button class="action" type="button" :disabled="busy" @click="makeBackup">立即备份</button>
      </div>
      <p v-if="lastRun" class="settings-note">上次自动备份：{{ formatDateTime(lastRun) }}</p>
      <p v-else-if="intervalHours > 0" class="settings-note">还没有执行过自动备份（服务启动后第一个检查点生成）。</p>

      <h4 class="settings-title">备份列表</h4>
      <ul class="backup-list">
        <li v-if="!backups.length" class="backup-empty">还没有备份。</li>
        <li v-for="item in backups" :key="item.name" class="backup-item">
          <div class="backup-meta">
            <span class="backup-name">{{ item.name }}</span>
            <span class="backup-time">{{ formatDateTime(item.created) }} · {{ formatBytes(item.size) }}</span>
          </div>
          <button class="action small" type="button" :disabled="busy" @click="doRestore(item.name)">恢复</button>
        </li>
      </ul>
    </section>

    <!-- 更新 -->
    <section v-else-if="section === 'update'" class="settings-section">
      <h4 class="settings-title">版本与更新</h4>
      <p class="settings-note">当前版本：<strong>{{ version || '未知' }}</strong></p>
      <div class="form-row">
        <span class="field-label">GitHub 仓库</span>
        <input
          v-model="repoInput"
          class="form-input repo-input"
          type="text"
          placeholder="owner/repo（也可粘贴仓库网址）"
        />
      </div>
      <div class="form-actions">
        <button class="action" type="button" :disabled="checking" @click="checkUpdate">
          {{ checking ? '正在检查…' : '检查更新' }}
        </button>
      </div>
      <p v-if="updateError" class="settings-note danger">{{ updateError }}</p>
      <div v-if="release" class="update-result">
        <p class="settings-note">
          最新版本：<strong>{{ latestVersion || '未知' }}</strong>
          <span v-if="hasUpdate" class="update-badge">可更新</span>
          <span v-else-if="latestVersion" class="update-badge ok">已是最新</span>
        </p>
        <pre v-if="release.body" class="update-notes">{{ release.body }}</pre>
        <a
          v-if="fpkAsset"
          class="action small update-download"
          :href="fpkAsset.browser_download_url"
          :download="fpkAsset.name"
        >下载 {{ fpkAsset.name }}（{{ formatBytes(fpkAsset.size) }}）</a>
        <p v-else class="settings-note">该 Release 没有 .fpk 附件，请到仓库发布页查看。</p>
        <p class="settings-note">
          安装方法：下载 fpk 后打开飞牛「应用中心 → 手动安装 → 从电脑上传」，选择该文件覆盖安装；
          数据目录不受影响。
        </p>
      </div>
    </section>

    <!-- 关于 -->
    <section v-else class="settings-section">
      <h4 class="settings-title">关于</h4>
      <p class="settings-note">应用：流量统计 (trafficstat) v{{ version || '?' }}</p>
      <p class="settings-note">采集模式：{{ collector.type || '未知' }} · 间隔 {{ collector.interval || '?' }}s</p>
      <p class="settings-note">统计网口：{{ (collector.ifaces || []).join(', ') || '未知' }}</p>
      <p class="settings-note">
        备份与硬件监控接口仅对经飞牛统一网关访问的已登录管理员开放；
        直接访问服务端口时这些功能会提示无权限。
      </p>
    </section>

    <div class="settings-hint">{{ hint }}</div>
  </section>
</template>
