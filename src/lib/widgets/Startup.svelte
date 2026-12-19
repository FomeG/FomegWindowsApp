<script>
  // Mục khởi động bên thứ ba đang bật, tốn RAM nhất – tắt ngay bằng công tắc.
  import { store } from '../store.svelte.js';
  import { fmtMB, ramClass, KIND_LABELS } from '../format.js';
  import { t } from '../i18n.svelte.js';
  import Toggle from '../Toggle.svelte';
  import Widget from './Widget.svelte';

  let { size = 'm' } = $props();
  const heavy = $derived.by(() => {
    const list = [];
    for (const it of store.startup) {
      if (!it.on || it.is_ms) continue;
      const mb = store.ram.get(it.id) ?? 0;
      if (mb >= 0.5) list.push({ it, mb });
    }
    list.sort((a, b) => b.mb - a.mb);
    return list.slice(0, size === 'l' ? 8 : 5);
  });
  function open() {
    // mục bên thứ ba đang bật, ở mọi nguồn (khớp con số trên thẻ)
    store.startupUi.showMs = false;
    store.startupUi.tab = 'on';
    store.startupUi.kinds = [];
    store.page = 'startup';
  }
</script>

<Widget title={t('perf.dash.heavy')} nav="startup" onopen={open} openTip={t('perf.dash.see_all')}>
  {#if !store.loaded}
    <div class="placeholder">{#each Array(4) as _, i (i)}<span class="sk" style="width:{90 - i * 10}%"></span>{/each}</div>
  {:else if heavy.length === 0}
    <p class="muted empty-note">{t('perf.dash.heavy_empty')}</p>
  {:else}
    <ul class="heavy">
      {#each heavy as { it, mb } (it.id)}
        <li>
          <Toggle on={it.on} pending={store.pending.has(it.id)} label={t('perf.dash.toggle', { name: it.name })} onchange={(v) => store.toggle([it], v)} />
          <button type="button" class="heavy-name" onclick={() => store.reveal('startup', it.id)} title={t('perf.dash.details')}>
            <span class="ellipsis">{it.name}</span>
            <span class="muted small ellipsis">{it.publisher || KIND_LABELS[it.kind]}</span>
          </button>
          <span class="bar-val {ramClass(mb)}">{fmtMB(mb)}</span>
        </li>
      {/each}
    </ul>
  {/if}
</Widget>
