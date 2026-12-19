<script>
  // Khung chung của một widget trang Tổng quan: thẻ .card, đầu thẻ (icon + tên + nút phụ + "mở trang đầy đủ"), thân.
  import Glyph from '../Glyph.svelte';
  import NavIcon from '../NavIcon.svelte';

  let { title, nav = '', glyph = '', sub = '', onopen = null, openTip = '', head, children } = $props();
</script>

<div class="card wg-card">
  <div class="card-head wg-head">
    <h3 class="wg-title">
      {#if nav}<NavIcon name={nav} size={15} />{:else if glyph}<Glyph name={glyph} size={13} />{/if}
      <span class="ellipsis">{title}</span>
      {#if sub}<span class="muted small wg-sub ellipsis">{sub}</span>{/if}
    </h3>
    <span class="wg-head-act">
      {@render head?.()}
      {#if onopen}
        <button type="button" class="btn ghost sm icon-only" onclick={onopen} title={openTip} aria-label={openTip}><Glyph name="chevronRight" size={11} /></button>
      {/if}
    </span>
  </div>
  <div class="wg-body">{@render children?.()}</div>
</div>
