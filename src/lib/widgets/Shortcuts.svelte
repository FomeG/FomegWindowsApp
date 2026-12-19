<script>
  // Lối tắt do người dùng tự chọn từ một danh sách CÓ SẴN (trang của app, công cụ Windows, thao tác nhanh) – không chạy
  // lệnh tuỳ ý. Nút bút chì mở danh sách để tích / bỏ; lựa chọn lưu trong `dash:shortcuts`.
  import * as api from '../api.js';
  import { store } from '../store.svelte.js';
  import { ai } from '../ai.svelte.js';
  import { toasts } from '../toasts.svelte.js';
  import { loadPref, savePref } from '../prefs.svelte.js';
  import { errText } from '../format.js';
  import { t } from '../i18n.svelte.js';
  import Glyph from '../Glyph.svelte';
  import NavIcon from '../NavIcon.svelte';
  import Widget from './Widget.svelte';

  const PAGES = ['processes', 'performance', 'apps', 'startup', 'services', 'ports', 'disk', 'cleanup', 'env', 'settings'];
  const TOOLS = ['services', 'tasks', 'startup_folder'];
  const ACTIONS = { rescan: ['refresh', () => store.scan()], ai: ['chat', () => ai.toggle(true)] };
  /** id -> { label, nav?, glyph?, run } */
  const CATALOG = $derived([
    ...PAGES.map((p) => ({ id: p, label: t(`shell.nav.${p}`), nav: p, run: () => (store.page = p) })),
    ...TOOLS.map((n) => ({ id: `tool:${n}`, label: t(`dash.short.tool.${n}`), glyph: 'open', run: () => api.openTool(n).catch((e) => toasts.error(t('dash.short.failed'), [errText(e)])) })),
    ...Object.entries(ACTIONS).map(([k, [glyph, run]]) => ({ id: `act:${k}`, label: t(`dash.short.act.${k}`), glyph, run })),
  ]);
  const DEFAULT = ['processes', 'cleanup', 'disk', 'env', 'tool:services', 'tool:tasks'];

  let picked = $state(loadPref('dash:shortcuts', DEFAULT));
  let editing = $state(false);
  const shown = $derived(CATALOG.filter((c) => picked.includes(c.id)));
  function toggle(id) {
    // giữ thứ tự của danh mục
    const next = picked.includes(id) ? picked.filter((x) => x !== id) : [...picked, id];
    picked = CATALOG.map((c) => c.id).filter((x) => next.includes(x));
    savePref('dash:shortcuts', picked);
  }
</script>

<Widget title={t('dash.w.shortcuts.name')} glyph="apps">
  {#snippet head()}
    <button type="button" class="btn ghost sm icon-only" class:active={editing} aria-pressed={editing} onclick={() => (editing = !editing)} title={t('dash.short.edit')} aria-label={t('dash.short.edit')}><Glyph name={editing ? 'check' : 'edit'} size={11} /></button>
  {/snippet}
  {#if editing}
    <div class="chips wg-short">
      {#each CATALOG as c (c.id)}
        <button type="button" class="chip" class:active={picked.includes(c.id)} aria-pressed={picked.includes(c.id)} onclick={() => toggle(c.id)}>
          {#if c.nav}<NavIcon name={c.nav} size={13} />{:else}<Glyph name={c.glyph} size={11} />{/if} {c.label}
        </button>
      {/each}
    </div>
    <div class="faint small">{t('dash.short.edit_hint')}</div>
  {:else if !shown.length}
    <p class="muted small wg-note">{t('dash.short.empty')}</p>
  {:else}
    <div class="wg-short-grid">
      {#each shown as c (c.id)}
        <button type="button" class="btn sm wg-short-btn" onclick={c.run} title={c.label}>
          {#if c.nav}<NavIcon name={c.nav} size={14} />{:else}<Glyph name={c.glyph} size={12} />{/if} <span class="ellipsis">{c.label}</span>
        </button>
      {/each}
    </div>
  {/if}
</Widget>
