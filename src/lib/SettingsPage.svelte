<script>
  // Trang Cài đặt kiểu RustWTM: thanh mục ở trên, mỗi tuỳ chọn một thẻ (icon · tiêu đề + mô tả · điều khiển bên phải).
  // Mỗi dòng phải là một tuỳ chọn thật; cái chưa làm thì để `soon` ("Sắp có", điều khiển bị khoá).
  // Nhãn đều qua t(): bảng tab / phím tắt / lựa chọn là $derived để đổi ngôn ngữ là đổi ngay.
  import { onMount, untrack } from 'svelte';
  import { store, DEFAULT_KINDS } from './store.svelte.js';
  import { prefs, loadPref, savePref, ZOOMS } from './prefs.svelte.js';
  import { ai, PROVIDERS, MAX_SAVED_CHATS } from './ai.svelte.js';
  import { sys, historyLen, historyPoints, historyPointBytes } from './sys.svelte.js';
  import * as api from './api.js';
  import { folderPick } from './folderPick.svelte.js';
  import { toasts } from './toasts.svelte.js';
  import { APP_VERSION } from './version.js';
  import { fmtGB, fmtBytes, fmtInt, copyText, errText, diskType, KIND_LABELS, KIND_ORDER } from './format.js';
  import { t, i18n, LOCALES } from './i18n.svelte.js';
  import { MCP_CLIENTS } from './mcpClients.js';
  import { updater } from './update.svelte.js';
  import Glyph from './Glyph.svelte';
  import NavIcon from './NavIcon.svelte';
  import FilterTabs from './FilterTabs.svelte';
  import OptionRow from './OptionRow.svelte';
  import AiSettings from './AiSettings.svelte';
  import IntervalSelect from './IntervalSelect.svelte';
  import { admin } from './admin.svelte.js';

  const TAB_IDS = ['look', 'perf', 'pages', 'ai', 'mcp', 'win', 'keys', 'logs', 'about'];
  const TABS = $derived(TAB_IDS.map((id) => [id, t(`settings.tab.${id}`)]));
  const IDLE = $derived([[5000, t('settings.idle.5s')], [15000, t('settings.idle.15s')], [60000, t('settings.idle.1m')], [0, t('settings.idle.off')]]);
  // Độ dài lịch sử hiệu năng: mỗi lựa chọn ghi kèm RAM ước tính (cửa sổ mở suốt, ở chu kỳ cập nhật hiện tại).
  const HIST = $derived([[900_000, t('settings.hist.15')], [1_800_000, t('settings.hist.30')], [3_600_000, t('settings.hist.60')], [10_800_000, t('settings.hist.180')], [21_600_000, t('settings.hist.360')]]);
  const perPoint = $derived(historyPointBytes()); // số: sys.m đổi mỗi tick nhưng giá trị như cũ -> các option không vẽ lại
  const STALE = [30, 60, 90, 180, 365];
  // Cách dọn thư mục liên quan sau khi gỡ (popup gỡ cài đặt + tab Còn sót lại): giá trị đầu của ô "Xoá vĩnh viễn" mỗi lần dọn.
  const LEFTOVER = $derived([['recycle', t('settings.pages.recycle')], ['permanent', t('settings.pages.permanent')]]);
  // [nhóm, [[khoá-phím, mô tả]]]: khoá-phím có chữ (nhấp đúp, Phím Menu) cũng dịch
  const KEYS = $derived([
    [t('settings.keys.g.general'), [
      ['Ctrl + J', t('settings.keys.ai')],
      ['F5 · Ctrl + R', t('settings.keys.rescan')],
      ['Ctrl + F', t('settings.keys.search')],
      ['Esc', t('settings.keys.esc')],
    ]],
    [t('settings.keys.g.table'), [
      ['↑ ↓ · PgUp PgDn · Home End', t('settings.keys.move')],
      [t('settings.keys.open_k'), t('settings.keys.open')],
      ['Space', t('settings.keys.tick')],
      ['Ctrl + A', t('settings.keys.all')],
      [t('settings.keys.multi_k'), t('settings.keys.multi')],
      [t('settings.keys.menu_k'), t('settings.keys.menu')],
    ]],
    [t('settings.keys.g.ai'), [
      ['Enter', t('settings.keys.send')],
      ['Shift + Enter', t('settings.keys.newline')],
    ]],
  ]);

  const saved = loadPref('ui:settingsTab', 'look');
  let tab = $state(TAB_IDS.includes(saved) ? saved : 'look');
  let mcp = $state(null);
  let extracting = $state(false);
  let extractError = $state('');
  /** Tệp MCP đã biến mất khỏi máy (phần mềm diệt virus…): giải lại bản nhúng trong app. */
  async function extractMcp() {
    extracting = true;
    extractError = '';
    try {
      mcp = await api.mcpInstall();
    } catch (e) {
      extractError = errText(e);
    }
    extracting = false;
  }
  let client = $state(MCP_CLIENTS.some((c) => c.id === loadPref('ui:mcpClient', '')) ? loadPref('ui:mcpClient', '') : MCP_CLIENTS[0].id);
  let askKill = $state(!loadPref('proc:noAskKill', false));
  const cl = $derived(MCP_CLIENTS.find((c) => c.id === client));
  /** Danh sách thư viện + giấy phép (THIRD-PARTY-NOTICES.txt, tạo bằng `npm run licenses`): chỉ nạp khi bấm Xem. */
  let notices = $state('');
  async function toggleNotices() {
    notices = notices ? '' : (await import('../../THIRD-PARTY-NOTICES.txt?raw')).default;
  }
  const info = $derived(sys.info);
  const dataDir = $derived(store.settings.data_dir || '');
  const LOCAL_DIR = '%LOCALAPPDATA%\\fomeg-windows-app';

  onMount(() => {
    api.mcpInfo().then((r) => (mcp = r)).catch(() => {});
    if (!ai.cfg && !ai.loadError) ai.loadConfig();
  });

  function pick(id) {
    tab = id;
    savePref('ui:settingsTab', id);
  }
  let logBusy = $state(false);
  async function changeLogDir(dir) {
    logBusy = true;
    if (await store.setLogDir(dir)) toasts.success(t('settings.logs.saved'), [store.settings.log_path]);
    logBusy = false;
  }
  async function pickLogDir() {
    let dir = null;
    try {
      dir = await folderPick.pick();
    } catch (e) {
      toasts.error(t('settings.logs.err'), [errText(e)]);
    }
    if (dir) await changeLogDir(dir);
  }

  function pickClient(id) {
    client = id;
    savePref('ui:mcpClient', id);
  }
  async function copy(text, what) {
    if (await copyText(text)) toasts.success(t('settings.copied', { what }));
    else toasts.error(t('settings.copy_failed'));
  }
  function setTheme(v) {
    if (prefs.theme !== v) prefs.toggleTheme();
  }
  async function setZoom(v) {
    try {
      await api.setZoom(v);
      prefs.set('zoom', v);
    } catch (e) {
      toasts.error(t('settings.look.zoom_err'), [errText(e)]);
    }
  }
  function setAskKill(v) {
    askKill = v;
    savePref('proc:noAskKill', !v);
  }
  // Nguồn hiện khi mở trang Khởi động: danh sách nguồn ([] = mọi nguồn), cùng dạng với bộ lọc của trang.
  const startupKinds = $derived(prefs.startupKinds);
  const kindOn = (k) => startupKinds.length === 0 || startupKinds.includes(k);
  const startupPreset = $derived(startupKinds.length === 0 ? 'all' : startupKinds.length === DEFAULT_KINDS.length && DEFAULT_KINDS.every((k) => startupKinds.includes(k)) ? 'tm' : '');
  const kindCounts = $derived.by(() => {
    const n = {};
    for (const it of store.startup) n[it.kind] = (n[it.kind] || 0) + 1;
    return n;
  });
  function setStartupKinds(list) {
    const next = KIND_ORDER.filter((k) => list.includes(k));
    const v = next.length === KIND_ORDER.length ? [] : next; // đủ mọi nguồn = "mọi nguồn"
    prefs.set('startupKinds', v);
    store.startupUi.kinds = [...v]; // áp dụng ngay cho trang Khởi động
  }
  function toggleStartupKind(k) {
    const cur = startupKinds.length ? startupKinds : KIND_ORDER;
    const next = cur.includes(k) ? cur.filter((x) => x !== k) : [...cur, k];
    if (next.length) setStartupKinds(next); // luôn còn ít nhất một nguồn
  }

  // Chạy app cùng Windows: trạng thái thật đọc từ khoá Run của Windows (core/autostart.rs), không lưu tuỳ chọn ở giao diện.
  let auto = $state(null);
  let autoBusy = $state(false);
  // autostart_get lỗi: công tắc khoá, lỗi + nút Thử lại hiện ở dưới
  let autoErr = $state('');
  // bản này không đổi được (bản dev, khác tài khoản…): công tắc khoá, lý do hiện ở dưới
  const autoLocked = $derived(!!auto && (auto.state === 'on' ? !auto.can_off : !auto.can_on));
  // mục còn đó nhưng không mở được app như ý (bị tắt / bị sửa): cho xoá hẳn từ đây
  const autoRemovable = $derived(!!auto && auto.can_off && ['disabled', 'changed'].includes(auto.state));
  async function loadAutostart() {
    try {
      auto = await api.autostartGet();
      autoErr = '';
    } catch (e) {
      auto = null;
      autoErr = errText(e);
    }
  }
  async function setAutostart(on) {
    autoBusy = true;
    try {
      auto = await api.autostartSet(on);
      if (on) toasts.success(t('settings.win.autostart_on'), [t('settings.win.autostart_on_hint')]);
      else toasts.success(t('settings.win.autostart_off'));
      if (store.loaded) store.rescan(); // trang Khởi động thấy ngay mục mới / đã xoá
    } catch (e) {
      toasts.error(t('settings.win.autostart_err'), [errText(e)]);
      await loadAutostart(); // về đúng trạng thái thật
    } finally {
      autoBusy = false;
    }
  }
  function autostartWhy(a) {
    if (a.reason === 'dev') return t('settings.win.autostart_why_dev');
    if (a.reason === 'other_user') return t('settings.win.autostart_why_user');
    if (a.reason === 'long_path') return t('settings.win.autostart_why_long');
    return '';
  }
  // đọc lại mỗi lần mở mục Windows: mục có thể vừa bị tắt / sửa ở trang Khởi động hay Task Manager
  $effect(() => {
    if (tab === 'win') untrack(loadAutostart);
  });

  // Giữ cuộc trò chuyện khi đóng app (lưu ở ai.json, backend xoá các cuộc đã lưu khi tắt; xem ai.setKeepChats)
  let keepBusy = $state(false);
  async function setKeep(v) {
    keepBusy = true;
    try {
      await ai.setKeepChats(v);
    } finally {
      keepBusy = false;
    }
  }
  // số cuộc đã lưu cho dòng tuỳ chọn: chỉ đọc khi đang ở mục Trợ lý AI (backend trả từ bộ nhớ đệm)
  $effect(() => {
    if (tab === 'ai' && ai.cfg?.keep_chats && ai.chats === null && !ai.chatsError) untrack(() => ai.loadChats());
  });

  const day = (ms) => (ms > 0 ? new Date(ms).toLocaleDateString(i18n.intl) : '–');
  const dayTime = (ms) => (ms > 0 ? new Date(ms).toLocaleString(i18n.intl, { hour: '2-digit', minute: '2-digit', day: '2-digit', month: '2-digit', year: 'numeric' }) : '–');
  function since(ms, now) {
    const m = Math.max(0, Math.floor((now - ms) / 60000));
    const d = Math.floor(m / 1440), h = Math.floor((m % 1440) / 60);
    return d ? t('common.dur.dh', { d, h }) : h ? t('common.dur.hm', { h, m: m % 60 }) : t('common.dur.m', { m });
  }
  // devicePixelRatio gồm cả cỡ giao diện của app; screen.width thì không
  const screenText = () => {
    const scale = devicePixelRatio / (prefs.zoom / 100);
    return t('settings.m.screen_val', { w: Math.round(screen.width * scale), h: Math.round(screen.height * scale), zoom: Math.round(scale * 100) });
  };
  const memText = (i) => `${fmtGB(i.mem_total)}${i.mem_slots ? ` · ${t('settings.m.slots', { used: i.mem_modules.length, total: i.mem_slots })}` : ''}`;
  const ghz = (mhz) => (mhz / 1000).toLocaleString(i18n.intl, { maximumFractionDigits: 2 });

  /** Toàn bộ cấu hình máy dạng văn bản (để gửi khi cần hỗ trợ). */
  function machineText(i) {
    const L = [
      t('settings.mt.machine', { system: i.system || '–', host: i.hostname }),
      t('settings.mt.board', { board: i.board || '–', bios: i.bios || '–' }),
      t('settings.mt.windows', { os: i.os, date: day(i.os_installed_ms) }),
      t('settings.mt.cpu', { name: i.cpu_name, cores: i.cores, threads: i.logical, mhz: i.base_mhz }),
      `RAM: ${memText(i)}`,
      ...i.mem_modules.map((m) => `  ${m.slot}: ${fmtBytes(m.size)} ${m.kind} ${m.form} ${m.speed ? m.speed + ' MT/s' : ''} ${m.maker} ${m.part}`.replace(/\s+/g, ' ').trimEnd()),
      ...(i.gpus || []).map((g) => `GPU: ${g.name} · VRAM ${fmtBytes(g.ded_total)}`),
      ...i.disks.map((d) => t('settings.mt.disk', { id: d.id, model: d.model || d.name, size: fmtBytes(d.size), type: diskType(d) || '–' })),
      t('settings.mt.screen', { screen: screenText() }),
      `App: Vietnamese's Ultimate W App ${APP_VERSION}`,
    ];
    return L.join('\n');
  }
