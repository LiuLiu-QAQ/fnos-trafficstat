// 流量数值统一以 byte 存储，显示时在这里换算成 B/KB/MB/GB/TB。

const KB = 1024;
const MB = KB * 1024;
const GB = MB * 1024;
const TB = GB * 1024;

export function formatBytes(input) {
  const value = Number(input) || 0;
  if (value >= TB) return (value / TB).toFixed(2) + 'TB';
  if (value >= 10 * GB) return (value / GB).toFixed(1) + 'GB';
  if (value >= GB) return (value / GB).toFixed(2) + 'GB';
  if (value >= 10 * MB) return Math.round(value / MB) + 'MB';
  if (value >= MB) return (value / MB).toFixed(1) + 'MB';
  if (value >= 10 * KB) return Math.round(value / KB) + 'KB';
  if (value >= KB) return (value / KB).toFixed(1) + 'KB';
  return value + 'B';
}

// 硬件指标各自带单位（°C / % / W / MHz），不支持时显示「不支持」。
export function formatReading(entry) {
  if (!entry || !entry.available || entry.value === null || entry.value === undefined) {
    return { text: '不支持', cls: 'unsupported' };
  }
  const value = Number(entry.value);
  const unit = entry.unit || '';
  if (unit === '%') return { text: value.toFixed(1) + '%', cls: 'ok' };
  if (unit === 'MHz') return { text: Math.round(value) + ' MHz', cls: 'ok' };
  if (unit === 'W') return { text: value.toFixed(2) + ' W', cls: 'ok' };
  if (unit === '°C') return { text: value.toFixed(1) + ' °C', cls: 'ok' };
  return { text: value + (unit ? ' ' + unit : ''), cls: 'ok' };
}

export function formatDateTime(timestamp) {
  return new Date(timestamp * 1000).toLocaleString('zh-CN', { hour12: false });
}

export function formatTime(timestamp) {
  return new Date(timestamp * 1000).toLocaleTimeString('zh-CN', { hour12: false });
}
