<script>
  // Dung lượng từng ổ (du_drives ~1 ms, đọc khi widget hiện và sau mỗi lần dọn). Bấm một ổ -> trang Ổ cứng và quét ổ đó.
  import { onMount } from 'svelte';
  import * as api from '../api.js';
  import { store } from '../store.svelte.js';
  import { du } from '../du.svelte.js';
  import { cleanup } from '../cleanup.svelte.js';
  import { fmtBytes } from '../format.js';
  import { t } from '../i18n.svelte.js';
  import FsIcon from '../FsIcon.svelte';
  import Widget from './Widget.svelte';

  let { size = 's' } = $props();
  let drives = $state.raw(null);
  async function load() {
    try { drives = ((await api.duDrives()) || []).filter((d) => d.ready && d.kind !== 'network'); } catch { drives = []; }
  }
  onMount(load);
  $effect(() => {
    // vừa dọn xong: dung lượng trống đã đổi
    if (cleanup.driveRevision) load();
  });
  const list = $derived((drives || []).slice(0, size === 's' ? 3 : 6));
  const pct = (d) => (d.total ? ((d.total - d.free) / d.total) * 100 : 0);
  function scan(d) {
    store.page = 'disk';
    du.start(d.root);
  }
</script>

<Widget title={t('dash.w.drives.name')} nav="disk" onopen={() => (store.page = 'disk')} openTip={t('dash.open_page', { page: t('shell.nav.disk') })}>
  {#if !drives}
    <div class="placeholder">{#each Array(2) as _, i (i)}<span class="sk" style="width:{90 - i * 15}%"></span>{/each}</div>
  {:else if !list.length}
    <p class="muted small wg-note">{t('dash.drives.none')}</p>
  {:else}
    <ul class="wg-drives">
      {#each list as d (d.root)}
        {@const used = pct(d)}
        <li>
          <button type="button" class="wg-drive" onclick={() => scan(d)} title={t('dash.drives.scan_tip', { letter: d.letter })}>
            <span class="wg-drive-top"><FsIcon kind="disk" size={13} /><b>{d.letter}</b><span class="muted ellipsis">{d.label || ''}</span><span class="grow"></span><span class="mono small" class:warn-text={used >= 90}>{t('dash.drives.free', { free: fmtBytes(d.free) })}</span></span>
            <span class="res-bar thin"><span class:hot={used >= 90} style="width:{used}%"></span></span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</Widget>
