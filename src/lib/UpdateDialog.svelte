<script>
  // Popup "Có bản cập nhật mới" (thay cho dải thông báo cũ): phiên bản đang dùng -> bản mới, ghi chú của bản đó theo ngôn
  // ngữ đang chọn, rồi Cập nhật ngay / Để sau / Bỏ qua bản này. Bấm "Cập nhật ngay" là xác nhận luôn (không hỏi lần nữa):
  // popup chuyển thành thanh tiến trình tải (4 px, kéo bằng transform) (có nút Huỷ tải) rồi "Đang cài…" (không đóng được).
  // Mở bằng updater.show (tự kiểm tra thấy bản mới) hoặc updater.open() (nút Cập nhật ở Có gì mới / Cài đặt → Thông tin).
  import { updater } from './update.svelte.js';
  import { fmtBytes } from './format.js';
  import { renderMarkdown } from './markdown.js';
  import { t, i18n } from './i18n.svelte.js';
  import { notesFor } from './changelog.js';
  import Glyph from './Glyph.svelte';

  const a = $derived(updater.avail);
  const open = $derived(updater.show && !!a);
  const idle = $derived(updater.phase === 'idle');
  // chỉ phần của ngôn ngữ đang chọn, bỏ phần chân dành cho trang GitHub
  const notesMd = $derived(notesFor(a?.notes, i18n.locale));
  const ratio = $derived(updater.phase === 'install' ? 1 : updater.total ? Math.min(1, updater.got / updater.total) : 0);
  const date = $derived(a?.date_ms ? new Date(a.date_ms).toLocaleDateString(i18n.intl, { dateStyle: 'medium' }) : '');

  let box = $state();
  let mainBtn = $state();
  // người dùng tự mở: focus nút chính; tự hiện: focus cả hộp, Space / Enter đang gõ dở không bấm nhầm. Đóng: trả focus về chỗ cũ
  let prevFocus = null;
  $effect(() => {
    if (open && mainBtn) {
      prevFocus = document.activeElement;
      (updater.byUser ? mainBtn : box).focus();
    } else if (!open && prevFocus) {
      const el = prevFocus;
      prevFocus = null;
      if (el.isConnected) el.focus({ preventScroll: true });
    }
  });
  function key(e) {
    if (!open) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      if (idle) updater.later();
    } else if (e.key === 'Tab' && box) {
      // giữ focus trong hộp thoại
      const nodes = [...box.querySelectorAll('button')];
      if (!nodes.length) return;
      let i = nodes.indexOf(document.activeElement);
      if (i < 0 && e.shiftKey) i = 0; // chưa focus gì: Shift+Tab -> nút cuối
      e.preventDefault();
      nodes[(i + (e.shiftKey ? -1 : 1) + nodes.length) % nodes.length]?.focus();
    }
  }
</script>

<svelte:window onkeydown={key} />

{#if open}
  <div class="modal-backdrop" role="presentation" onclick={() => idle && updater.later()}></div>
  <div class="modal upd" bind:this={box} tabindex="-1" role="dialog" aria-modal="true" aria-labelledby="upd-title">
    <div class="upd-head">
      <span class="upd-ico"><Glyph name="download" size={18} /></span>
      <div class="upd-titles">
        <h2 id="upd-title">{t('update.dlg.title')}</h2>
        <div class="upd-ver">
          <span class="upd-v" title={t('update.dlg.current')}>{a.current}</span>
          <Glyph name="chevronRight" size={10} />
          <span class="upd-v new" title={t('update.dlg.new')}>{a.version}</span>
          {#if date}<span class="faint small">· {date}</span>{/if}
        </div>
      </div>
    </div>

    {#if notesMd}
      <div class="upd-lbl">{t('update.dlg.whats_new')}</div>
      <div class="upd-notes md">{@html renderMarkdown(notesMd)}</div>
    {/if}

    {#if idle}
      <div class="upd-note small muted">{t('update.dlg.note')}</div>
      <div class="modal-actions upd-actions">
        <button type="button" class="link-btn small" onclick={() => updater.skip()}>{t('update.btn.skip')}</button>
        <span class="grow"></span>
        <button type="button" class="btn" onclick={() => updater.later()}>{t('update.btn.later')}</button>
        <button type="button" class="btn primary" bind:this={mainBtn} onclick={() => updater.install()}><Glyph name="download" size={12} /> {t('update.dlg.install')}</button>
      </div>
    {:else}
      <div class="upd-prog" role="status" aria-live="polite">
        <span class="cp-track" aria-hidden="true"><span class="cp-fill" style="transform:scaleX({ratio})"></span></span>
        <span class="small">
          {#if updater.phase === 'install'}
            {t('update.bar.installing', { v: a.version })}
          {:else if updater.total}
            {t('update.bar.downloading', { got: fmtBytes(updater.got), total: fmtBytes(updater.total) })} · {Math.round(ratio * 100)} %
          {:else}
            {t('update.bar.downloading_unknown', { got: fmtBytes(updater.got) })}
          {/if}
        </span>
      </div>
      {#if updater.phase === 'download'}
        <div class="modal-actions"><button type="button" class="btn" onclick={() => updater.cancel()}>{t('update.btn.cancel')}</button></div>
      {/if}
    {/if}
  </div>
{/if}
