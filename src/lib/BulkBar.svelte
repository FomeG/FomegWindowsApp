<script>
  // Thanh thao tác hàng loạt nổi ở dưới khi đã chọn ≥ 2 mục (1 mục thì dùng nút trong ngăn chi tiết).
  // hidden: bao nhiêu mục đã chọn đang bị bộ lọc / ô tìm ẩn (thao tác vẫn áp dụng cho chúng).
  import { t } from './i18n.svelte.js';
  import { fmtInt } from './format.js';
  let { count, hidden = 0, children, onclear } = $props();
</script>

{#if count > 1}
  <div class="bulkbar" role="toolbar" aria-label={t('shell.bulk.bar')}>
    <span class="bulk-count">{t('shell.bulk.selected')} <b>{count}</b>{#if hidden}<span class="small warn-text" title={t('shell.hidden.tip')}>{' · '}{t('shell.hidden.n', { count: hidden, n: fmtInt(hidden) })}</span>{/if}</span>
    <span class="sep"></span>
    {@render children()}
    <span class="sep"></span>
    <button type="button" class="btn ghost" onclick={onclear}>{t('shell.bulk.clear')}</button>
  </div>
{/if}
