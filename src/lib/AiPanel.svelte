<script>
  // Panel trợ lý AI bên phải: luồng trò chuyện, cài đặt và kéo để đổi độ rộng.
  import { tick, untrack } from 'svelte';
  import { ai, PROVIDERS } from './ai.svelte.js';
  import { prefs } from './prefs.svelte.js';
  import { renderMarkdown, parseActionBlocks } from './markdown.js';
  import { copyText, fmtInt } from './format.js';
  import { toasts } from './toasts.svelte.js';
  import Glyph from './Glyph.svelte';
  import AiSettings from './AiSettings.svelte';
  import AiChatList from './AiChatList.svelte';
  import { t, hasT } from './i18n.svelte.js';

  // gợi ý + lời chào theo trang đang mở (ai.help.<trang>, ai.suggest.<trang>.1..n); chip gợi ý được GỬI cho model
  const SUGGEST_N = { disk: 3, ports: 3, apps: 3, cleanup: 3, env: 3, general: 4 };
  const helpPage = $derived(
    ai.diskSuggest ? 'disk' : ai.portsSuggest ? 'ports' : ai.appsSuggest ? 'apps' : ai.cleanupSuggest ? 'cleanup' : ai.envSuggest ? 'env' : 'general'
  );
  const pageHelp = $derived([
    t(`ai.help.${helpPage}`),
    Array.from({ length: SUGGEST_N[helpPage] }, (_, i) => t(`ai.suggest.${helpPage}.${i + 1}`)),
  ]);
  // nhãn bước tra cứu: dịch theo tên tool, tool lạ -> nhãn của backend
  const toolLabel = (s) => (hasT(`ai.tool.${s.name}`) ? t(`ai.tool.${s.name}`) : s.label);

  let list = $state();
  let input = $state();
  const provider = $derived(ai.cfg?.provider);

  $effect(() => {
    ai.focusTick;
    const composer = input;
    tick().then(() => composer?.focus());
  });

  // Báo cho trình đọc màn hình khi một câu trả lời vừa xong (chữ đang chạy ra thì không đọc). Không báo khi mở lại cuộc cũ hay bấm Dừng;
  // lỗi đã có role="alert".
  let answered = $state(false);
  let asked = false;
  $effect(() => {
    const busy = ai.busy;
    const last = untrack(() => ai.msgs.at(-1));
    answered = !busy && asked && last?.role === 'assistant' && last.stop !== 'cancelled';
    asked = busy;
  });

  // tự cuộn khi có nội dung mới
  $effect(() => {
    const last = ai.msgs[ai.msgs.length - 1];
    last?.text; last?.thinking; last?.tools?.length; ai.msgs.length;
    if (ai.stick && list) tick().then(() => { if (list) list.scrollTop = list.scrollHeight; });
  });
  // khung chat vừa hiện lại (sau Cài đặt, danh sách cuộc đã lưu, đóng mở panel): về chỗ đang đọc
  $effect(() => {
    if (list && !ai.stick) list.scrollTop = ai.scrollTop;
  });
  function onScroll() {
    ai.scrollTop = list.scrollTop;
    ai.stick = list.scrollHeight - list.scrollTop - list.clientHeight < 40;
  }

  // đang bấm hoặc bôi đen chữ trong câu trả lời đang chạy: tạm giữ chữ mới (xem ai.hold)
  let pressed = false;
  function checkHold() {
    const sel = getSelection();
    const live = list?.querySelector('.msg.bot.live');
    ai.hold(!!live && (pressed || (!!sel && !sel.isCollapsed && live.contains(sel.anchorNode))));
  }
  function press(on) {
    pressed = on;
    checkHold();
  }
  $effect(() => {
    if (list) return () => { pressed = false; ai.hold(false); };
  });

  // nút "Xem lại…" trong thẻ đề xuất hành động (HTML do markdown.js tạo, nên bắt sự kiện ở danh sách) -> ActionReview
  function listClick(e) {
    const btn = e.target.closest?.('button[data-act]');
    if (!btn) return;
    const id = +btn.closest('[data-msg]')?.dataset.msg;
    const m = ai.msgs.find((x) => x.id === id);
    const block = m && parseActionBlocks(m.text, { done: !m.streaming })[+btn.dataset.idx];
    if (block?.items.length && block.kind === btn.dataset.act) ai.review = { ...block, at: m.streaming ? Date.now() : m.at || 0 };
  }

  function key(e) {
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      ai.send();
    }
  }
  function autosize() {
    if (!input) return;
    input.style.height = 'auto';
    input.style.height = Math.min(160, input.scrollHeight) + 'px';
  }
  $effect(() => { ai.draft; input; tick().then(autosize); });

  async function copy(m) {
    if (await copyText(m.text)) toasts.success(t('ai.toast.copied'));
    else toasts.error(t('ai.toast.copy_failed'));
  }

  /** "12.345 → 300 token". Claude báo riêng phần đọc lại từ bộ đệm (rẻ hơn nhiều): cộng vào tổng và ghi rõ. */
  function usageText(u) {
    if (u?.input_tokens == null || u.output_tokens == null) return '';
    const cached = u.cache_read_input_tokens || 0;
    const input = fmtInt(u.input_tokens + cached + (u.cache_creation_input_tokens || 0));
    const output = fmtInt(u.output_tokens);
    return cached ? t('ai.usage_cached', { input, output, cached: fmtInt(cached) }) : t('ai.usage', { input, output });
  }
  /** Ghi chú dưới một câu trả lời; mã lạ -> không hiện gì. */
  function noteText(code) {
    if (code === 'no_lookups') return t('ai.no_lookups');
    if (code === 'short_context') return t('ai.short_context');
    return '';
  }

  /** Vì sao câu trả lời dừng ở đó; dừng bình thường hoặc mã lạ -> không hiện gì. */
  function stopText(stop) {
    if (stop === 'cancelled') return t('ai.stopped');
    if (stop === 'max_tokens' || stop === 'length') return t('ai.cut.length');
    if (stop === 'model_context_window_exceeded') return t('ai.cut.context');
    if (stop === 'content_filter') return t('ai.cut.filter');
    return '';
  }
  const canContinue = (m) => (m.stop === 'max_tokens' || m.stop === 'length') && m.text.trim();
  /** Nhãn một bước tra cứu: đang xem / đã xem / đã dừng. */
  const toolText = (s) => {
    const label = toolLabel(s);
    if (s.stopped) return t('ai.tools.stopped', { label });
    return s.done ? t('ai.tools.done', { label }) : t('ai.tools.running', { label });
  };

  // "pid: 42, name: chrome" – tham số gọn của một lần tra cứu
  const argText = (a) => Object.entries(a || {}).map(([k, v]) => `${k}: ${typeof v === 'object' ? JSON.stringify(v) : v}`).join(', ');

  // kéo mép trái để đổi độ rộng (320–600 px)
  function startResize(e) {
    e.preventDefault();
    const x0 = e.clientX;
    const w0 = prefs.aiWidth;
    const tgt = e.currentTarget;
    tgt.setPointerCapture(e.pointerId);
    let w = w0;
    const move = (ev) => { w = Math.max(320, Math.min(600, Math.round(w0 - (ev.clientX - x0)))); prefs.aiWidth = w; };
    const up = () => {
      tgt.removeEventListener('pointermove', move);
      tgt.removeEventListener('pointerup', up);
      tgt.removeEventListener('pointercancel', up);
      prefs.set('aiWidth', w);
    };
    tgt.addEventListener('pointermove', move);
    tgt.addEventListener('pointerup', up);
    tgt.addEventListener('pointercancel', up);
  }
  function resizeKey(e) {
    if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
      e.preventDefault();
      prefs.set('aiWidth', Math.max(320, Math.min(600, prefs.aiWidth + (e.key === 'ArrowLeft' ? 20 : -20))));
    }
  }
  function panelKey(e) {
    if (e.key !== 'Escape') return;
    if (ai.showSettings) { e.stopPropagation(); ai.showSettings = false; }
    else if (ai.showChats) { e.stopPropagation(); ai.toggleChats(false); }
  }
  function toggleSettings() {
    ai.showSettings = !ai.showSettings;
    if (ai.showSettings) ai.showChats = false;
  }
