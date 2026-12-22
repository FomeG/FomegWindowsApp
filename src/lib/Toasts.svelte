<script>
  import { toasts } from './toasts.svelte.js';
  import Icon from './Icon.svelte';
  import Glyph from './Glyph.svelte';
  import { t } from './i18n.svelte.js';
  import { admin } from './admin.svelte.js';
  const ICON = { success: 'check', error: 'alert', warn: 'alert', info: 'info' };
</script>

<div class="toasts" aria-live="polite">
  {#each toasts.list as toast (toast.id)}
    <div class="toast t-{toast.kind}" role={toast.kind === 'error' ? 'alert' : 'status'}>
      <span class="t-icon"><Icon name={ICON[toast.kind]} size={16} /></span>
      <div class="t-body">
        <div class="t-title">{toast.title}</div>
        {#if toast.details?.length}
          {#if toast.details.length === 1}
            <div class="t-detail">{toast.details[0]}</div>
          {:else}
            <details>
              <summary>{t('shell.toast.details', { n: toast.details.length })}</summary>
              <ul>
                {#each toast.details as d, i (i)}<li>{d}</li>{/each}
              </ul>
            </details>
          {/if}
        {/if}
        {#if toast.action}
          <button type="button" class="btn xs t-act" onclick={() => { const { run } = toast.action; toasts.dismiss(toast.id); run(); }}>{toast.action.label}</button>
        {/if}
        {#if admin.helps(toast.title) || toast.details?.some((d) => admin.helps(d))}
          <button type="button" class="btn xs t-act" disabled={admin.busy} onclick={() => admin.relaunch()}><Glyph name="admin" size={11} /> {t('shell.admin.relaunch')}</button>
        {/if}
      </div>
      <button type="button" class="icon-btn xs" aria-label={t('shell.toast.close')} title={t('shell.close')} onclick={() => toasts.dismiss(toast.id)}>
        <Icon name="close" size={13} />
      </button>
    </div>
  {/each}
</div>
