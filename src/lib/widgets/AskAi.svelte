<script>
  // Hỏi trợ lý AI ngay từ Tổng quan: gõ câu hỏi hoặc bấm một câu gợi ý -> mở panel AI và gửi.
  import { ai } from '../ai.svelte.js';
  import { t } from '../i18n.svelte.js';
  import Glyph from '../Glyph.svelte';
  import Widget from './Widget.svelte';

  let { size = 'm' } = $props();
  let q = $state('');
  const hints = $derived(Array.from({ length: size === 'l' ? 4 : 2 }, (_, i) => t(`ai.suggest.general.${i + 1}`)));
  function send(text = q) {
    const s = (text || '').trim();
    if (!s) return;
    q = '';
    ai.askNow(s);
  }
</script>

<Widget title={t('dash.w.ai.name')} glyph="chat" onopen={() => ai.toggle(true)} openTip={t('shell.nav.ai_tip')}>
  <form class="wg-ask" onsubmit={(e) => { e.preventDefault(); send(); }}>
    <input class="input sm grow" bind:value={q} placeholder={t('dash.ai.placeholder')} aria-label={t('dash.ai.placeholder')} autocomplete="off" />
    <button type="submit" class="btn sm primary icon-only" disabled={!q.trim()} title={t('dash.ai.send')} aria-label={t('dash.ai.send')}><Glyph name="send" size={12} /></button>
  </form>
  <div class="chips wg-hints">
    {#each hints as h (h)}<button type="button" class="chip" onclick={() => send(h)} title={h}><span class="ellipsis">{h}</span></button>{/each}
  </div>
</Widget>