</script>

<section class="page settings-page">
  <header class="page-head">
    <div>
      <h1>{t('settings.title')}</h1>
      <p class="muted">{t(`settings.sum.${tab}`)}</p>
    </div>
  </header>

  <div class="toolbar wtm-bar">
    <FilterTabs items={TABS} value={tab} onchange={pick} label={t('settings.tabs_label')} />
  </div>

  <div class="set-body">
    <div class="set-col">
      {#if tab === 'look'}
        <h2 class="opt-group">{t('settings.look.group')}</h2>
        <OptionRow glyph={prefs.theme === 'dark' ? 'moon' : 'sun'} title={t('settings.look.theme')} desc={t('settings.look.theme_desc')}>
          <div class="seg" role="radiogroup" aria-label={t('settings.look.theme')}>
            <button type="button" role="radio" aria-checked={prefs.theme === 'dark'} class:active={prefs.theme === 'dark'} onclick={() => setTheme('dark')}><Glyph name="moon" size={12} /> {t('settings.look.dark')}</button>
            <button type="button" role="radio" aria-checked={prefs.theme === 'light'} class:active={prefs.theme === 'light'} onclick={() => setTheme('light')}><Glyph name="sun" size={12} /> {t('settings.look.light')}</button>
          </div>
        </OptionRow>
        <OptionRow glyph="fontSize" title={t('settings.look.zoom')} desc={t('settings.look.zoom_desc')}>
          <select class="inp" aria-label={t('settings.look.zoom')} value={prefs.zoom} onchange={(e) => setZoom(Number(e.currentTarget.value))}>
            {#each ZOOMS as z (z)}<option value={z}>{z} %</option>{/each}
          </select>
        </OptionRow>
        <OptionRow glyph="chat" title={t('settings.look.lang')} desc={t('settings.look.lang_desc')}>
          <select class="inp" aria-label={t('settings.look.lang')} value={i18n.locale} onchange={(e) => i18n.set(e.currentTarget.value)}>
            {#each LOCALES as [id, name] (id)}<option value={id}>{name}</option>{/each}
          </select>
        </OptionRow>

        <h2 class="opt-group">{t('settings.look.layout')}</h2>
        <OptionRow glyph="sidebarLeft" title={t('settings.look.collapse')} desc={t('settings.look.collapse_desc')}
          on={prefs.collapsed} onchange={(v) => prefs.set('collapsed', v)} />
        <OptionRow glyph="chat" title={t('settings.look.ai_width')} desc={t('settings.look.ai_width_desc')}>
          <span class="mono small muted">{prefs.aiWidth} px</span>
          <button type="button" class="btn sm" disabled={prefs.aiWidth === 380} onclick={() => prefs.set('aiWidth', 380)}>{t('settings.default')}</button>
        </OptionRow>
      {:else if tab === 'perf'}
        <h2 class="opt-group">{t('settings.perf.live')}</h2>
        <OptionRow glyph="speed" title={t('settings.perf.interval')} desc={t('settings.perf.interval_desc')}>
          <IntervalSelect />
        </OptionRow>
        <OptionRow glyph="pause" title={t('settings.perf.idle')} desc={t('settings.perf.idle_desc')}>
          <select class="inp" aria-label={t('settings.perf.idle_label')} value={prefs.idleMs} onchange={(e) => sys.setIdle(Number(e.currentTarget.value))}>
            {#each IDLE as [ms, label] (ms)}<option value={ms}>{label}</option>{/each}
          </select>
        </OptionRow>
        <OptionRow glyph="history" title={t('settings.perf.history')} desc={t('settings.perf.history_desc')}>
          <select class="inp" aria-label={t('settings.perf.history')} value={historyLen()} onchange={(e) => sys.setHistory(Number(e.currentTarget.value))}>
            {#each HIST as [ms, label] (ms)}<option value={ms}>{t('settings.perf.history_opt', { label, size: fmtBytes(historyPoints(ms) * perPoint) })}</option>{/each}
          </select>
        </OptionRow>

        <h2 class="opt-group">{t('settings.perf.disk')}</h2>
        <OptionRow glyph="disk" title={t('settings.perf.measure')} desc={t('settings.perf.measure_desc')}
          on={prefs.appsMeasure} onchange={(v) => prefs.set('appsMeasure', v)} />
      {:else if tab === 'pages'}
        <h2 class="opt-group">{t('settings.pages.startup')}</h2>
        <OptionRow glyph="startup" title={t('settings.pages.sources')} desc={t('settings.pages.sources_desc')}>
          {#snippet below()}
            <!-- tích trực tiếp các nguồn (cùng chip với trang Khởi động): thấy ngay đang gồm những gì -->
            <div class="chips set-kinds" role="group" aria-label={t('settings.pages.sources')}>
              {#each KIND_ORDER as k (k)}
                {@const on = kindOn(k)}
                {@const last = on && startupKinds.length === 1}
                <button type="button" class="chip" class:active={on} aria-pressed={on} disabled={last} title={last ? t('settings.pages.sources_last') : ''} onclick={() => toggleStartupKind(k)}>
                  {#if on}<Glyph name="check" size={10} />{/if} {KIND_LABELS[k]}{#if store.loaded} <span class="count">{fmtInt(kindCounts[k] || 0)}</span>{/if}
                </button>
              {/each}
            </div>
          {/snippet}
          <div class="seg" role="group" aria-label={t('settings.pages.sources_preset')}>
            <button type="button" class:active={startupPreset === 'tm'} aria-pressed={startupPreset === 'tm'} onclick={() => setStartupKinds(DEFAULT_KINDS)} title={t('settings.pages.preset_tm_tip')}>{t('settings.pages.preset_tm')}</button>
            <button type="button" class:active={startupPreset === 'all'} aria-pressed={startupPreset === 'all'} onclick={() => setStartupKinds(KIND_ORDER)} title={t('settings.pages.preset_all_tip')}>{t('settings.pages.preset_all')}</button>
          </div>
        </OptionRow>

        <h2 class="opt-group">{t('settings.pages.procs')}</h2>
        <OptionRow glyph="warning" title={t('settings.pages.ask_kill')} desc={t('settings.pages.ask_kill_desc')}
          on={askKill} onchange={setAskKill} />

        <h2 class="opt-group">{t('settings.pages.apps')}</h2>
        <OptionRow glyph="history" title={t('settings.pages.stale')} desc={t('settings.pages.stale_desc')}>
          <select class="inp" aria-label={t('settings.pages.stale_label')} value={prefs.staleDays} onchange={(e) => prefs.set('staleDays', Number(e.currentTarget.value))}>
            {#each STALE as d (d)}<option value={d}>{t('settings.pages.days', { count: d })}</option>{/each}
          </select>
        </OptionRow>
        <OptionRow glyph="delete" title={t('settings.pages.leftover')} desc={t('settings.pages.leftover_desc')}>
          {#snippet below()}
            {#if prefs.leftoverMode === 'permanent'}<span class="small warn-text"><Glyph name="warning" size={11} /> {t('settings.pages.leftover_warn')}</span>{/if}
          {/snippet}
          <select class="inp" aria-label={t('settings.pages.leftover_label')} value={prefs.leftoverMode} onchange={(e) => prefs.set('leftoverMode', e.currentTarget.value === 'permanent' ? 'permanent' : 'recycle')}>
            {#each LEFTOVER as [id, label] (id)}<option value={id}>{label}</option>{/each}
          </select>
        </OptionRow>
      {:else if tab === 'ai'}
        <h2 class="opt-group">{t('settings.ai.connect')}</h2>
        {#if ai.saveStatus}
          <p class="small opt-status" class:ai-error={ai.saveStatus.error} class:ai-connected={!ai.saveStatus.error} role="status">
            <Glyph name={ai.saveStatus.error ? 'warning' : 'check'} size={12} /> {ai.saveStatus.text}
          </p>
        {/if}
        <AiSettings />

        <h2 class="opt-group">{t('settings.ai.usage')}</h2>
        <OptionRow glyph="chat" title={t('settings.ai.open')} desc={ai.cfg ? `${PROVIDERS[ai.cfg.provider]} · ${ai.cfg.providers[ai.cfg.provider]?.model || t('settings.ai.no_model')} · Ctrl+J` : t('settings.ai.open_desc')}>
          <button type="button" class="btn sm" onclick={() => ai.toggle(true)}><Glyph name="chat" size={12} /> {t('settings.open')}</button>
        </OptionRow>
        <OptionRow glyph="shield" title={t('settings.ai.confirm')} desc={t('settings.ai.confirm_desc')}
          on={true} disabled />
        {#snippet keepBelow()}
          {#if !ai.cfg && ai.loadError}
            <span class="small warn-text">{t('settings.ai.load_error', { error: ai.loadError })}</span>
            <span class="opt-actions"><button type="button" class="btn xs" onclick={() => ai.loadConfig()}>{t('settings.retry')}</button></span>
          {:else if ai.keepLeft && ai.cfg && !ai.cfg.keep_chats}
            <span class="small warn-text"><Glyph name="warning" size={11} /> {t('ai.chats.off_partial')}</span>
            <span class="opt-actions"><button type="button" class="btn xs" disabled={keepBusy} onclick={() => setKeep(false)}>{t('settings.retry')}</button></span>
          {:else if ai.cfg?.keep_chats}
            {#if ai.saveError}<span class="small warn-text"><Glyph name="warning" size={11} /> {t('ai.chats.save_failed_line', { error: ai.saveError })}</span>{/if}
            {#if ai.chatsError}
              <span class="small warn-text"><Glyph name="warning" size={11} /> {t('ai.chats.list_failed')}. {ai.chatsError}</span>
              <span class="opt-actions"><button type="button" class="btn xs" onclick={() => ai.loadChats()}>{t('settings.retry')}</button></span>
            {:else if ai.chats && ai.savedCount}
              <span class="faint small">{t('settings.ai.keep_count', { count: ai.savedCount })}</span>
              <span class="opt-actions">
                <button type="button" class="btn xs danger" onclick={() => ai.clearChats()}><Glyph name="delete" size={11} /> {t('ai.chats.clear')}</button>
              </span>
            {/if}
          {/if}
        {/snippet}
        <OptionRow glyph="history" title={t('settings.ai.keep')} desc={t('settings.ai.keep_desc', { n: MAX_SAVED_CHATS })}
          on={!!ai.cfg?.keep_chats} stateLabel={ai.cfg ? '' : '–'} pending={keepBusy} disabled={!ai.cfg} onchange={setKeep} below={keepBelow} />
      {:else if tab === 'mcp'}
        <h2 class="opt-group">{t('settings.mcp.server')}</h2>
        <OptionRow glyph="robot" title={t('settings.mcp.server_title')} desc={t('settings.mcp.server_desc')}>
          {#if mcp}
            {#if mcp.exists}<span class="safety ok">{t(mcp.embedded ? 'settings.mcp.embedded' : 'settings.mcp.exists')}</span>
            {:else}<span class="safety warn">{t('settings.mcp.missing')}</span>{/if}
          {/if}
        </OptionRow>
        {#if mcp}
          <OptionRow glyph="folder" title={t('settings.mcp.path')} desc={mcp.path}>
            {#snippet below()}
              <span class="faint small">{mcp.embedded ? t('settings.mcp.path_embedded', { dir: LOCAL_DIR }) : t('settings.mcp.path_dev', { path: LOCAL_DIR + '\\fomeg-windows-app-mcp.exe' })}</span>
            {/snippet}
            <button type="button" class="btn sm" onclick={() => copy(mcp.path, t('settings.what.path'))}><Glyph name="copy" size={12} /> {t('settings.copy')}</button>
          </OptionRow>
          {#if !mcp.live}<p class="note warn"><Glyph name="warning" size={13} /> {t('settings.mcp.not_live')}</p>{/if}
          {#if mcp.embedded && !mcp.exists}
            <div class="note warn" role="alert">
              <span><Glyph name="warning" size={13} /> {t('settings.mcp.gone')}{#if extractError} {extractError}{/if}</span>
              <button type="button" class="btn sm" disabled={extracting} onclick={extractMcp}>{#if extracting}<span class="spin xs" aria-hidden="true"></span>{/if} {t('settings.mcp.extract')}</button>
            </div>
          {:else if !mcp.exists}
            <p class="note warn"><Glyph name="warning" size={13} /> {t('settings.mcp.no_exe')} <span class="mono">npm run build:mcp</span> {t('settings.mcp.no_exe_after')}</p>
          {/if}

          <h2 class="opt-group">{t('settings.mcp.connect')}</h2>
          <OptionRow glyph="apps" title={t('settings.mcp.client')} desc={t('settings.mcp.client_desc')}>
            <select class="inp" aria-label={t('settings.mcp.client_label')} value={client} onchange={(e) => pickClient(e.currentTarget.value)}>
              {#each MCP_CLIENTS as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
            </select>
          </OptionRow>
          {#if cl}
            <div class="opt-card mcp-guide">
              <ol class="mcp-steps">
                {#each cl.steps as s, i (i)}<li>{s}</li>{/each}
              </ol>
              {#each cl.blocks as b, bi (bi)}
                {@const text = b.text(mcp.path)}
                <div class="cmd-block">
                  <div class="cmd-head">
                    <span class="lbl">{b.label}</span>
                    <button type="button" class="btn xs" onclick={() => copy(text, b.label.toLocaleLowerCase(i18n.intl))}><Glyph name="copy" size={11} /> {t('settings.copy')}</button>
                  </div>
                  <pre class="mono">{text}</pre>
                </div>
              {/each}
              <div class="mcp-file small">
                <span class="muted">{t('settings.mcp.config_file')}</span> <span class="mono">{cl.file}</span>
              </div>
            </div>
          {/if}
        {:else}
          <p class="faint small">{t('settings.mcp.loading')}</p>
        {/if}
      {:else if tab === 'win'}
        <h2 class="opt-group">{t('settings.win.restart')}</h2>
        <OptionRow glyph="refresh" title={t('settings.win.restart_apps')} desc={t('settings.win.restart_apps_desc')}
          on={store.settings.restart_apps} pending={store.restartPending} disabled={!store.settingsLoaded} onchange={(v) => store.setRestartApps(v)} />

        <h2 class="opt-group">{t('settings.win.this_app')}</h2>
        {#snippet trayBelow()}
          {#if store.settings.admin_session}<span class="faint small">{t('settings.win.tray_admin')}</span>{/if}
        {/snippet}
        <OptionRow glyph="close" title={t('settings.win.tray')} desc={t('settings.win.tray_desc')}
          on={prefs.trayOnClose} onchange={(v) => { prefs.set('trayOnClose', v); api.setCloseToTray(v).catch(() => {}); }} below={trayBelow} />
        <OptionRow glyph="admin" title={t('settings.admin.title')} desc={!store.settings.is_admin ? t('settings.admin.no_desc') : store.settings.admin_session ? t('settings.admin.yes_desc') : t('settings.admin.always_desc')}>
          {#if store.settingsLoaded}
            {#if store.settings.is_admin}
              <span class="safety ok">{t('settings.admin.yes')}</span>
            {:else}
              <button type="button" class="btn sm primary" disabled={admin.busy} onclick={() => admin.relaunch()}><Glyph name="admin" size={12} /> {t('shell.admin.relaunch')}</button>
            {/if}
          {/if}
        </OptionRow>
        <OptionRow glyph="shield" title={t('settings.admin.ask')} desc={t('settings.admin.ask_desc')}
          on={prefs.askAdmin} onchange={(v) => prefs.set('askAdmin', v)} />
        {#snippet autoBelow()}
          {#if autoErr}<span class="small warn-text">{t('settings.win.autostart_load_err')}: {autoErr}</span>
          {:else}
            {#if autoLocked}<span class="small warn-text">{autostartWhy(auto)}</span>
            {:else if auto?.state === 'disabled'}<span class="small warn-text">{t('settings.win.autostart_disabled')}</span>
            {:else if auto?.state === 'changed'}<span class="small warn-text">{t('settings.win.autostart_changed', { target: auto.target || '–' })}</span>{/if}
          {/if}
          {#if autoErr || autoRemovable}
            <span class="opt-actions">
              {#if autoErr}<button type="button" class="btn xs" onclick={loadAutostart}>{t('settings.retry')}</button>{/if}
              {#if autoRemovable}<button type="button" class="btn xs" disabled={autoBusy} title={t('settings.win.autostart_remove_tip')} onclick={() => setAutostart(false)}>{t('settings.win.autostart_remove')}</button>{/if}
            </span>
          {/if}
        {/snippet}
        <OptionRow glyph="power" title={t('settings.win.autostart')} desc={t('settings.win.autostart_desc')}
          on={auto?.state === 'on'} stateLabel={auto ? '' : '–'} pending={autoBusy} disabled={!auto || autoLocked}
          onchange={setAutostart} below={autoBelow} />
      {:else if tab === 'keys'}
        {#each KEYS as [group, rows], gi (gi)}
          <h2 class="opt-group">{group}</h2>
          <div class="opt-card">
            {#each rows as [k, what], ki (ki)}
              <div class="key-row"><span class="key-what">{what}</span><span class="kbd-set mono">{k}</span></div>
            {/each}
          </div>
        {/each}
      {:else if tab === 'logs'}
        <h2 class="opt-group">{t('settings.logs.group')}</h2>
        <OptionRow glyph="document" title={t('settings.logs.file')} desc={store.settings.log_path || LOCAL_DIR + '\\log.txt'}>
          {#snippet below()}<span class="faint small">{t('settings.logs.file_desc')}</span>{/snippet}
          <button type="button" class="btn sm" onclick={() => store.openLog()}><Glyph name="open" size={12} /> {t('settings.logs.open')}</button>
          <button type="button" class="btn sm" disabled={!store.settings.log_dir} onclick={() => api.duOpen(store.settings.log_dir, true).catch((e) => toasts.error(t('settings.about.open_failed'), [errText(e)]))}><Glyph name="folder" size={12} /> {t('settings.logs.open_dir')}</button>
        </OptionRow>
        <OptionRow glyph="folder" title={t('settings.logs.dir')} desc={store.settings.log_dir || LOCAL_DIR}>
          {#snippet below()}<span class="faint small">{store.settings.log_dir_custom ? t('settings.logs.dir_custom') : t('settings.logs.dir_default')}</span>{/snippet}
          {#if store.settings.log_dir_custom}
            <button type="button" class="btn sm" disabled={logBusy} onclick={() => changeLogDir(null)}>{t('settings.logs.reset')}</button>
          {/if}
          <button type="button" class="btn sm" disabled={logBusy} onclick={pickLogDir}>{#if logBusy}<span class="spin xs"></span>{/if} {t('settings.logs.change')}</button>
        </OptionRow>
      {:else if tab === 'about'}
        <h2 class="opt-group">{t('settings.about.app')}</h2>
        <OptionRow glyph="info" title="Vietnamese's Ultimate W App" desc={t('settings.about.app_desc')}>
          {#snippet below()}{#if updater.info?.enabled && !store.settings.exe_protected}<span class="small warn-text"><Glyph name="warning" size={11} /> {t('settings.about.outside')}</span>{/if}{/snippet}
          <span class="mono small muted">{APP_VERSION}</span>
        </OptionRow>
        {#if updater.info?.enabled}
          <OptionRow glyph="refresh" title={t('settings.about.update')} desc={t('settings.about.update_desc')}
            on={prefs.updateAuto} onchange={(v) => prefs.set('updateAuto', v)} />
          <OptionRow glyph="download" title={t('update.set.check')} desc={updater.avail ? t('update.set.avail', { v: updater.avail.version }) : updater.lastCheck ? t('update.set.latest_at', { time: new Date(updater.lastCheck).toLocaleTimeString(i18n.intl, { hour: '2-digit', minute: '2-digit' }) }) : t('update.set.never')}>
            {#snippet below()}{#if updater.error}<span class="small ai-error">{updater.error}</span>{/if}{/snippet}
            {#if updater.avail}
              <button type="button" class="btn sm primary" disabled={updater.phase !== 'idle'} onclick={() => updater.open()}><Glyph name="download" size={12} /> {t('update.btn.install')}</button>
            {/if}
            <button type="button" class="btn sm" disabled={updater.checking || updater.phase !== 'idle'} onclick={() => updater.check({ manual: true })}>{#if updater.checking}<span class="spin xs"></span>{/if} {t('update.set.check_now')}</button>
          </OptionRow>
        {:else}
          <OptionRow glyph="refresh" title={t('settings.about.update')} desc={t('update.set.self_built')} on={false} disabled />
        {/if}
        <OptionRow glyph="folder" title={t('settings.about.data')} desc={dataDir || LOCAL_DIR}>
          {#snippet below()}<span class="faint small">{t('settings.about.data_desc')}</span>{/snippet}
          <button type="button" class="btn sm" disabled={!dataDir} onclick={() => api.duOpen(dataDir, true).catch((e) => toasts.error(t('settings.about.open_failed'), [errText(e)]))}><Glyph name="folder" size={12} /> {t('settings.open')}</button>
        </OptionRow>
        <OptionRow glyph="document" title={t('settings.about.oss')} desc={t('settings.about.oss_desc')}>
          <button type="button" class="btn sm" aria-expanded={!!notices} onclick={toggleNotices}>{notices ? t('settings.about.oss_hide') : t('settings.about.oss_show')}</button>
        </OptionRow>
        {#if notices}
          <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
          <pre class="mono oss-text" tabindex="0" role="region" aria-label={t('settings.about.oss')}>{notices}</pre>
        {/if}

        <h2 class="opt-group machine-head">
          {t('settings.m.this')}
          {#if info}<button type="button" class="btn xs" onclick={() => copy(machineText(info), t('settings.what.machine'))}><Glyph name="copy" size={11} /> {t('settings.copy_all')}</button>{/if}
        </h2>
        {#if info}
          <div class="machine-grid">
            <div class="opt-card">
              <h3 class="mc-head"><Glyph name="monitor" size={14} /> {t('settings.m.machine')}</h3>
              <dl class="props about">
                <dt>Model</dt><dd>{info.system || '–'}</dd>
                <dt>{t('settings.m.host')}</dt><dd>{info.hostname}</dd>
                <dt>{t('settings.m.board')}</dt><dd>{info.board || '–'}</dd>
                <dt>BIOS</dt><dd>{info.bios || '–'}</dd>
                <dt>{t('settings.m.screen')}</dt><dd>{screenText()}</dd>
              </dl>
            </div>
            <div class="opt-card">
              <h3 class="mc-head"><Glyph name="apps" size={14} /> Windows</h3>
              <dl class="props about">
                <dt>{t('settings.m.version')}</dt><dd>{info.os}</dd>
                <dt>{t('settings.m.installed')}</dt><dd>{day(info.os_installed_ms)}</dd>
                <dt>{t('settings.m.boot')}</dt><dd>{dayTime(info.boot_ms)}</dd>
                <dt>{t('settings.m.uptime')}</dt><dd>{since(info.boot_ms, sys.now)}</dd>
                <dt>{t('settings.m.account')}</dt><dd>{info.user || '–'}{store.settings.is_admin ? ' · Admin' : ''}</dd>
              </dl>
            </div>
            <div class="opt-card">
              <h3 class="mc-head"><Glyph name="processor" size={14} /> {t('settings.m.cpu')}</h3>
              <dl class="props about">
                <dt>CPU</dt><dd>{info.cpu_name}</dd>
                <dt>{t('settings.m.cores')}</dt><dd>{t('settings.m.cores_val', { cores: info.cores, threads: info.logical })}</dd>
                <dt>{t('settings.m.base')}</dt><dd>{info.base_mhz ? `${ghz(info.base_mhz)} GHz` : '–'}</dd>
              </dl>
            </div>
            <div class="opt-card">
              <h3 class="mc-head"><NavIcon name="memory" size={15} /> {t('settings.m.memory')}</h3>
              <dl class="props about">
                <dt>{t('settings.m.total')}</dt><dd>{memText(info)}</dd>
                {#each info.mem_modules as m, i (i)}
                  <dt title={m.slot}>{m.slot}</dt><dd>{fmtBytes(m.size)} {m.kind} {m.form}{m.speed ? ` · ${m.speed} MT/s` : ''}{m.maker ? ` · ${m.maker}` : ''}</dd>
                {/each}
              </dl>
            </div>
            <div class="opt-card">
              <h3 class="mc-head"><Glyph name="gpu" size={14} /> {t('settings.m.graphics')}</h3>
              <dl class="props about">
                {#each info.gpus || [] as g (g.id)}
                  <dt>GPU {g.id}</dt><dd>{g.name}{g.ded_total ? ` · ${fmtBytes(g.ded_total)} VRAM` : ''}</dd>
                {:else}
                  <dt>GPU</dt><dd class="faint">{t('settings.m.unreadable')}</dd>
                {/each}
              </dl>
            </div>
            <div class="opt-card">
              <h3 class="mc-head"><Glyph name="disk" size={14} /> {t('settings.m.disks')}</h3>
              <dl class="props about">
                {#each info.disks as d (d.id)}
                  <dt>{t('settings.m.disk', { id: d.id })}</dt><dd>{[d.model || d.name, fmtBytes(d.size), diskType(d)].filter(Boolean).join(' · ')}</dd>
                {/each}
              </dl>
            </div>
          </div>
        {:else}
          <p class="faint small">{t('settings.m.loading')}</p>
        {/if}
      {/if}
    </div>
  </div>
</section>
