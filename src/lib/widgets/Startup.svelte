<script>
  // Mục khởi động bên thứ ba đang bật, tốn RAM nhất – tắt ngay bằng công tắc.
  import { untrack } from 'svelte';
  import { store } from '../store.svelte.js';
  import { fmtMB, ramClass, KIND_LABELS } from '../format.js';
  import { t } from '../i18n.svelte.js';
  import Toggle from '../Toggle.svelte';
  import Widget from './Widget.svelte';

  let { size = 'm' } = $props();
  // Mục nào có mặt và thứ tự theo ảnh chụp RAM lúc quét, chỉ con số là sống; mục vừa tắt ở đây vẫn giữ chỗ tới lần quét sau.
  // Hàng không bao giờ trượt dưới con trỏ: bấm lần hai không tắt nhầm chương trình bên dưới.
  let kept = $state.raw(new Set());
  $effect(() => {
    store.snapVersion;
    untrack(() => { if (kept.size) kept = new Set(); });
  });
  function toggle(it, v) {
    kept = new Set(kept).add(it.id);
    store.toggle([it], v);
  }
  const heavy = $derived.by(() => {
    store.snapVersion;
    const list = [];
    for (const it of store.startup) {
      if ((!it.on && !kept.has(it.id)) || it.is_ms) continue;
      const mb = store.ramSnap.get(it.id) ?? 0;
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
        {@const now = store.ram.get(it.id) ?? 0}
        <li>
          <Toggle on={it.on} pending={store.pending.has(it.id)} label={t('perf.dash.toggle', { name: it.name })} onchange={(v) => toggle(it, v)} />
          <button type="button" class="heavy-name" onclick={() => store.reveal('startup', it.id)} title={t('perf.dash.details')}>
            <span class="ellipsis">{it.name}</span>
            <span class="muted small ellipsis">{it.publisher || KIND_LABELS[it.kind]}</span>
          </button>
          <span class="bar-val {ramClass(now)}">{fmtMB(now)}</span>
        </li>
      {/each}
    </ul>
  {/if}
</Widget>
