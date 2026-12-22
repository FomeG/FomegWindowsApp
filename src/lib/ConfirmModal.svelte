<script>
  import { store } from './store.svelte.js';
  import { t } from './i18n.svelte.js';
  import { fmtInt } from './format.js';
  import Glyph from './Glyph.svelte';
  const SHOWN = 6;
  let cancelBtn = $state();
  let box = $state();
  const c = $derived(store.confirmState);
  // mục đang bị bộ lọc / ô tìm ẩn lên đầu: đó là những mục người dùng chưa nhìn thấy
  const items = $derived((c?.items || []).slice().sort((a, b) => !!b.hidden - !!a.hidden));
  const hidden = $derived(items.reduce((n, x) => n + (x.hidden ? 1 : 0), 0));
  // focus nút Huỷ khi mở; trả focus về chỗ cũ khi đóng
  let prevFocus = null;
  $effect(() => {
    if (c && cancelBtn) {
      prevFocus = document.activeElement;
      cancelBtn.focus();
    } else if (!c && prevFocus) {
      const el = prevFocus;
      prevFocus = null;
      if (el.isConnected) el.focus({ preventScroll: true });
    }
  });
  function key(e) {
    if (!c) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      c.resolve(false);
    } else if (e.key === 'Tab' && box) {
      // giữ focus trong hộp thoại
      const nodes = [...box.querySelectorAll('button, input')];
      const i = nodes.indexOf(document.activeElement);
      e.preventDefault();
      nodes[(i + (e.shiftKey ? -1 : 1) + nodes.length) % nodes.length]?.focus();
    }
  }
</script>

<svelte:window onkeydown={key} />

{#if c}
  <div class="modal-backdrop" role="presentation" onclick={() => c.resolve(false)}></div>
  <div class="modal" bind:this={box} role="alertdialog" aria-modal="true" aria-labelledby="modal-title" aria-describedby={items.length ? 'modal-msg modal-items' : 'modal-msg'}>
    <h2 id="modal-title">{c.title || t('shell.confirm.title')}</h2>
    <!-- message / okLabel có thể là hàm của ô tích (chữ đổi ngay khi tích) -->
    <p id="modal-msg" style="white-space: pre-line; overflow-wrap: anywhere">{typeof c.message === 'function' ? c.message(c.checked) : c.message}</p>
    {#if items.length}
      <div id="modal-items" class="modal-items small">
        {#if hidden}<div class="warn-text">{t('shell.confirm.hidden', { count: hidden, n: fmtInt(hidden) })}</div>{/if}
        <ul>
          {#each items.slice(0, SHOWN) as x, i (i)}
            <li>
              <span class="ellipsis" title={x.label}>{x.label}</span>
              {#if x.tag}<span class="tag">{x.tag}</span>{/if}
              {#if x.hidden}<span class="tag">{t('shell.confirm.hidden_tag')}</span>{/if}
              {#if x.side}<span class="modal-side mono muted">{x.side}</span>{/if}
            </li>
          {/each}
        </ul>
        {#if items.length > SHOWN}<div class="muted">{t('shell.confirm.more', { count: items.length - SHOWN, n: fmtInt(items.length - SHOWN) })}</div>{/if}
      </div>
    {/if}
    {#if c.checkLabel}
      <label class="check modal-check" class:danger={c.checkDanger && c.checked}><input type="checkbox" bind:checked={c.checked} /> {c.checkLabel}</label>
      {#if c.checked && c.checkWarn}<p class="small warn-text modal-warn"><Glyph name="warning" size={12} /> {c.checkWarn}</p>{/if}
    {/if}
    <div class="modal-actions">
      <button type="button" class="btn {c.danger ? 'danger solid' : 'primary'}" onclick={() => c.resolve(true)}>{(typeof c.okLabel === 'function' ? c.okLabel(c.checked) : c.okLabel) || t('shell.confirm.ok')}</button>
      <button type="button" class="btn" bind:this={cancelBtn} onclick={() => c.resolve(false)}>{c.cancelLabel || t('shell.cancel')}</button>
    </div>
  </div>
{/if}
