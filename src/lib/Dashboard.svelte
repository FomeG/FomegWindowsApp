<script>
  // Trang Tổng quan = lưới widget do người dùng tự sắp (xem widgets.js).
  // Chế độ "Tuỳ chỉnh" (kiểu màn hình widget của điện thoại / Windows), bố cục KHÔNG xô lệch khi bật:
  //   - KÉO một widget để đổi chỗ (các widget khác dạt ra ngay khi kéo qua);
  //   - góc trên phải mỗi widget: nút đổi cỡ (bấm = cỡ kế tiếp) và nút bỏ;
  //   - thanh "Thêm" dính ở đầu trang liệt kê widget chưa dùng: bấm là thêm (cuộn tới và nháy viền).
  //   Bàn phím: Tab tới widget, mũi tên để di chuyển, Delete để bỏ.
  // Kéo thả tự viết bằng pointer events (HTML5 drag-and-drop không chạy trong WebView của Tauri trên Windows vì cửa sổ
  // nhận sự kiện thả tệp). Thay đổi lưu ngay khi thả / bấm.
  import { tick } from 'svelte';
  import { store } from './store.svelte.js';
  import { WIDGETS, DEFAULT_LAYOUT, loadLayout, saveLayout } from './widgets.js';
  import RefreshButton from './RefreshButton.svelte';
  import Glyph from './Glyph.svelte';
  import NavIcon from './NavIcon.svelte';
  import { t, labels } from './i18n.svelte.js';

  let layout = $state.raw(loadLayout());
  let editing = $state(false);
  let grid = $state();
  /** widget đang được kéo */
  let dragId = $state('');
  /** widget vừa thêm (nháy viền ~1,5 s) */
  let fresh = $state('');
  const SIZE_LABELS = labels({ s: 'dash.size.s', m: 'dash.size.m', l: 'dash.size.l' });
  const unused = $derived(Object.keys(WIDGETS).filter((id) => !layout.some((w) => w.id === id)));
  const isDefault = $derived(JSON.stringify(layout) === JSON.stringify(DEFAULT_LAYOUT));

  function set(next) {
    layout = next;
    saveLayout(next);
  }
  function move(i, d) {
    const j = i + d;
    if (j < 0 || j >= layout.length) return;
    const next = layout.slice();
    [next[i], next[j]] = [next[j], next[i]];
    set(next);
  }
  /** cỡ kế tiếp trong các cỡ widget cho phép */
  function cycleSize(i) {
    const w = layout[i];
    const sizes = WIDGETS[w.id].sizes;
    const size = sizes[(sizes.indexOf(w.size) + 1) % sizes.length];
    set(layout.map((x, k) => (k === i ? { ...x, size } : x)));
  }
  const remove = (i) => set(layout.filter((_, k) => k !== i));
  const reset = () => set(DEFAULT_LAYOUT.map((w) => ({ ...w })));
  let freshTimer = 0;
  async function add(id) {
    set([...layout, { id, size: WIDGETS[id].size }]);
    fresh = id;
    clearTimeout(freshTimer);
    freshTimer = setTimeout(() => (fresh = ''), 1500);
    await tick();
    grid?.querySelector(`[data-wid="${id}"]`)?.scrollIntoView({ block: 'nearest', behavior: 'smooth' });
  }

  function frameKey(e, i) {
    if (!editing || e.target !== e.currentTarget) return;
    if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') { e.preventDefault(); move(i, -1); }
    else if (e.key === 'ArrowRight' || e.key === 'ArrowDown') { e.preventDefault(); move(i, 1); }
    else if (e.key === 'Delete' || e.key === 'Backspace') { e.preventDefault(); remove(i); }
  }

  // ---------- kéo để đổi chỗ ----------
  // d: { id, el, ox, oy (điểm nắm trong widget), sx, sy (điểm bắt đầu), x, y (con trỏ), active }
  let d = null;
  let lastSwap = { key: '', at: 0 };
  /** Đặt widget đang kéo theo con trỏ. offsetLeft/Top không tính transform nên vẫn đúng sau khi lưới xếp lại. */
  function place() {
    if (!d?.active || !grid) return;
    const g = grid.getBoundingClientRect();
    d.el.style.transform = `translate(${d.x - d.ox - (g.left + d.el.offsetLeft)}px, ${d.y - d.oy - (g.top + d.el.offsetTop)}px)`;
  }
  function down(e, id) {
    if (!editing || e.button !== 0 || e.target.closest('.wg-ctl')) return;
    const el = e.currentTarget;
    const r = el.getBoundingClientRect();
    d = { id, el, ox: e.clientX - r.left, oy: e.clientY - r.top, sx: e.clientX, sy: e.clientY, x: e.clientX, y: e.clientY, active: false };
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    window.addEventListener('pointercancel', onUp);
  }
  function onMove(e) {
    if (!d) return;
    if (!d.active) {
      if (Math.hypot(e.clientX - d.sx, e.clientY - d.sy) < 6) return; // chưa đủ xa: vẫn là một cú bấm
      d.active = true;
      dragId = d.id;
    }
    d.x = e.clientX;
    d.y = e.clientY;
    place();
    // gần mép trên / dưới: cuộn trang
    const sc = grid.closest('.dash');
    const sr = sc.getBoundingClientRect();
    if (d.y < sr.top + 56) sc.scrollTop -= 14;
    else if (d.y > sr.bottom - 56) sc.scrollTop += 14;
    // widget dưới con trỏ (widget đang kéo có pointer-events: none nên không tự trúng)
    const over = document.elementFromPoint(d.x, d.y)?.closest?.('[data-wid]');
    if (!over || over === d.el || !grid.contains(over)) return;
    const tid = over.dataset.wid;
    const r = over.getBoundingClientRect();
    // widget cả hàng: so nửa trên / dưới; còn lại: nửa trái / phải
    const after = r.width > grid.clientWidth * 0.9 ? d.y > r.top + r.height / 2 : d.x > r.left + r.width / 2;
    const rest = layout.filter((w) => w.id !== d.id);
    const at = rest.findIndex((w) => w.id === tid) + (after ? 1 : 0);
    const next = [...rest.slice(0, at), layout.find((w) => w.id === d.id), ...rest.slice(at)];
    if (next.every((w, k) => w.id === layout[k].id)) return;
    // lưới vừa xếp lại, widget đích có thể vẫn nằm dưới con trỏ: không đổi qua đổi lại liên tục
    const key = `${tid}:${after}`;
    const now = performance.now();
    if (lastSwap.key === key && now - lastSwap.at < 250) return;
    lastSwap = { key, at: now };
    layout = next;
    tick().then(place);
  }
  function onUp() {
    window.removeEventListener('pointermove', onMove);
    window.removeEventListener('pointerup', onUp);
    window.removeEventListener('pointercancel', onUp);
    if (d) {
      d.el.style.transform = '';
      if (d.active) saveLayout(layout);
    }
    d = null;
    dragId = '';
  }
  function done() {
    onUp();
    editing = false;
  }
