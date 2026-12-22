<script>
  // Bố cục trang "bảng + ngăn chi tiết bên phải" dùng chung (Tiến trình, Khởi động, Dịch vụ).
  // main: nội dung trang (tiêu đề, thanh lọc, bảng). inspector(overlay): ngăn chi tiết.
  // hasTarget: đang có đúng một hàng được chọn (dạng phủ chỉ mở khi có hàng).
  import { untrack } from 'svelte';
  import { t } from './i18n.svelte.js';
  let { insp, hasTarget = false, cls = '', main, inspector } = $props();

  // trang rộng ra -> ngăn nằm cạnh bảng, bỏ dạng phủ; bỏ chọn -> đóng dạng phủ
  $effect(() => {
    if (insp.shown || !hasTarget) untrack(() => { insp.overlay = false; });
  });

  // Ngăn phủ vừa đóng (Esc, nút X, hết chỗ phủ): nút đang có focus mất theo nên đưa focus về bảng.
  let root = $state();
  $effect(() => {
    if (!insp.overlay || insp.shown) return;
    return () => {
      const at = document.activeElement;
      if (!at || at === document.body) root?.querySelector('.dt-scroll, .pt-scroll')?.focus({ preventScroll: true });
    };
  });
  /** Esc đóng ngăn phủ. Đặt ở khung trang nên không đụng tới trợ lý và hộp thoại; ô tìm có chữ, menu… tự nhận Esc trước. */
  function pageKey(e) {
    if (e.key !== 'Escape' || e.defaultPrevented || !insp.overlay || insp.shown) return;
    e.preventDefault();
    insp.closeOverlay();
  }

  function startResize(e) {
    e.preventDefault();
    const x0 = e.clientX;
    const w0 = insp.width;
    const tgt = e.currentTarget;
    tgt.setPointerCapture(e.pointerId);
    const move = (ev) => insp.setWidth(w0 - (ev.clientX - x0));
    const up = () => {
      tgt.removeEventListener('pointermove', move);
      tgt.removeEventListener('pointerup', up);
      tgt.removeEventListener('pointercancel', up);
      insp.saveWidth();
    };
    tgt.addEventListener('pointermove', move);
    tgt.addEventListener('pointerup', up);
    tgt.addEventListener('pointercancel', up);
  }
  function resizeKey(e) {
    const step = e.shiftKey ? 40 : 10;
    if (e.key === 'ArrowLeft') insp.setWidth(insp.width + step);
    else if (e.key === 'ArrowRight') insp.setWidth(insp.width - step);
    else return;
    e.preventDefault();
    insp.saveWidth();
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<section class="page split-page {cls}" bind:this={root} bind:clientWidth={insp.pageW} onkeydown={pageKey}>
  <div class="pp-main">
    {@render main()}
    {#if insp.overlay && !insp.shown && hasTarget}
      <div class="insp-overlay" style="width:{insp.overlayWidth}px">{@render inspector(true)}</div>
    {/if}
  </div>
  {#if insp.shown}
    <button type="button" class="insp-resizer" aria-label={t('shell.split.resize')} title={t('shell.split.resize_tip')} onpointerdown={startResize} onkeydown={resizeKey}></button>
    <div class="insp-wrap" style="width:{insp.width}px">{@render inspector(false)}</div>
  {/if}
</section>
