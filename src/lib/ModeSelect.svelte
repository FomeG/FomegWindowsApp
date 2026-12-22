<script>
  // Kiểu khởi động của dịch vụ: MỘT dropdown, đổi là áp dụng ngay.
  import { tick } from 'svelte';
  import { store } from './store.svelte.js';
  import { START_LABELS, MODE_OPTIONS, CRITICAL } from './format.js';
  import Icon from './Icon.svelte';
  import { t } from './i18n.svelte.js';
  let { svc } = $props();
  const pending = $derived(store.pending.has(svc.id));
  const fixed = $derived(svc.start_type === 'boot' || svc.start_type === 'system');
  let el = $state();

  async function change(e) {
    const mode = e.currentTarget.value;
    await store.setMode([svc], mode);
    // nếu bị huỷ/lỗi, đặt lại giá trị DOM theo dữ liệu
    if (el) el.value = store.servicesById.get(svc.id)?.start_type ?? svc.start_type;
    // ô bị khoá trong lúc đổi nên mất focus: trả lại để dùng tiếp bằng bàn phím
    await tick();
    if (el && !el.disabled && document.activeElement === document.body) el.focus({ preventScroll: true });
  }

  /** Ô đang đóng: mũi tên / chữ cái của trình duyệt đổi giá trị (và đổi dịch vụ) ngay -> chỉ mở danh sách ra. */
  function key(e) {
    if (e.target !== el) return void e.stopPropagation(); // đang mở: danh sách tự lo phím của nó
    if (e.ctrlKey || e.altKey || e.metaKey) return;
    if (!/^(Arrow(Up|Down|Left|Right)|Home|End|Page(Up|Down))$/.test(e.key) && (e.key.length !== 1 || e.key === ' ')) return;
    e.preventDefault();
    e.stopPropagation();
    try { el?.showPicker(); } catch {}
  }
  /** Dịch vụ quan trọng: không cho Thủ công / Tắt hẳn; đang ở một trong hai kiểu đó thì không đổi (đổi rồi không đặt lại được). */
  const locked = (m) => svc.critical && m !== svc.start_type && (m === 'demand' || m === 'disabled' || svc.start_type === 'demand' || svc.start_type === 'disabled');
</script>

<span class="mode-wrap" class:pending>
  <select
    bind:this={el}
    class="mode mode-{svc.start_type}"
    value={svc.start_type}
    disabled={pending || fixed}
    aria-label={t('startup.svc.mode.aria', { name: svc.name })}
    title={fixed ? t('startup.svc.mode.fixed_tip') : svc.critical ? CRITICAL.tip : t(svc.per_user ? 'startup.svc.mode.per_user_tip' : 'startup.svc.mode.change_tip')}
    onchange={change}
    onkeydown={key}
    onclick={(e) => e.stopPropagation()}
  >
    {#if fixed}<option value={svc.start_type}>{START_LABELS[svc.start_type]}</option>{/if}
    {#each MODE_OPTIONS as m (m)}
      <option value={m} disabled={locked(m)}>{START_LABELS[m]}</option>
    {/each}
  </select>
  {#if pending}<span class="spin sm"></span>{:else if svc.critical}<span class="lock" title={CRITICAL.tip}><Icon name="lock" size={13} /></span>{/if}
</span>
