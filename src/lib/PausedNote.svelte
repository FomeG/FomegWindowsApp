<script>
  // "Đang tạm dừng cập nhật · Tiếp tục": số liệu của trang chỉ là lần đọc gần nhất. Không tạm dừng thì không vẽ gì.
  import { sys } from './sys.svelte.js';
  import { prefs } from './prefs.svelte.js';
  import { t } from './i18n.svelte.js';
  let { bare = false } = $props(); // không đứng sau câu nào: bỏ dấu chấm giữa
</script>

{#if prefs.interval === 0}
  <span class="nowrap">{bare ? '' : '· '}{t('shell.status.paused')} <button type="button" class="link-btn small" onclick={() => sys.resume()}>{t('shell.status.resume')}</button></span>
{/if}
