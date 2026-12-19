<script>
  // Ba con số: mục khởi động đang bật, dịch vụ đang chạy, dịch vụ tự động bên thứ ba (bấm -> trang đã lọc sẵn).
  import { store } from '../store.svelte.js';
  import Icon from '../Icon.svelte';
  import { t } from '../i18n.svelte.js';

  const st = $derived.by(() => {
    let on = 0, third = 0, thirdOn = 0;
    for (const it of store.startup) {
      if (it.on) on++;
      if (!it.is_ms) { third++; if (it.on) thirdOn++; }
    }
    return { on, total: store.startup.length, third, thirdOn };
  });
  const sv = $derived.by(() => {
    let running = 0, autoThird = 0, autoThirdRunning = 0;
    for (const s of store.services) {
      if (s.state === 'running') running++;
      if (!s.is_ms && (s.start_type === 'auto' || s.start_type === 'delayed')) {
        autoThird++;
        if (s.state === 'running') autoThirdRunning++;
      }
    }
    return { running, total: store.services.length, autoThird, autoThirdRunning };
  });
  function goStartupThird() {
    // mục bên thứ ba đang bật, ở mọi nguồn (khớp con số trên thẻ)
    store.startupUi.showMs = false;
    store.startupUi.tab = 'on';
    store.startupUi.kinds = [];
    store.page = 'startup';
  }
</script>

<div class="kpis wg-kpis">
  <button type="button" class="kpi kpi-link" onclick={goStartupThird} title={t('perf.dash.startup_tip')}>
    <div class="kpi-label"><Icon name="rocket" size={15} /> <span class="ellipsis">{t('perf.dash.startup_on')}</span></div>
    <div class="kpi-value">{#if store.loaded}{st.on} <span class="muted kpi-sub">/ {st.total}</span>{:else}<span class="sk" style="width:60px"></span>{/if}</div>
    <div class="muted small ellipsis">{t('perf.dash.third_pre')} <b class="fg">{st.thirdOn}</b> {t('perf.dash.third_post', { n: st.third })}</div>
  </button>
  <button type="button" class="kpi kpi-link" onclick={() => { store.servicesUi.chip = 'running'; store.page = 'services'; }} title={t('perf.dash.svc_running_tip')}>
    <div class="kpi-label"><Icon name="gear" size={15} /> <span class="ellipsis">{t('perf.dash.svc_running')}</span></div>
    <div class="kpi-value">{#if store.loaded}{sv.running} <span class="muted kpi-sub">/ {sv.total}</span>{:else}<span class="sk" style="width:60px"></span>{/if}</div>
    <div class="muted small ellipsis">{t('perf.dash.svc_total')}</div>
  </button>
  <button type="button" class="kpi kpi-link" onclick={() => { store.servicesUi.chip = 'third'; store.page = 'services'; }} title={t('perf.dash.svc_third_tip')}>
    <div class="kpi-label"><Icon name="power" size={15} /> <span class="ellipsis">{t('perf.dash.svc_auto_third')}</span></div>
    <div class="kpi-value">{#if store.loaded}{sv.autoThird}{:else}<span class="sk" style="width:40px"></span>{/if}</div>
    <div class="muted small ellipsis">{t('perf.dash.n_running', { n: sv.autoThirdRunning })}</div>
  </button>
</div>
