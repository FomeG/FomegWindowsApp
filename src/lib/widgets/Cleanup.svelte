<script>
  // Dọn nhanh: tệp tạm + rác hệ thống AN TOÀN (các mục cố định của trang Dọn dẹp, không gồm cache ứng dụng, cập nhật
  // Windows hay Thùng rác). Nút mở popup xem lại dùng chung (ActionReview, loại `don_dep`): quét nếu chưa quét, liệt kê
  // từng mục kèm dung lượng, tích sẵn các mục trang Dọn dẹp chọn sẵn -> người dùng xem, chọn và xác nhận rồi mới xoá.
  // Không tự quét khi mở app (quét đọc ổ đĩa ~1 s): chỉ hiện số liệu khi đã có lần quét trong phiên này.
  import { cleanup } from '../cleanup.svelte.js';
  import { store } from '../store.svelte.js';
  import { ai } from '../ai.svelte.js';
  import { fmtBytes, fmtInt } from '../format.js';
  import { t } from '../i18n.svelte.js';
  import Glyph from '../Glyph.svelte';
  import Widget from './Widget.svelte';

  const QUICK_IDS = ['user_temp', 'windows_temp', 'error_reports', 'crash_dumps', 'delivery_opt', 'shader_cache', 'inet_cache'];

  const items = $derived(cleanup.items.filter((it) => QUICK_IDS.includes(it.id) && !(it.error && !it.paths.length)));
  const preset = $derived(items.filter((it) => it.default_on));
  const bytes = $derived(preset.reduce((n, it) => n + cleanup.freeable(it), 0));
  const allBytes = $derived(items.reduce((n, it) => n + cleanup.freeable(it), 0));
  const pending = $derived(items.some((it) => it.pending));
  const busy = $derived(!!cleanup.phase);

  function quick() {
    // `preset`: popup tích sẵn theo lựa chọn mặc định của trang Dọn dẹp thay vì tích hết
    ai.review = { kind: 'don_dep', quick: true, items: QUICK_IDS.map((id) => ({ key: id, label: id, reason: '', preset: true })) };
  }
</script>

<Widget title={t('dash.w.cleanup.name')} nav="cleanup" onopen={() => (store.page = 'cleanup')} openTip={t('dash.open_page', { page: t('shell.nav.cleanup') })}>
  {#if cleanup.phase === 'scan'}
    <div class="wg-big"><span class="spin sm"></span> <span class="muted">{t('dash.clean.scanning')}</span></div>
  {:else if !cleanup.scanId}
    <p class="muted small wg-note">{t('dash.clean.intro')}</p>
  {:else}
    <div class="wg-big"><b>{pending && !bytes ? '–' : (pending ? '≥ ' : '') + fmtBytes(bytes)}</b><span class="muted small">{t('dash.clean.safe_now')}</span></div>
    <div class="muted small ellipsis" title={t('dash.clean.more_tip')}>{t('dash.clean.more', { n: fmtInt(items.length), size: fmtBytes(allBytes) })}</div>
  {/if}
  <div class="wg-actions">
    <button type="button" class="btn sm primary" disabled={busy} onclick={quick}><Glyph name="delete" size={12} /> {cleanup.scanId ? t('dash.clean.quick') : t('dash.clean.scan_quick')}</button>
    {#if cleanup.scanId}<button type="button" class="btn sm ghost" disabled={busy} onclick={() => cleanup.scan()} title={t('cleanup.rescan_tip')}><Glyph name="refresh" size={11} /> {t('cleanup.rescan')}</button>{/if}
  </div>
</Widget>
