<script>
  import { onMount, untrack } from 'svelte';
  import { store } from './lib/store.svelte.js';
  import Glyph from './lib/Glyph.svelte';
  import { sys } from './lib/sys.svelte.js';
  import { win } from './lib/win.svelte.js';
  import { prefs } from './lib/prefs.svelte.js';
  import { ai } from './lib/ai.svelte.js';
  import Sidebar from './lib/Sidebar.svelte';
  import Dashboard from './lib/Dashboard.svelte';
  import StatusBar from './lib/StatusBar.svelte';
  import CleanupProgress from './lib/CleanupProgress.svelte';
  import { updater } from './lib/update.svelte.js';
  import ConfirmModal from './lib/ConfirmModal.svelte';
  import Toasts from './lib/Toasts.svelte';
  import * as api from './lib/api.js';
  import { t } from './lib/i18n.svelte.js';
  import { toasts } from './lib/toasts.svelte.js';
  import { errText } from './lib/format.js';

  /** trang mở đầu tiên khi app vừa được mở lại bằng quyền Admin (main.js); không có = Tổng quan */
  let { startPage = '' } = $props();

  // Trang Tổng quan vẽ ngay; các trang khác, panel AI và popup đề xuất là chunk riêng, chỉ tải (và phân tích) khi mở
  // lần đầu -> mở app nhanh hơn, WebView giữ ít mã hơn cho người chỉ dùng vài trang. Tải từ đĩa nên chỉ vài ms.
  const PAGES = {
    processes: () => import('./lib/ProcessesPage.svelte'),
    performance: () => import('./lib/PerformancePage.svelte'),
    apps: () => import('./lib/AppsPage.svelte'),
    startup: () => import('./lib/StartupPage.svelte'),
    services: () => import('./lib/ServicesPage.svelte'),
    ports: () => import('./lib/PortsPage.svelte'),
    disk: () => import('./lib/DiskPage.svelte'),
    cleanup: () => import('./lib/CleanupPage.svelte'),
    env: () => import('./lib/EnvPage.svelte'),
    changes: () => import('./lib/ChangesPage.svelte'),
    settings: () => import('./lib/SettingsPage.svelte'),
  };

  // svelte-ignore state_referenced_locally -- chỉ đọc một lần lúc mở app
  if (Object.hasOwn(PAGES, startPage)) store.page = startPage;
  const pageId = $derived(store.page === 'dashboard' || PAGES[store.page] ? store.page : 'settings');
  let loaded = $state.raw({}); // id -> component đã tải
  // trang đang vẽ: giữ trang cũ tới khi trang mới tải xong (không nháy trắng)
  let shown = $state(store.page === 'dashboard' ? 'dashboard' : '');
  const loading = new Set();
  function lazy(id, load, done) {
    if (loading.has(id)) return;
    loading.add(id);
    load()
      .then((m) => done(m.default))
      .catch((e) => toasts.error(t('shell.ui_error'), [errText(e)]))
      .finally(() => loading.delete(id));
  }
  $effect(() => {
    const id = pageId;
    if (id === 'dashboard' || loaded[id]) shown = id;
    else lazy(id, PAGES[id], (c) => (loaded = { ...loaded, [id]: c }));
  });

  let AiPanel = $state.raw(null);
  $effect(() => {
    if (prefs.aiOpen && !AiPanel) lazy('ai', () => import('./lib/AiPanel.svelte'), (c) => (AiPanel = c));
  });
  // popup "Có bản cập nhật mới": tải khi có bản mới cần báo
  let UpdateDialog = $state.raw(null);
  $effect(() => {
    if (updater.show && updater.avail && !UpdateDialog) lazy('update', () => import('./lib/UpdateDialog.svelte'), (c) => (UpdateDialog = c));
  });
  // popup xem lại đề xuất (kèm reviewKinds.js): tải khi có đề xuất đầu tiên, rồi giữ lại
  let ActionReview = $state.raw(null);
  $effect(() => {
    if (ai.review && !ActionReview) lazy('review', () => import('./lib/ActionReview.svelte'), (c) => (ActionReview = c));
  });

  onMount(() => {
    store.init();
    updater.init();
    sys.init();
    if (prefs.aiOpen) ai.init();
    api.listen('quit_asked', (e) => askQuit(e || {})).catch(() => {});
  });

  // Bấm Thoát / nút đóng / menu khay lúc còn việc đang chạy (tray.rs): hỏi, vì thoát là cắt ngang việc đó
  async function askQuit({ jobs = '', cut = false, uninstall = false }) {
    store.confirmState?.resolve(false); // câu hỏi khác đang mở: coi như Huỷ
    if (await store.confirm({ title: t('shell.quit.title'), message: [t('shell.quit.msg', { jobs }), cut && t('shell.quit.cut'), uninstall && t('shell.quit.uninstall')].filter(Boolean).join('\n\n'), okLabel: t('shell.quit.ok'), danger: true })) api.quitApp();
  }

  // Danh sách khởi động / dịch vụ: mở trang hoặc hiện lại cửa sổ thì đọc lại nếu đã cũ
  $effect(() => {
    if (!win.hidden && ['dashboard', 'startup', 'services'].includes(store.page)) untrack(() => store.freshen());
  });

  function key(e) {
    const k = e.key.toLowerCase();
    if ((e.ctrlKey || e.metaKey) && k === 'j') {
      e.preventDefault();
      ai.toggle();
      return;
    }
    if (e.key === 'F5' || ((e.ctrlKey || e.metaKey) && k === 'r')) {
      e.preventDefault();
      if (store.page === 'startup' || store.page === 'services' || store.page === 'dashboard') store.scan();
      // store của trang đang mở đã được tải cùng trang -> import() trả về ngay
      else if (store.page === 'apps') import('./lib/apps.svelte.js').then((m) => m.apps.load({ force: true }));
      else if (store.page === 'env') import('./lib/env.svelte.js').then((m) => m.env.load());
    }
  }

</script>

<svelte:window onkeydown={key} />

<div class="app" class:collapsed={prefs.collapsed}>
  <Sidebar />
  <main class="main">
    {#if !api.isTauri}
      <div class="banner info">{t('shell.banner.mock')}</div>
    {/if}
    {#if store.settings.other_user}
      <div class="banner warn" role="status"><Glyph name="warning" size={13} /> <span>{t('shell.banner.other_user', store.settings.other_user)}</span></div>
    {/if}
    <div class="content">
      {#if shown === 'dashboard'}
        <Dashboard />
      {:else}
        {@const Page = loaded[shown]}
        <Page />
      {/if}
    </div>
    {#if shown === 'cleanup'}<CleanupProgress />{/if}
  </main>
  {#if prefs.aiOpen && AiPanel}<AiPanel />{/if}
  <StatusBar />
</div>
<ConfirmModal />
{#if ActionReview}<ActionReview />{/if}
{#if UpdateDialog}<UpdateDialog />{/if}
<Toasts />
