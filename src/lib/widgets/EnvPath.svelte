<script>
  // Sức khoẻ của Path (biến môi trường): số mục, mục không còn tồn tại, mục trùng / thừa. Đọc registry ~6 ms khi hiện.
  import { onMount } from 'svelte';
  import { env } from '../env.svelte.js';
  import { store } from '../store.svelte.js';
  import { ai } from '../ai.svelte.js';
  import { fmtInt } from '../format.js';
  import { t } from '../i18n.svelte.js';
  import Glyph from '../Glyph.svelte';
  import Widget from './Widget.svelte';

  onMount(() => env.ensure());
  const paths = $derived(env.vars.filter((v) => v.name.toLowerCase() === 'path'));
  const entries = $derived(paths.reduce((n, v) => n + v.entries.length, 0));
  const missing = $derived(paths.reduce((n, v) => n + v.entries.filter((e) => e.exists === false).length, 0));
  const dup = $derived(paths.reduce((n, v) => n + v.entries.filter((e) => e.dup || e.other).length, 0));
  function tidy() {
    store.page = 'env';
    ai.askEnv(t('ai.ask.env_clean'));
  }
</script>

<Widget title={t('dash.w.env.name')} nav="env" onopen={() => (store.page = 'env')} openTip={t('dash.open_page', { page: t('shell.nav.env') })}>
  {#if !env.loaded}
    <div class="placeholder">{#each Array(2) as _, i (i)}<span class="sk" style="width:{80 - i * 20}%"></span>{/each}</div>
  {:else}
    <div class="wg-big"><b class:warn-text={missing + dup > 0}>{fmtInt(missing + dup)}</b><span class="muted small">{t('dash.env.issues', { count: missing + dup })}</span></div>
    <div class="muted small ellipsis">{t('dash.env.detail', { n: fmtInt(entries), missing: fmtInt(missing), dup: fmtInt(dup) })}</div>
    {#if missing + dup > 0}
      <div class="wg-actions"><button type="button" class="btn sm" onclick={tidy}><Glyph name="chat" size={12} /> {t('env.ov.ai_clean')}</button></div>
    {/if}
  {/if}
</Widget>
