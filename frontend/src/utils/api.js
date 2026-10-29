// 涓?Rust 鍚庣绾﹀畾鐨勬帴鍙ｅ皝瑁呫€傜鐞嗘帴鍙ｅ湪鏈櫥褰曠鐞嗗憳鏃朵細杩斿洖 403銆?
async function request(url, options) {
  const res = await fetch(url, { cache: 'no-store', ...(options || {}) });
  let data = null;
  try {
    data = await res.json();
  } catch {
    data = null;
  }
  if (!res.ok) {
    const error = new Error((data && data.error) || ('HTTP ' + res.status));
    error.status = res.status;
    throw error;
  }
  return data;
}

export function fetchOverview(nic) {
  return request('api/overview?nic=' + encodeURIComponent(nic || 'all'));
}

export function fetchReport(view, nic, limit) {
  const params = new URLSearchParams({
    view: view,
    nic: nic || 'all',
    limit: String(limit || ''),
  });
  return request('api/report?' + params.toString());
}

export function fetchMonitorLive() {
  return request('api/monitor/live');
}

export function fetchMonitorHistory(span) {
  return request('api/monitor/history?span=' + encodeURIComponent(span));
}

export function fetchBackups() {
  return request('api/admin/backups');
}

export function createBackup() {
  return request('api/admin/backup', { method: 'POST' });
}

export function restoreBackup(name) {
  return request('api/admin/restore', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ name }),
  });
}

export function fetchSettings() {
  return request('api/admin/settings');
}

export function updateSettings(payload) {
  return request('api/admin/settings', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  });
}

export function monitorCsvUrl(span) {
  return 'api/monitor/export.csv?span=' + encodeURIComponent(span);
}
