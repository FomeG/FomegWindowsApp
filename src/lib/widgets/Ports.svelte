<script>
  // Cổng đang nghe: đọc MỘT lần khi widget hiện (ports_list ~2 ms), không tự làm mới; nút nhỏ để đọc lại.
  import { onMount } from 'svelte';
  import * as api from '../api.js';
  import { store } from '../store.svelte.js';
  import { errText, fmtInt } from '../format.js';
  import { t } from '../i18n.svelte.js';
  import Glyph from '../Glyph.svelte';
  import Widget from './Widget.svelte';

  let uses = $state.raw(null);
  let busy = $state(false);
  let err = $state('');
  async function load() {
    if (busy) return;
    busy = true;
    try {
      uses = (await api.portsList(false))?.uses || [];
      err = '';
    } catch (e) {
      err = errText(e);
    } finally {
      busy = false;
    }
  }
  onMount(load);
  const tcp = $derived(new Set((uses || []).filter((u) => u.proto === 'tcp').map((u) => u.port)));
  const open = $derived(new Set((uses || []).filter((u) => u.proto === 'tcp' && u.reach === 'all').map((u) => u.port)));
</script>

<Widget title={t('dash.w.ports.name')} nav="ports" onopen={() => (store.page = 'ports')} openTip={t('dash.open_page', { page: t('shell.nav.ports') })}>
  {#snippet head()}
    <button type="button" class="btn ghost sm icon-only" onclick={load} disabled={busy} title={t('dash.ports.reload')} aria-label={t('dash.ports.reload')}><Glyph name="refresh" size={11} /></button>
  {/snippet}
  {#if err}
    <div class="small warn-text">{err}</div>
  {:else if !uses}
    <div class="placeholder">{#each Array(2) as _, i (i)}<span class="sk" style="width:{80 - i * 20}%"></span>{/each}</div>
  {:else}
    <div class="wg-big"><b>{fmtInt(tcp.size)}</b><span class="muted small">{t('dash.ports.listening', { count: tcp.size })}</span></div>
    <div class="small ellipsis" class:warn-text={open.size > 0} class:muted={!open.size}>{open.size ? t('dash.ports.open_all', { count: open.size, n: fmtInt(open.size) }) : t('dash.ports.none_open')}</div>
  {/if}
</Widget>
