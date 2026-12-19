// Widget của trang Tổng quan: danh mục + bố cục người dùng tự sắp (thêm / bỏ / đổi thứ tự / đổi cỡ).
//
// - Mỗi widget: component, icon, các cỡ cho phép (s = 1/4 hàng, m = 1/2 hàng, l = cả hàng) và cỡ mặc định.
//   Tên / mô tả: `dash.w.<id>.name` / `dash.w.<id>.desc`.
// - Bố cục = mảng CÓ THỨ TỰ [{ id, size }] lưu trong `dash:layout`; mỗi widget tối đa một lần. Lưới tự xuống hàng theo
//   thứ tự đó (không kéo thả tự do).
// - Hiệu năng: widget chỉ đọc store sẵn có (sys, store, cleanup, env) hoặc gọi một lệnh rẻ MỘT lần khi được gắn
//   (du_drives ~1 ms, ports_list ~2 ms, env_list ~6 ms); không widget nào tự hỏi backend định kỳ. Widget không nằm
//   trong bố cục thì không được gắn nên không làm gì.
// - Thêm widget: viết component trong widgets/, khai báo ở WIDGETS, thêm tên + mô tả vào i18n (dash.js).
import { loadPref, savePref } from './prefs.svelte.js';
import Resources from './widgets/Resources.svelte';
import Counts from './widgets/Counts.svelte';
import Cleanup from './widgets/Cleanup.svelte';
import Startup from './widgets/Startup.svelte';
import Procs from './widgets/Procs.svelte';
import Drives from './widgets/Drives.svelte';
import AskAi from './widgets/AskAi.svelte';
import EnvPath from './widgets/EnvPath.svelte';
import Ports from './widgets/Ports.svelte';
import Shortcuts from './widgets/Shortcuts.svelte';

export const SIZES = ['s', 'm', 'l'];

export const WIDGETS = {
  resources: { comp: Resources, nav: 'performance', sizes: ['l'], size: 'l' },
  cleanup: { comp: Cleanup, nav: 'cleanup', sizes: ['s', 'm'], size: 's' },
  drives: { comp: Drives, nav: 'disk', sizes: ['s', 'm'], size: 's' },
  ai: { comp: AskAi, glyph: 'chat', sizes: ['m', 'l'], size: 'm' },
  startup: { comp: Startup, nav: 'startup', sizes: ['m', 'l'], size: 'm' },
  procs: { comp: Procs, nav: 'processes', sizes: ['m', 'l'], size: 'm' },
  counts: { comp: Counts, nav: 'services', sizes: ['m', 'l'], size: 'l' },
  env: { comp: EnvPath, nav: 'env', sizes: ['s', 'm'], size: 's' },
  ports: { comp: Ports, nav: 'ports', sizes: ['s', 'm'], size: 's' },
  shortcuts: { comp: Shortcuts, glyph: 'apps', sizes: ['m', 'l'], size: 'm' },
};

/** Bố cục lần đầu: tài nguyên, hàng thao tác nhanh, hai danh sách nặng nhất, ba con số. */
export const DEFAULT_LAYOUT = ['resources', 'cleanup', 'drives', 'ai', 'startup', 'procs', 'counts'].map((id) => ({ id, size: WIDGETS[id].size }));

/** Bỏ mục lạ / trùng, sửa cỡ không hợp lệ (bố cục cũ sau khi đổi danh mục). */
export function cleanLayout(list) {
  const seen = new Set();
  const out = [];
  for (const w of Array.isArray(list) ? list : []) {
    const def = WIDGETS[w?.id];
    if (!def || seen.has(w.id)) continue;
    seen.add(w.id);
    out.push({ id: w.id, size: def.sizes.includes(w.size) ? w.size : def.size });
  }
  return out;
}

export function loadLayout() {
  const saved = loadPref('dash:layout', null);
  // chưa từng lưu -> mặc định; đã lưu (kể cả rỗng: người dùng bỏ hết) -> giữ
  return saved == null ? DEFAULT_LAYOUT.map((w) => ({ ...w })) : cleanLayout(saved);
}

export function saveLayout(list) {
  savePref('dash:layout', cleanLayout(list));
}
