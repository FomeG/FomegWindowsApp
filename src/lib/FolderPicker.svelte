<script>
  // Hộp chọn thư mục của app (folderPick.svelte.js nói vì sao không dùng hộp của Windows ở cửa sổ quyền Admin).
  // Bấm một thư mục là mở nó; "Chọn thư mục này" lấy thư mục đang mở. Ô đường dẫn gõ được, Enter để tới.
  import * as api from './api.js';
  import { folderPick } from './folderPick.svelte.js';
  import { errText } from './format.js';
  import { t } from './i18n.svelte.js';
  import Glyph from './Glyph.svelte';

  /** thư mục đang mở; '' = danh sách ổ đĩa */
  let cur = $state('');
  let parent = $state('');
  let text = $state('');
  let rows = $state.raw([]);
  let error = $state('');
  let busy = $state(false);
  let box = $state();
  let input = $state();
  let turn = 0;
  const back = document.activeElement;

  const byName = (a, b) => a.label.localeCompare(b.label, undefined, { numeric: true, sensitivity: 'base' });
  async function go(path) {
    const my = ++turn;
    busy = true;
    error = '';
    try {
      let next;
      if (path) {
        const r = await api.fsDirs(path);
        next = { cur: r.path, parent: r.parent ?? '', rows: r.dirs.map((d) => ({ path: r.path.replace(/\\$/, '') + '\\' + d, label: d })).sort(byName) };
      } else {
        // ổ mạng có thẻ riêng ở trang Ổ cứng; cửa sổ quyền Admin không thấy chữ ổ của chúng
        const drives = (await api.duDrives()).filter((d) => d.ready && d.kind !== 'network');
        next = { cur: '', parent: '', rows: drives.map((d) => ({ path: d.root, label: d.label ? `${d.letter} ${d.label}` : d.letter })) };
      }
      if (my !== turn) return;
      ({ cur, parent, rows } = next);
      text = cur;
    } catch (e) {
      if (my === turn) error = errText(e);
    } finally {
      if (my === turn) busy = false;
    }
  }
  $effect(() => {
    go('');
    input?.focus();
    return () => back?.isConnected && back.focus({ preventScroll: true });
  });

  // đã gõ một đường dẫn khác mà chưa Enter: tới đó trước, không đọc được thì ở lại để xem lỗi
  async function choose() {
    const typed = text.trim();
    if (typed && typed !== cur) await go(typed);
    if (!error && cur) folderPick.done(cur);
  }

  function key(e) {
    if (e.key === 'Escape') {
      e.preventDefault();
      folderPick.done();
    } else if (e.key === 'Tab' && box) {
      const nodes = [...box.querySelectorAll('button:not(:disabled), input')];
      const i = nodes.indexOf(document.activeElement);
      e.preventDefault();
      nodes[(i + (e.shiftKey ? -1 : 1) + nodes.length) % nodes.length]?.focus();
    }
  }
  // danh sách: mũi tên lên / xuống đi từng dòng, Backspace về thư mục chứa
  function listKey(e) {
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (step) {
      e.preventDefault();
      const nodes = [...e.currentTarget.querySelectorAll('button')];
      nodes[Math.max(0, Math.min(nodes.length - 1, nodes.indexOf(document.activeElement) + step))]?.focus();
    } else if (e.key === 'Backspace' && cur) {
      e.preventDefault();
      go(parent);
    }
  }
</script>

<svelte:window onkeydown={key} />

<div class="modal-backdrop" role="presentation" onclick={() => folderPick.done()}></div>
<div class="modal pick" bind:this={box} role="dialog" aria-modal="true" aria-labelledby="pick-title">
  <h2 id="pick-title">{t('shell.pick.title')}</h2>
  <form class="pick-path" onsubmit={(e) => { e.preventDefault(); go(text.trim()); }}>
    <button type="button" class="btn icon-only" onclick={() => go(parent)} disabled={!cur || busy} title={t('shell.pick.up')} aria-label={t('shell.pick.up')}><Glyph name="chevronUp" size={11} /></button>
    <input class="inp mono" bind:this={input} bind:value={text} placeholder={t('shell.pick.path')} aria-label={t('shell.pick.path')} spellcheck="false" autocomplete="off" />
  </form>
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -- phím mũi tên chỉ chuyển giữa các nút bên trong -->
  <ul class="pick-list" aria-label={t('shell.pick.list')} aria-busy={busy} onkeydown={listKey}>
    {#each rows as r (r.path)}
      <li><button type="button" onclick={() => go(r.path)} title={r.path}><Glyph name={cur ? 'folder' : 'disk'} size={13} /> <span class="ellipsis">{r.label}</span></button></li>
    {:else}
      {#if !busy}<li class="muted small pick-empty">{t('shell.pick.empty')}</li>{/if}
    {/each}
  </ul>
  {#if error}<p class="small warn-text pick-err" role="alert"><Glyph name="warning" size={12} /> {error}</p>{/if}
  <div class="modal-actions">
    <button type="button" class="btn primary" disabled={busy || (!cur && !text.trim())} onclick={choose}>{t('shell.pick.ok')}</button>
    <button type="button" class="btn" onclick={() => folderPick.done()}>{t('shell.cancel')}</button>
  </div>
</div>

<style>
  .pick { width: 520px; display: flex; flex-direction: column; gap: 10px; max-height: calc(100% - 40px); }
  .pick-path { display: flex; gap: 6px; }
  .pick-path .inp { flex: 1; min-width: 0; }
  .pick-list { list-style: none; margin: 0; padding: 4px; height: 300px; flex: 0 1 auto; min-height: 90px; overflow-y: auto; background: var(--panel-2); border: 1px solid var(--border); border-radius: 8px; }
  .pick-list button { display: flex; align-items: center; gap: 8px; width: 100%; min-width: 0; height: 26px; padding: 0 8px; border: 0; border-radius: 5px; background: none; color: var(--text); font: inherit; text-align: left; }
  .pick-list button:hover { background: var(--row-hover); }
  .pick-list button:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
  .pick-empty { padding: 8px; }
  .modal .pick-err { margin: 0; }
</style>