</script>

{#snippet again()}
  {#if ai.unanswered >= 0}
    <button type="button" class="btn sm msg-again" disabled={!ai.ready || ai.saving} onclick={() => ai.retry()}><Glyph name="refresh" size={12} /> {t('ai.retry')}</button>
  {/if}
{/snippet}

<svelte:window onpointerup={() => press(false)} onpointercancel={() => press(false)} />
<svelte:document onselectionchange={checkHold} />

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<aside class="ai" style="width:{prefs.aiWidth}px" aria-label={t('ai.title')} onkeydown={panelKey}>
  <button type="button" class="ai-resizer" aria-label={t('ai.panel.resize_aria')} title={t('ai.panel.resize_tip')} onpointerdown={startResize} onkeydown={resizeKey}></button>
  <div class="sr-only" role="status">{answered && ai.msgs.length ? t('ai.answered') : ''}</div>
  <header class="ai-head">
    <span class="ai-logo"><Glyph name="chat" size={15} /></span>
    <div class="ai-title grow">
      <h2>{t('ai.title')}</h2>
      {#if ai.subtitle}<p class="muted small" title={ai.subtitle}>{ai.subtitle}</p>{/if}
    </div>
    <button type="button" class="icon-btn" title={t('ai.panel.new_chat')} aria-label={t('ai.panel.new_chat')} onclick={() => ai.startNew()}><Glyph name="add" size={14} /></button>
    {#if ai.cfg?.keep_chats}
      <button type="button" class="icon-btn" class:on={ai.showChats} title={t('ai.panel.chats')} aria-label={t('ai.panel.chats')} aria-pressed={ai.showChats} onclick={() => ai.toggleChats()}><Glyph name="history" size={14} /></button>
    {/if}
    <button type="button" class="icon-btn" class:on={ai.showSettings} title={t('ai.panel.settings')} aria-label={t('ai.panel.settings')} aria-pressed={ai.showSettings} onclick={toggleSettings}><Glyph name="settings" size={15} /></button>
    <button type="button" class="icon-btn" title={t('ai.panel.close_tip')} aria-label={t('ai.panel.close_aria')} onclick={() => ai.toggle(false)}><Glyph name="close" size={13} /></button>
  </header>

  {#if ai.showSettings}
    <div role="status">
      {#if ai.saveStatus}
        <p class="ai-save-status small" class:ai-error={ai.saveStatus.error}>
          <Glyph name={ai.saveStatus.error ? 'warning' : 'check'} size={12} /> {ai.saveStatus.text}
        </p>
      {/if}
    </div>
    <div class="ai-settings">
      <AiSettings />
      <button type="button" class="btn" onclick={() => (ai.showSettings = false)}>{t('ai.panel.done')}</button>
    </div>
  {:else if ai.showChats}
    <AiChatList />
  {:else}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="ai-list" bind:this={list} onscroll={onScroll} onclick={listClick} onpointerdown={() => press(true)}>
      {#if !ai.msgs.length}
        {#if ai.restoring}
          <div class="ai-empty" role="status">
            <span class="spin sm"></span>
            <p class="muted small">{t('ai.chats.opening')}</p>
          </div>
        {:else}
          <div class="ai-empty">
            <span class="ai-big"><Glyph name="chat" size={28} /></span>
            <p class="muted">{pageHelp[0]}</p>
            {#if ai.ready}
              <div class="sugg">
                {#each pageHelp[1] as s (s)}<button type="button" class="chip" disabled={ai.saving} onclick={() => ai.send(s)}>{s}</button>{/each}
              </div>
            {/if}
          </div>
        {/if}
      {:else if ai.dropped}
        <p class="faint small ai-dropped">{t('ai.chats.dropped', { count: ai.dropped })}</p>
      {/if}
      {#each ai.msgs as m, i (m.id)}
        {#if m.role === 'user'}
          <div class="msg user">{m.text}{#if m.disk}<span class="msg-tag"><Glyph name="disk" size={10} /> {t('ai.msg.with_disk')}</span>{/if}{#if m.ports}<span class="msg-tag"><Glyph name="network" size={10} /> {t('ai.msg.with_ports')}</span>{/if}{#if m.cleanup}<span class="msg-tag"><Glyph name="delete" size={10} /> {t('ai.msg.with_cleanup')}</span>{/if}</div>
        {:else if m.role === 'error'}
          <div class="msg err" role="alert"><Glyph name="warning" size={13} /> <span>{m.text}</span></div>
          {#if i === ai.msgs.length - 1}{@render again()}{/if}
        {:else}
          <div class="msg bot" class:live={m.streaming} data-msg={m.id}>
            {#if m.tools?.length}
              <div class="ai-tools" aria-label={t('ai.tools.aria')}>
                {#each m.tools as s (s.id)}
                  <div class="ai-tool" class:fail={s.done && !s.ok} title={argText(s.args)}>
                    {#if s.stopped}<Glyph name="stop" size={10} />{:else if !s.done}<span class="spin xs"></span>{:else if s.ok}<Glyph name="check" size={10} />{:else}<Glyph name="warning" size={10} />{/if}
                    <span>{toolText(s)}</span>
                    {#if argText(s.args)}<span class="faint ellipsis">· {argText(s.args)}</span>{/if}
                  </div>
                {/each}
              </div>
            {/if}
            {#if m.text}
              <!-- renderMarkdown escape HTML trước rồi mới thêm thẻ của chính nó -->
              <div class="md">{@html renderMarkdown(m.text, { done: !m.streaming })}</div>
            {/if}
            {#if m.retrying}
              <div class="thinking muted small" role="status"><span class="spin sm"></span> {t('ai.retrying')}</div>
            {:else if m.thinking && !m.text}
              <div class="thinking muted small"><span class="spin sm"></span> {t('ai.thinking')}</div>
            {:else if m.streaming && !m.text}
              <div class="thinking muted small"><span class="spin sm"></span> {t('ai.connecting')}</div>
            {:else if !m.streaming && stopText(m.stop)}
              <p class="msg-note muted small"><Glyph name="info" size={12} /> {stopText(m.stop)}</p>
            {:else if !m.streaming && !m.text.trim()}
              <p class="msg-note muted small">{t('ai.no_answer')}</p>
            {/if}
            {#each m.notes || [] as code (code)}
              {@const note = noteText(code)}
              {#if note}<p class="msg-note muted small"><Glyph name="info" size={12} /> {note}</p>{/if}
            {/each}
            {#if !m.streaming && m.text}
              <div class="msg-foot">
                <button type="button" class="icon-btn xs" title={t('ai.copy')} aria-label={t('ai.copy_aria')} onclick={() => copy(m)}><Glyph name="copy" size={12} /></button>
                {#if usageText(m.usage)}<span class="faint small">{usageText(m.usage)}</span>{/if}
              </div>
            {/if}
            {#if i === ai.msgs.length - 1 && !ai.busy}
              {#if canContinue(m)}
                <button type="button" class="btn sm msg-again" disabled={!ai.ready || ai.saving} onclick={() => ai.send(t('ai.continue_msg'))}>{t('ai.continue')}</button>
              {:else if m.stop === 'cancelled'}
                {@render again()}
              {/if}
            {/if}
          </div>
        {/if}
      {/each}
    </div>

    <footer class="ai-foot">
      {#if ai.cfg && !ai.ready && !ai.busy}
        <div class="setup-card">
          <b>{t('ai.setup.title', { provider: PROVIDERS[provider] })}</b>
          <p class="muted small">{t('ai.setup.missing', { list: ai.missingSettings.join(', ') })}</p>
          <button type="button" class="btn primary sm" onclick={() => (ai.showSettings = true)}><Glyph name="settings" size={13} /> {t('ai.setup.open')}</button>
        </div>
      {:else if ai.cfg}
        <div class="composer">
          <textarea bind:this={input} bind:value={ai.draft} onkeydown={key} oninput={autosize} rows="1" placeholder={t('ai.composer.placeholder')} aria-label={t('ai.composer.aria')}></textarea>
          {#if ai.busy}
            <button type="button" class="btn danger sm" title={t('ai.stop')} onclick={() => ai.cancel()}><Glyph name="stop" size={12} /> {t('ai.stop')}</button>
          {:else}
            <button type="button" class="btn primary sm" title={t('ai.send_tip')} disabled={ai.saving || ai.restoring || !ai.draft.trim()} onclick={() => ai.send()}><Glyph name="send" size={13} /></button>
          {/if}
        </div>
      {:else if ai.loadError}
        <div class="setup-card">
          <p class="ai-error" role="alert">{t('ai.load_error', { error: ai.loadError })}</p>
          <button type="button" class="btn primary sm" onclick={() => (ai.showSettings = true)}><Glyph name="settings" size={13} /> {t('ai.setup.open')}</button>
        </div>
      {/if}
    </footer>
  {/if}
</aside>
