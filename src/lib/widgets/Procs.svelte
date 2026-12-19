<script>
  // Tiến trình tốn RAM nhất (gộp theo tên exe) – số liệu có sẵn từ luồng đo, không đo thêm.
  import { store } from '../store.svelte.js';
  import { fmtMB, ramClass } from '../format.js';
  import { t } from '../i18n.svelte.js';
  import Widget from './Widget.svelte';

  let { size = 'm' } = $props();
  const top = $derived(store.top.slice(0, size === 'l' ? 10 : 6));
  const max = $derived(Math.max(1, ...top.map((p) => p.mb)));
</script>

<Widget title={t('perf.dash.top_procs')} nav="processes" sub={t('perf.dash.by_exe')} onopen={() => (store.page = 'processes')} openTip={t('dash.open_page', { page: t('shell.nav.processes') })}>
  {#if top.length}
    <ul class="bars">
      {#each top as p, i (i)}
        <li title={t('perf.dash.top_tip', { name: p.name, mb: fmtMB(p.mb), n: p.count })}>
          <span class="bar-name ellipsis">{p.name}{#if p.count > 1}<span class="muted"> ×{p.count}</span>{/if}</span>
          <span class="bar-track"><span class="bar-fill {ramClass(p.mb)}" style="width:{(p.mb / max) * 100}%"></span></span>
          <span class="bar-val {ramClass(p.mb)}">{fmtMB(p.mb)}</span>
        </li>
      {/each}
    </ul>
  {:else}
    <div class="placeholder">{#each Array(5) as _, i (i)}<span class="sk" style="width:{90 - i * 10}%"></span>{/each}</div>
  {/if}
</Widget>
