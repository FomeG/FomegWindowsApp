<script>
  // "Mở an toàn" (core/start_guard.rs): lần trước app tắt đột ngột khi vừa mở. Chưa trang nào được vẽ, chưa quét gì; app chỉ kiểm tra bản
  // mới để người dùng luôn nhận được bản sửa lỗi. onopen = mở như bình thường.
  import * as api from './api.js';
  import { updater } from './update.svelte.js';
  import { toasts } from './toasts.svelte.js';
  import { errText } from './format.js';
  import { t } from './i18n.svelte.js';
  import Glyph from './Glyph.svelte';

  let { onopen } = $props();
  let main = $state();
  $effect(() => main?.focus());

  const status = $derived.by(() => {
    if (updater.checking) return t('shell.safe.checking');
    if (updater.error) return t('shell.safe.failed', { error: updater.error });
    if (updater.avail) return t('shell.safe.found', { v: updater.avail.version });
    return updater.lastCheck ? t('shell.safe.latest', { v: updater.info?.version ?? '' }) : '';
  });
  async function log() {
    try { await api.openLog(); } catch (e) { toasts.error(t('shell.safe.log_failed'), [errText(e)]); }
  }
</script>

<main class="safe">
  <div class="safe-card">
    <span class="safe-ico"><Glyph name="warning" size={20} /></span>
    <h1>{t('shell.safe.title')}</h1>
    <p>{t('shell.safe.text')}</p>
    <p class="safe-status" role="status">
      {#if updater.checking}<span class="spin sm"></span>{/if}
      <span>{status}</span>
    </p>
    <div class="safe-acts">
      <button type="button" class="btn primary" bind:this={main} onclick={onopen}>{t('shell.safe.open')}</button>
      {#if updater.avail}
        <button type="button" class="btn" onclick={() => updater.open()}><Glyph name="download" size={12} /> {t('shell.safe.see', { v: updater.avail.version })}</button>
      {:else if updater.info?.enabled}
        <button type="button" class="btn" disabled={updater.checking} onclick={() => updater.check({ manual: true })}>{t('shell.safe.check')}</button>
      {/if}
      <button type="button" class="btn" onclick={log}>{t('shell.safe.log')}</button>
    </div>
    <p class="faint small">{t('shell.safe.hint')}</p>
  </div>
</main>

<style>
  .safe { height: 100vh; display: flex; overflow: auto; padding: 24px; background: var(--bg); }
  .safe-card { margin: auto; max-width: 520px; padding: 24px; background: var(--panel); border: 1px solid var(--border); border-radius: 8px; }
  .safe-ico { color: var(--orange); }
  h1 { margin: 8px 0 6px; font-size: 17px; font-weight: 600; }
  p { margin: 0 0 10px; line-height: 1.5; }
  .safe-status { display: flex; align-items: center; gap: 8px; min-height: 20px; color: var(--muted); }
  .safe-acts { display: flex; flex-wrap: wrap; gap: 8px; margin: 14px 0; }
  .safe-card p:last-child { margin: 0; }
</style>