</script>

<section class="page dash">
  <header class="page-head">
    <div>
      <h1>{t('perf.dash.title')}</h1>
      <p class="muted">{editing ? t('dash.edit.sub') : t('perf.dash.sub')}</p>
    </div>
    <div class="ph-actions">
      {#if editing}
        <button type="button" class="btn" onclick={reset} disabled={isDefault} title={t('dash.edit.reset_tip')}>{t('dash.edit.reset')}</button>
        <button type="button" class="btn primary" onclick={done}><Glyph name="check" size={12} /> {t('dash.edit.done')}</button>
      {:else}
        <button type="button" class="btn" onclick={() => (editing = true)} title={t('dash.edit.tip')}><Glyph name="edit" size={12} /> {t('dash.edit.start')}</button>
        <RefreshButton {...store.refreshProps} />
      {/if}
    </div>
  </header>

  {#if editing}
    <!-- widget chưa dùng: luôn thấy ở đầu trang, bấm là thêm -->
    <div class="wg-addbar" role="group" aria-label={t('dash.lib.title')}>
      <span class="chips-lbl">{t('dash.lib.title')}:</span>
      {#each unused as id (id)}
        {@const def = WIDGETS[id]}
        <button type="button" class="chip wg-add" onclick={() => add(id)} title={t(`dash.w.${id}.desc`)}>
          <Glyph name="add" size={10} />
          {#if def.nav}<NavIcon name={def.nav} size={13} />{:else}<Glyph name={def.glyph} size={11} />{/if}
          {t(`dash.w.${id}.name`)}
        </button>
      {:else}
        <span class="faint small">{t('dash.lib.all_added')}</span>
      {/each}
    </div>
  {:else if !layout.length}
    <div class="card wg-empty">
      <p class="muted">{t('dash.empty')}</p>
      <button type="button" class="btn primary" onclick={() => (editing = true)}><Glyph name="add" size={12} /> {t('dash.lib.add_widgets')}</button>
    </div>
  {/if}

  <div class="wg-grid" class:editing class:dragging={!!dragId} bind:this={grid}>
    {#each layout as w, i (w.id)}
      {@const def = WIDGETS[w.id]}
      {@const name = t(`dash.w.${w.id}.name`)}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <div
        class="wg wg-{w.size}"
        class:drag={dragId === w.id}
        class:fresh={fresh === w.id}
        data-wid={w.id}
        role={editing ? 'group' : undefined}
        aria-label={editing ? t('dash.edit.frame', { name }) : undefined}
        tabindex={editing ? 0 : undefined}
        onpointerdown={(e) => down(e, w.id)}
        onkeydown={(e) => frameKey(e, i)}
      >
        {#if editing}
          <div class="wg-ctl">
            {#if def.sizes.length > 1}
              <button type="button" class="wg-ctl-btn" onclick={() => cycleSize(i)} title={t('dash.edit.size_tip')} aria-label={t('dash.edit.size_label', { name, size: SIZE_LABELS[w.size] })}>
                <Glyph name="pane" size={10} /> {SIZE_LABELS[w.size]}
              </button>
            {/if}
            <button type="button" class="wg-ctl-btn x" onclick={() => remove(i)} title={t('dash.edit.remove')} aria-label={t('dash.edit.remove_name', { name })}><Glyph name="close" size={10} /></button>
          </div>
        {/if}
        <!-- đang sửa: nội dung chỉ để xem (không bấm nhầm vào nút bên trong) -->
        <div class="wg-in" inert={editing}>
          <def.comp size={w.size} />
        </div>
      </div>
    {/each}
  </div>
</section>
