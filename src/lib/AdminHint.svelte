<script>
  // Câu nhắc nhẹ "việc này cần quyền Admin" + nút mở lại; app đang có quyền Admin thì không vẽ gì.
  // Ở dòng đếm: <AdminHint text={t('…')} />. Sau một câu có sẵn: <AdminHint /> (chỉ có nút).
  import { admin } from './admin.svelte.js';
  import { t } from './i18n.svelte.js';
  let { text = '' } = $props();
</script>

{#if admin.needed}
  {#if text}· {text}{/if}
  <button type="button" class="link-btn small nowrap" disabled={admin.busy} onclick={() => admin.relaunch()}>{t('shell.admin.relaunch')}</button>
{/if}
