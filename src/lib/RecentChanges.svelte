<script>
  // Thẻ "Thay đổi gần đây" trong phần tổng quan của ngăn chi tiết (trang Khởi động, Dịch vụ). Chưa có thay đổi nào thì không hiện.
  // Một lần đổi nhiều mục là một dòng: bấm vào để xem từng mục, Hoàn tác đặt lại cả nhóm.
  import { untrack } from 'svelte';
  import { store } from './store.svelte.js';
  import { changes } from './changes.svelte.js';
  import { t, i18n } from './i18n.svelte.js';
  import Glyph from './Glyph.svelte';

  let { page, onpick } = $props();
  const FEW = 4;
  let all = $state(false);
  let openId = $state(0);

  // đọc lại khi mở trang và sau mỗi thao tác của app
  $effect(() => {
    store.changeSeq;
    untrack(() => changes.load());
  });
  const list = $derived(changes.forPage(page));
  const shown = $derived(all ? list : list.slice(0, FEW));
  const when = (ms) => new Date(ms).toLocaleString(i18n.intl, { dateStyle: 'short', timeStyle: 'short' });
  /** Mở mục ngay tại trang này; mục của trang kia (dịch vụ không có trong Khởi động…) thì chuyển trang. */
  function view(s) {
    const it = changes.find(s);
    if (!it) return;
    const here = page === 'services' ? (s.kind === 'svc' ? it : null) : s.kind === 'svc' ? store.startup.find((x) => x.kind === 'Service' && x.key1 === it.key1) : it;
    if (here) onpick(here);
    else store.reveal(s.kind === 'svc' ? 'services' : 'startup', it.id);
  }
</script>

{#if list.length || changes.error}
  <section class="insp-card res">
    <div class="res-head">
      <Glyph name="history" size={14} /><b>{t('startup.hist.title')}</b>
      {#if list.length}<button type="button" class="btn xs env-clear" disabled={changes.busy} onclick={() => changes.clear()} title={t('startup.hist.clear_tip')}>{t('startup.hist.clear')}</button>{/if}
    </div>
    {#if changes.error}<div class="small warn-text">{changes.error}</div>{/if}
    {#each shown as c (c.id)}
      {@const many = c.steps.length > 1}
      {@const can = changes.left(c).length > 0}
      <div class="res-row env-hist">
        <button type="button" class="link-row ellipsis" aria-expanded={many ? openId === c.id : undefined} disabled={!many && !changes.find(c.steps[0])}
          onclick={() => (many ? (openId = openId === c.id ? 0 : c.id) : view(c.steps[0]))} title={changes.text(c)}>
          {changes.text(c)} <span class="faint">· {when(c.at)}</span>
        </button>
        <button type="button" class="btn xs" disabled={changes.busy || !can} onclick={() => changes.undo(c)} title={can ? t('startup.hist.undo_tip') : t('startup.hist.gone')}>{t('startup.hist.undo')}</button>
      </div>
      {#if many && openId === c.id}
        <div class="hist-steps">
          {#each c.steps as s (s.kind + s.key)}
            <button type="button" class="res-row link-row small" disabled={!changes.find(s)} onclick={() => view(s)} title={t('startup.ov.view_details')}>
              <span class="ellipsis">{changes.name(s)}</span><span class="muted">{changes.label(s.before)} → {changes.label(s.after)}</span>
            </button>
          {/each}
        </div>
      {/if}
    {/each}
    {#if list.length > FEW}
      <button type="button" class="link small hist-more" onclick={() => (all = !all)}>{all ? t('startup.hist.less') : t('startup.hist.more', { count: list.length, n: list.length })}</button>
    {/if}
  </section>
{/if}
