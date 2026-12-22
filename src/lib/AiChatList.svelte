<script>
  // Danh sách "Cuộc trò chuyện đã lưu" trong panel trợ lý (Giữ cuộc trò chuyện khi đóng app): mở lại, xoá từng cuộc,
  // xoá tất cả. Dữ liệu ở store `ai` (ai.svelte.js); backend lưu mã hoá trong %LOCALAPPDATA%\fomeg-windows-app\chats.
  import { ai, MAX_SAVED_CHATS } from './ai.svelte.js';
  import Glyph from './Glyph.svelte';
  import { t, i18n } from './i18n.svelte.js';

  // cùng ngày: giờ:phút; ngày khác: ngày/tháng/năm
  function when(ms) {
    const d = new Date(ms);
    return d.toDateString() === new Date().toDateString()
      ? d.toLocaleTimeString(i18n.intl, { hour: '2-digit', minute: '2-digit' })
      : d.toLocaleDateString(i18n.intl, { day: '2-digit', month: '2-digit', year: 'numeric' });
  }
</script>

<div class="ai-chats">
  <div class="ai-chats-head">
    <b>{t('ai.chats.title')}</b>
    <span class="faint small">{t('ai.chats.hint', { n: MAX_SAVED_CHATS })}</span>
  </div>
  {#if ai.saveError}
    <p class="warn-text small"><Glyph name="warning" size={12} /> {t('ai.chats.save_failed_line', { error: ai.saveError })}</p>
  {/if}
  {#if ai.chatsError}
    <p class="warn-text small"><Glyph name="warning" size={12} /> {t('ai.chats.list_failed')}. {ai.chatsError}</p>
    <div><button type="button" class="btn sm" onclick={() => ai.loadChats()}>{t('ai.chats.retry')}</button></div>
  {:else if ai.chats === null}
    <p class="muted small" role="status"><span class="spin xs"></span> {t('ai.chats.loading')}</p>
  {:else if !ai.savedCount}
    <p class="muted small">{t('ai.chats.empty')}</p>
  {:else}
    <ul class="ai-chat-list">
      {#each ai.chats as c (c.id)}
        <li class="ai-chat-row" class:on={c.id === ai.chatId}>
          <button type="button" class="ai-chat-open" title={c.title} disabled={ai.restoring} aria-current={c.id === ai.chatId ? 'true' : undefined} onclick={() => ai.openChat(c.id)}>
            <span class="ai-chat-title ellipsis">{c.title}</span>
            <span class="faint small">{when(c.updated_ms)} · {t('ai.chats.turns', { count: c.turns })}</span>
          </button>
          <button type="button" class="icon-btn xs danger" title={t('ai.chats.delete')} aria-label={t('ai.chats.delete_aria', { title: c.title })} onclick={() => ai.deleteChat(c)}><Glyph name="delete" size={12} /></button>
        </li>
      {/each}
    </ul>
    {#if ai.chatsLocked}<p class="faint small">{t('ai.chats.locked', { count: ai.chatsLocked })}</p>{/if}
  {/if}
  <div class="ai-chats-foot">
    {#if ai.chats && ai.savedCount}
      <button type="button" class="btn sm danger" onclick={() => ai.clearChats()}><Glyph name="delete" size={12} /> {t('ai.chats.clear')}</button>
    {/if}
    <span class="grow"></span>
    <button type="button" class="btn sm" onclick={() => ai.toggleChats(false)}>{t('ai.panel.done')}</button>
  </div>
</div>
