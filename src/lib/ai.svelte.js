// Store trợ lý AI theo contract v3: cấu hình theo nhà cung cấp và luồng trò chuyện.
import * as api from './api.js';
import { prefs, loadPref, savePref } from './prefs.svelte.js';
import { errText } from './format.js';
import { du } from './du.svelte.js';
import { store } from './store.svelte.js';
import { cleanup } from './cleanup.svelte.js';
import { toasts } from './toasts.svelte.js';
import { t, labels } from './i18n.svelte.js';

export const PROVIDERS = labels({
  anthropic: 'ai.provider.anthropic',
  openai: 'ai.provider.openai',
  custom: 'ai.provider.custom',
});
// [id, nhãn]: phần tử [1] là getter nên `{#each EFFORTS as [id, label]}` đổi theo ngôn ngữ
export const EFFORTS = ['low', 'medium', 'high', 'xhigh', 'max'].map((id) => {
  const pair = [id];
  Object.defineProperty(pair, 1, { get: () => t(`ai.effort.${id}`), enumerable: true });
  return pair;
});

let seq = 0;
/** Danh sách cổng gửi lại sau khoảng này (ms) nếu vẫn hỏi từ trang Cổng. */
const PORTS_TTL = 60000;
// dạng c + base36: backend kiểm tra ^c[0-9a-z]{6,40}$ (tên tệp cuộc trò chuyện đã lưu) – đổi thì sửa cả core/ai/store.rs
const newChatId = () => 'c' + Date.now().toString(36) + Math.random().toString(36).slice(2, 6);
/** Số cuộc trò chuyện đã lưu tối đa (= MAX_CHATS trong core/ai/store.rs). */
export const MAX_SAVED_CHATS = 20;
const CHAT_ID_RE = /^c[0-9a-z]{6,40}$/; // = store::check_id
/** Cuộc trò chuyện đang mở trong panel (mở lại sau khi khởi động lại app). */
const CHAT_PREF = 'ui:aiChat';

/** Nhịp đưa chữ đang stream lên giao diện (ms). */
const FLUSH_MS = 60;

class Ai {
  cfg = $state(null);
  loadError = $state('');
  saveStatus = $state(null);
  modelLists = $state({});
  chatId = $state(newChatId());
  /** { id, role: 'user'|'assistant'|'error', text, streaming?, thinking?, retrying?, stop?, notes?, at?, ask? } – at = lúc trả lời
   *  xong (ms, 0 = không rõ); retrying = máy chủ báo lỗi tạm thời, đang chờ gửi lại; notes = mã các ghi chú dưới câu trả lời;
   *  ask = dữ liệu trang đã xin kèm câu hỏi này, để "Thử lại" xin lại đúng như vậy */
  msgs = $state([]);
  busy = $state(false); // đang chờ / đang stream
  #draft = $state('');
  #returned = false; // ô nhập đang giữ câu hỏi chưa được trả lời (lỗi, hoặc dừng khi chưa có chữ nào); xoá trống thì thôi
  get draft() {
    return this.#draft;
  }
  set draft(v) {
    this.#draft = v;
    if (!v.trim()) this.#returned = false;
  }
  showSettings = $state(false);
  focusTick = $state(0); // tăng để yêu cầu focus ô nhập
  // Vị trí cuộn của khung chat (AiPanel), giữ ở đây vì khung bị gỡ khi mở Cài đặt / danh sách cuộc đã lưu.
  stick = true; // đang ở cuối: tự cuộn theo nội dung mới
  scrollTop = 0;
  /** popup xem lại đề xuất hành động (ActionReview): { kind: 'xoa' | 'dong_cong' | …, items, at? } */
  review = $state(null);
  // Giữ cuộc trò chuyện khi đóng app (cfg.keep_chats): backend lưu sau mỗi lượt hoàn tất, panel mở lại cuộc đang dở.
  /** [{ id, title, updated_ms, turns }] mới nhất trước; null = chưa tải (đọc lại khi cần, backend trả từ bộ nhớ đệm) */
  chats = $state.raw(null);
  chatsLocked = $state(0); // số cuộc Windows hiện không giải mã được (không có trong `chats`, tệp còn nguyên)
  chatsError = $state(''); // lý do lần đọc danh sách gần nhất không được (khi đó chats = null: không biết có mấy cuộc)
  saveError = $state(''); // lý do lần lưu gần nhất không được; '' = lưu bình thường
  showChats = $state(false); // panel đang hiện danh sách "Cuộc trò chuyện đã lưu"
  restoring = $state(false); // đang mở lại một cuộc đã lưu
  dropped = $state(0); // số lượt cũ nhất đã bỏ khỏi bản lưu của cuộc đang mở
  keepLeft = $state(false); // đã tắt lưu nhưng còn cuộc đã lưu chưa xoá được (Cài đặt cho "Thử lại")

  // Kết quả quét ổ cứng chỉ gửi kèm khi cần (đang ở trang Ổ cứng hoặc hỏi về một thư mục) và không gửi lại
  // trong cùng cuộc trò chuyện (model đã có trong lịch sử) -> ít token. Gửi lại khi có lần quét mới / quét xong,
  // hoặc khi hỏi về một thư mục chưa hỏi (bản tóm tắt nào cũng đã có phần tổng quan).
  #diskScan = ''; // "scan|xong" đã gửi
  #diskFocus = new Set(); // các thư mục đã gửi chi tiết (chữ thường)
  #diskPending = null; // { scan, focus } chờ lượt trả lời thành công
  #focus = null; // thư mục cho câu hỏi đang soạn (từ "Hỏi trợ lý về thư mục này")
  // Danh sách cổng: gửi kèm khi hỏi từ trang Cổng. Cổng đổi liên tục nên gửi lại nếu lần trước đã quá PORTS_TTL,
  // hoặc khi bấm "Hỏi AI" của trang Cổng (#portsForce). Trong khoảng đó model dùng bản đã có trong lịch sử.
  #portsAt = 0; // lúc gửi thành công gần nhất
  #portsForce = false;
  #portsPending = false;
  // Kết quả trang Dọn dẹp: gửi lại khi có lần quét mới / có mục vừa đo xong, hoặc khi bấm "Hỏi AI" (#cleanupForce).
  #cleanupSent = '';
  #cleanupForce = false;
  #cleanupPending = '';

  #initP = null; // init() một lần: tải cấu hình rồi mở lại cuộc đang dở
  #chatsLoading = false;
  #cur = null; // tin nhắn assistant đang stream
  #configWrites = Promise.resolve();
  #pendingSaves = $state(0);

  get activeSettings() {
    return this.cfg?.providers[this.cfg.provider];
  }

  get subtitle() {
    if (!this.cfg) return '';
    return `${PROVIDERS[this.cfg.provider]} · ${this.activeSettings.model || t('ai.no_model')}`;
  }

  get missingSettings() {
    if (!this.cfg) return [];
    const { provider } = this.cfg;
    const { model, has_key, base_url } = this.activeSettings;
    return [
      ...(!has_key && provider !== 'custom' ? ['API key'] : []),
      ...(!base_url && provider === 'custom' ? ['Base URL'] : []),
      ...(!model ? ['model'] : []),
    ];
  }

  get ready() {
    return !!this.cfg && this.missingSettings.length === 0;
  }

  /** Số cuộc đang có trên máy, kể cả cuộc hiện không giải mã được. */
  get savedCount() {
    return (this.chats?.length || 0) + this.chatsLocked;
  }

  get saving() {
    return this.#pendingSaves > 0;
  }

  /** Lần đầu panel mở (hoặc "Hỏi AI"): nghe sự kiện, tải cấu hình, mở lại cuộc đang dở. Trả promise (chờ được). */
  init() {
    if (!this.#initP) {
      api.listen('ai', (e) => this.onEvent(e)).catch(() => {});
      this.#initP = this.loadConfig().then(() => this.#restore());
    }
    return this.#initP;
  }

  // Mở lại cuộc trò chuyện đang mở lần trước (chỉ một lần, khi panel mở lần đầu; panel đóng thì không đọc gì từ đĩa).
  async #restore() {
    const id = loadPref(CHAT_PREF, '');
    if (!this.cfg?.keep_chats || typeof id !== 'string' || !CHAT_ID_RE.test(id) || this.msgs.length || this.busy) return;
    const cur = this.chatId;
    this.restoring = true;
    try {
      const v = await api.aiChatOpen(id);
      if (!v) return;
      if (this.chatId === cur && !this.msgs.length && !this.busy) this.#show(v);
      else if (v.id !== this.chatId) api.aiReset(v.id).catch(() => {}); // đã sang cuộc khác trong lúc mở: bỏ bản vừa nạp
    } catch (e) {
      toasts.error(t('ai.chats.open_failed'), [errText(e)]);
    } finally {
      this.restoring = false;
    }
  }

  #show(v) {
    this.#focus = null;
    this.#returned = false;
    this.chatId = v.id;
    this.msgs = v.msgs.map((m) => ({ ...m, id: ++seq, streaming: false, thinking: false }));
    this.dropped = v.dropped || 0;
    this.stick = true;
    this.#resetSent(); // dữ liệu trang được gửi lại ở câu hỏi kế tiếp (bản lưu chỉ giữ của vài lượt cuối)
    savePref(CHAT_PREF, v.id);
  }

  async loadConfig() {
    this.loadError = '';
    try {
      this.cfg = await api.aiGetConfig();
    } catch (e) {
      this.loadError = errText(e);
    }
  }

  setConfig(patch) {
    this.#pendingSaves++;
    const save = this.#configWrites.then(async () => {
      try {
        const before = this.cfg;
        const updated = await api.aiSetConfig(patch);
        const target = patch.target ?? updated.provider;
        if (patch.api_key !== undefined || before?.providers[target].base_url !== updated.providers[target].base_url) {
          delete this.modelLists[target];
        }
        this.cfg = updated;
        this.saveStatus = { text: t('ai.saved') };
        return true;
      } catch (e) {
        this.saveStatus = { text: errText(e), error: true };
        return false;
      } finally {
        this.#pendingSaves--;
      }
    });
    this.#configWrites = save;
    return save;
  }

  switchProvider(provider) {
    return this.setConfig({ provider });
  }

  saveProvider(target, patch) {
    return this.setConfig({ ...patch, target });
  }

  async listModels(provider, check = false) {
    await this.#configWrites;
    if (this.modelLists[provider]?.loading) return;
    this.modelLists[provider] = {
      models: this.modelLists[provider]?.models ?? null,
      loading: true,
      error: '',
      check,
    };
    // Nếu URL hoặc khoá đổi trong lúc tải, kết quả cũ không đi vào cache mới.
    const result = this.modelLists[provider];
    try {
      result.models = await api.aiListModels(provider);
    } catch (e) {
      result.error = errText(e);
    } finally {
      result.loading = false;
    }
  }

  toggle(open = !prefs.aiOpen) {
    prefs.set('aiOpen', open);
    if (open) { this.init(); this.focusTick++; }
  }

  /** Mở panel và GỬI NGAY câu hỏi (nút "Hỏi AI" của các trang). Cấu hình chưa tải (panel chưa mở lần nào) thì chờ tải
   *  xong rồi gửi; đang có lượt trả lời / chưa thiết lập khoá thì điền sẵn vào ô nhập để người dùng tự gửi. */
  async askNow(q) {
    this.toggle(true);
    this.showSettings = false;
    this.showChats = false;
    // cấu hình + mở lại cuộc đang dở xong mới gửi: câu hỏi vào đúng cuộc đó, kèm dữ liệu trang mới
    await this.init();
    if (this.ready && !this.busy && !this.saving && !this.restoring) this.send(q);
    else this.ask(q);
  }

  /** Dòng lệnh đã che mật khẩu / token để đưa vào câu hỏi; '' = trống hoặc không che được thì không gửi. Người dùng tắt "Gửi dòng
   *  lệnh" thì là câu nói rõ điều đó. */
  async safeCommand(cmd) {
    if (!cmd) return '';
    if (!this.cfg) await this.loadConfig();
    if (!this.cfg?.command_lines) return t('ai.cmd_off');
    try {
      return await api.maskSecrets(cmd);
    } catch {
      return '';
    }
  }

  /** Mở panel và điền sẵn câu hỏi (không tự gửi); chữ đang gõ dở được giữ ở trên. */
  ask(text) {
    this.toggle(true);
    this.showSettings = false;
    this.showChats = false;
    const old = this.draft.trim();
    if (!old) this.draft = text;
    else if (!old.includes(text)) this.draft = `${old}\n\n${text}`;
    this.focusTick++;
  }

  /** Có kết quả quét ổ cứng để gửi kèm câu hỏi này không (null = không). `again` = câu hỏi gửi lại, lần trước có kèm. */
  #diskFor(focus, again) {
    if (!du.scan || (!focus && !again && store.page !== 'disk')) return null;
    const scan = `${du.scan}|${du.progress?.done ? 1 : 0}`;
    const f = focus ? focus.toLowerCase() : '';
    if (scan === this.#diskScan && (!f || this.#diskFocus.has(f))) return null;
    this.#diskPending = { scan, focus: f };
    return { focus: focus || null };
  }

  /** Hỏi về một thư mục của trang Ổ cứng: gửi ngay nếu được, không thì điền sẵn câu hỏi. */
  askFolder(path) {
    const q = t('ai.ask.folder', { path });
    this.#focus = path;
    this.askNow(q);
  }

  /** Số liệu ổ đĩa đã đổi (vừa xoá bớt): lần hỏi sau gửi lại bản tóm tắt mới. */
  diskChanged() {
    this.#diskScan = '';
    this.#diskFocus.clear();
  }

  get diskSuggest() {
    return !!du.scan && store.page === 'disk';
  }
  get portsSuggest() {
    return store.page === 'ports';
  }

  /** Nút "Hỏi AI" của trang Cổng: gửi ngay câu hỏi chung kèm danh sách cổng mới nhất. */
  askPorts(q = t('ai.ask.ports')) {
    this.#portsForce = true;
    this.askNow(q);
  }
  #portsFor(again) {
    if (!again && store.page !== 'ports') return false;
    const force = again || this.#portsForce;
    this.#portsForce = false;
    return force || Date.now() - this.#portsAt > PORTS_TTL;
  }

  get appsSuggest() {
    return store.page === 'apps';
  }
  /** Nút "Hỏi AI" của trang Ứng dụng: trợ lý tự xem danh sách bằng tool installed_apps (không gửi kèm khối dữ liệu). */
  askApps(q = t('ai.ask.apps')) {
    this.askNow(q);
  }

  get envSuggest() {
    return store.page === 'env';
  }
  /** Nút "Hỏi AI" của trang Biến môi trường: trợ lý tự đọc biến bằng tool environment_variables (giá trị bí mật bị che). */
  askEnv(q = t('ai.ask.env')) {
    this.askNow(q);
  }

  get cleanupSuggest() {
    return store.page === 'cleanup';
  }
  /** Nút "Hỏi AI" của trang Dọn dẹp: gửi ngay câu hỏi kèm kết quả quét mới nhất. */
  askCleanup(q = t('ai.ask.cleanup')) {
    this.#cleanupForce = true;
    this.askNow(q);
  }
  #cleanupFor(again) {
    const force = again || this.#cleanupForce;
    this.#cleanupForce = false;
    if ((!again && store.page !== 'cleanup') || !cleanup.scanId) return false;
    const key = `${cleanup.scanId}|${cleanup.pendingCount}`;
    if (!force && key === this.#cleanupSent) return false;
    this.#cleanupPending = key;
    return true;
  }

  /** Vị trí câu hỏi cuối nếu nó chưa được trả lời xong (lỗi hoặc đã dừng) nên hỏi lại được; -1 = không. */
  get unanswered() {
    const end = this.msgs[this.msgs.length - 1];
    if (this.busy || !(end?.role === 'error' || end?.stop === 'cancelled')) return -1;
    return this.msgs.findLastIndex((m) => m.role === 'user');
  }

  /** "Thử lại": hỏi lại đúng câu đó, kèm lại dữ liệu trang của nó; phần trả lời dở và dòng lỗi được thay bằng lượt mới. */
  retry() {
    const i = this.unanswered;
    if (i >= 0) return this.send(this.msgs[i].text, i);
  }

  async send(text = this.draft, again = -1) {
    text = (text || '').trim();
    if (!text || this.busy || !this.ready || this.saving || this.restoring) return;
    const fromBox = text === this.draft.trim();
    // câu hỏi được trả lại ô nhập (có thể vừa sửa) rồi gửi: cũng là hỏi lại câu đó
    if (again < 0 && fromBox && this.#returned) again = this.unanswered;
    const old = again < 0 ? null : this.msgs[again];
    const disk = this.#diskFor(this.#focus || old?.ask?.disk?.focus, !!old?.ask?.disk);
    const ports = this.#portsFor(!!old?.ask?.ports);
    this.#portsPending = ports;
    const clean = this.#cleanupFor(!!old?.ask?.cleanup);
    this.#focus = null;
    if (fromBox) this.draft = ''; // câu hỏi từ nút của trang: giữ chữ đang gõ dở
    this.stick = true; // luôn thấy câu vừa hỏi
    const replaces = old ? old.text : null;
    if (old) this.msgs.splice(again);
    this.msgs.push({ id: ++seq, role: 'user', text, disk: !!disk, ports, cleanup: clean, ask: { disk, ports, cleanup: clean } });
    this.msgs.push({ id: ++seq, role: 'assistant', text: '', streaming: true, thinking: false });
    this.#cur = this.msgs[this.msgs.length - 1];
    this.busy = true;
    try {
      await api.aiSend(this.chatId, text, disk, ports, clean, replaces);
    } catch (e) {
      this.#fail(errText(e));
    }
  }

  /** Câu hỏi cuối không có câu trả lời: đưa lại vào ô nhập (nếu đang trống) để sửa hoặc gửi lại. */
  #giveBack() {
    const text = this.msgs.findLast((m) => m.role === 'user')?.text;
    if (!text || this.draft.trim()) return;
    this.draft = text;
    this.#returned = true;
  }

  /** Dữ liệu trang của lượt vừa hỏng / dừng chưa tới model: lần hỏi sau vẫn phải gửi. */
  #dropPending() {
    this.#diskPending = null;
    this.#portsPending = false;
    this.#cleanupPending = '';
  }

  onEvent(e) {
    if (!e || e.chat_id !== this.chatId) return;
    // Đang huỷ: bỏ qua chữ đến muộn, chỉ chờ sự kiện kết thúc để mở khoá ô nhập
    // (tránh lượt cũ kết thúc nhầm lượt mới gửi ngay sau khi bấm Dừng).
    if (this.#cancelling) {
      if (e.kind === 'done' || e.kind === 'error') this.#endCancel();
      return;
    }
    const m = this.#cur;
    // mọi sự kiện khác chữ: đưa chữ đang chờ vào tin nhắn trước, để thứ tự hiển thị đúng
    if (e.kind !== 'delta') this.#flush(e.kind === 'done' || e.kind === 'error');
    if (m && !!m.retrying !== (e.kind === 'retry')) m.retrying = e.kind === 'retry';
    switch (e.kind) {
      case 'thinking':
        if (m) m.thinking = true;
        break;
      case 'delta':
        // Backend gửi một sự kiện cho mỗi mẩu chữ (hàng chục lần / giây). Mỗi lần đổi `m.text`, AiPanel phải dựng lại
        // markdown của CẢ câu trả lời -> gom chữ lại, cập nhật tối đa ~16 lần / giây (mắt vẫn thấy chữ chạy đều).
        if (m) {
          if (m.thinking) m.thinking = false;
          this.#buf += e.text || '';
          if (!this.#flushTimer) this.#flushTimer = setTimeout(() => this.#flush(), FLUSH_MS);
        }
        break;
      case 'tool': {
        // trợ lý tự tra cứu bằng tool chỉ đọc: start -> đang xem, done -> xong (ok / lỗi)
        if (!m) break;
        m.thinking = false;
        if (!m.tools) m.tools = [];
        const t = m.tools.find((x) => x.id === e.id);
        const step = { id: e.id, name: e.name, label: e.label, args: e.args, done: e.phase === 'done', ok: !!e.ok, chars: e.chars || 0 };
        if (t) Object.assign(t, step);
        else m.tools.push(step);
        break;
      }
      case 'done':
        if (m) {
          this.#end(m);
          m.stop = e.stop_reason;
          m.usage = e.usage || null;
          m.notes = e.notes || [];
        }
        if (e.stop_reason !== 'cancelled' && this.#diskPending) {
          const { scan, focus } = this.#diskPending;
          if (scan !== this.#diskScan) { this.#diskScan = scan; this.#diskFocus.clear(); }
          if (focus) this.#diskFocus.add(focus);
        }
        if (e.stop_reason !== 'cancelled' && this.#portsPending) this.#portsAt = Date.now();
        if (e.stop_reason !== 'cancelled' && this.#cleanupPending) this.#cleanupSent = this.#cleanupPending;
        this.#dropPending();
        this.#cur = null;
        this.busy = false;
        if (e.stop_reason !== 'cancelled') {
          this.#saved(e.save_error); // backend đã lưu xong trước sự kiện này
          this.#savedChanged();
        }
        break;
      case 'error':
        // lượt bị từ chối vẫn được lưu; lỗi khác thì không lưu gì nên không biết lưu có được hay không
        if (e.save_error) this.#saved(e.save_error);
        this.#fail(e.message || t('common.unknown_error'));
        break;
    }
  }

  // chữ đã nhận nhưng chưa đưa vào tin nhắn đang chạy (xem case 'delta')
  #buf = '';
  #flushTimer = 0;
  #held = false;
  /** Đang bấm chuột hoặc bôi đen chữ trong câu trả lời đang chạy: chưa thêm chữ, vì mỗi lần thêm là dựng lại cả câu trả lời
   *  (mất vùng đang chọn, nút vừa bấm biến mất). Xong lượt thì luôn hiện đủ. */
  hold(on) {
    if (on === this.#held) return;
    this.#held = on;
    if (!on) this.#flush();
  }
  #flush(all = false) {
    clearTimeout(this.#flushTimer);
    this.#flushTimer = 0;
    if (this.#held && !all) return;
    const text = this.#buf;
    this.#buf = '';
    if (text && this.#cur) this.#cur.text += text;
  }

  /** Câu trả lời dừng ở đây (xong, lỗi hoặc bấm Dừng). */
  #end(m) {
    m.streaming = false;
    m.thinking = false;
    m.retrying = false;
    m.at = Date.now();
    for (const s of m.tools || []) if (!s.done) s.stopped = true;
  }

  #fail(msg) {
    this.#flush(true);
    this.#dropPending();
    const m = this.#cur;
    if (m) {
      this.#end(m);
      if (!m.text) { const i = this.msgs.indexOf(m); if (i >= 0) this.msgs.splice(i, 1); }
    }
    this.msgs.push({ id: ++seq, role: 'error', text: msg });
    this.#cur = null;
    this.busy = false;
    if (!m?.text) this.#giveBack(); // đã có phần trả lời: để trống cho câu hỏi tiếp, "Thử lại" vẫn hỏi lại được
    this.#savedChanged(); // lượt bị từ chối vẫn được lưu; lỗi khác thì không có gì đổi
  }

  /** Kết quả một lần lưu: báo một lần khi bắt đầu không lưu được, rồi Cài đặt và danh sách ghi rõ tới khi lưu lại được. */
  #saved(error = '') {
    if (error && !this.saveError) toasts.warn(t('ai.chats.save_failed'), [t('ai.chats.save_failed_line', { error })]);
    this.saveError = error || '';
  }

  /** Một lượt vừa xong (backend đã lưu nếu tuỳ chọn bật): nhớ cuộc đang mở, danh sách đọc lại khi cần. */
  #savedChanged() {
    if (!this.cfg?.keep_chats) return;
    savePref(CHAT_PREF, this.chatId);
    if (this.showChats) this.loadChats();
    else {
      this.chats = null;
      this.chatsError = '';
    }
  }

  #cancelling = false;
  #cancelTimer = null;

  #endCancel() {
    this.#cancelling = false;
    clearTimeout(this.#cancelTimer);
    this.busy = false;
  }

  /** Dừng câu trả lời. `leaving` = để sang cuộc khác: câu hỏi không quay lại ô nhập. */
  async cancel(leaving = false) {
    const id = this.chatId;
    this.#flush(true); // giữ phần chữ đã nhận tới lúc bấm Dừng
    this.#dropPending();
    // kết thúc phía giao diện ngay, không phụ thuộc backend có gửi `done` hay không
    const m = this.#cur;
    if (m) {
      this.#end(m);
      m.stop = 'cancelled';
      if (!m.text && !leaving) this.#giveBack();
    }
    this.#cur = null;
    // Giữ busy cho tới khi backend báo kết thúc lượt (tối đa 15 s phòng khi mất sự kiện).
    this.#cancelling = true;
    clearTimeout(this.#cancelTimer);
    this.#cancelTimer = setTimeout(() => this.#endCancel(), 15000);
    try { await api.aiCancel(id); } catch { this.#endCancel(); }
  }

  /** Đang trả lời mà rời cuộc này thì câu trả lời dở bị mất: hỏi trước. */
  async #mayLeave() {
    if (!this.busy || this.#cancelling) return true;
    return store.confirm({ title: t('ai.leave.title'), message: t('ai.leave.msg'), okLabel: t('ai.leave.ok') });
  }

  /** Nút "Cuộc trò chuyện mới". */
  async startNew() {
    if (!(await this.#mayLeave())) return;
    this.showChats = false;
    await this.newChat();
  }

  /** Cuộc trò chuyện mới. Cuộc cũ chỉ bị quên trong RAM: bản đã lưu vẫn ở danh sách "Cuộc trò chuyện đã lưu". */
  async newChat() {
    const old = this.chatId;
    if (this.busy) await this.cancel(true);
    this.#endCancel(); // cuộc trò chuyện mới dùng chat_id mới, không cần chờ lượt cũ
    api.aiReset(old).catch(() => {});
    this.chatId = newChatId();
    this.msgs = [];
    this.dropped = 0;
    this.#resetSent();
    this.#focus = null;
    this.draft = '';
    this.focusTick++;
    savePref(CHAT_PREF, this.chatId); // khởi động lại thì mở cuộc mới (trống) này, không phải cuộc cũ
  }

  // Dữ liệu trang đã gửi trong cuộc này (cuộc mới / mở lại một cuộc: gửi lại từ đầu).
  #resetSent() {
    this.#diskScan = '';
    this.#diskFocus.clear();
    this.#portsAt = 0;
    this.#cleanupSent = '';
    this.#dropPending();
  }

  /** Đọc danh sách "Cuộc trò chuyện đã lưu" (backend trả từ bộ nhớ đệm, chỉ giải mã tệp lần đầu mỗi lần chạy). */
  async loadChats() {
    if (this.#chatsLoading) return;
    this.#chatsLoading = true;
    try {
      this.#setChats(await api.aiChatsList());
    } catch (e) {
      this.chats = null; // không coi là "không có cuộc nào"
      this.chatsError = errText(e);
    } finally {
      this.#chatsLoading = false;
    }
  }
  #setChats({ chats, locked } = { chats: [], locked: 0 }) {
    this.chats = chats;
    this.chatsLocked = locked;
    this.chatsError = '';
  }

  /** Mở / đóng danh sách "Cuộc trò chuyện đã lưu" trong panel. */
  toggleChats(open = !this.showChats) {
    this.showChats = open;
    if (open) {
      this.showSettings = false;
      this.loadChats();
    } else this.focusTick++;
  }

  /** Mở lại một cuộc đã lưu (cuộc đang mở được quên trong RAM, bản lưu của nó vẫn còn). */
  async openChat(id) {
    if (this.restoring) return;
    if (id === this.chatId && this.msgs.length) {
      this.showChats = false;
      this.focusTick++;
      return;
    }
    if (!(await this.#mayLeave())) return;
    const old = this.chatId;
    if (this.busy) await this.cancel(true);
    this.#endCancel();
    this.restoring = true;
    try {
      const v = await api.aiChatOpen(id);
      // đã bấm "Cuộc trò chuyện mới" trong lúc mở: giữ cuộc mới, bỏ bản vừa nạp ở backend (như #restore)
      if (this.chatId !== old) {
        if (v && v.id !== this.chatId) api.aiReset(v.id).catch(() => {});
        return;
      }
      if (!v) {
        toasts.error(t('ai.chats.gone'));
        this.loadChats();
        return;
      }
      if (old !== v.id) api.aiReset(old).catch(() => {});
      this.#show(v);
      this.showChats = false;
    } catch (e) {
      if (this.chatId !== old) return; // người dùng đã sang cuộc khác
      toasts.error(t('ai.chats.open_failed'), [errText(e)]);
      this.loadChats();
    } finally {
      this.restoring = false;
      this.focusTick++;
    }
  }

  /** Xoá một cuộc đã lưu (hỏi trước). Đang mở cuộc đó thì sang cuộc mới. */
  async deleteChat(c) {
    const ok = await store.confirm({
      title: t('ai.chats.delete_title'),
      message: t('ai.chats.delete_msg', { title: c.title }),
      okLabel: t('ai.chats.delete_ok'),
      danger: true,
    });
    if (!ok) return;
    try {
      await api.aiChatDelete(c.id);
      this.chats = (this.chats || []).filter((x) => x.id !== c.id);
      if (c.id === this.chatId) this.newChat();
    } catch (e) {
      toasts.error(t('ai.chats.delete_failed'), [errText(e)]);
      this.loadChats();
      // tệp vẫn còn: cuộc đang mở mà backend đã quên (vừa huỷ lượt đang chạy) thì nạp lại, để lượt sau không ghi đè nó
      if (c.id === this.chatId) api.aiChatOpen(c.id).catch(() => {});
    }
  }

  /** "Xoá tất cả" (hỏi trước): xoá mọi cuộc đã lưu, huỷ lượt đang chạy, sang cuộc mới. */
  async clearChats() {
    const ok = await store.confirm({
      title: t('ai.chats.clear_title'),
      message: t('ai.chats.clear_msg', { count: this.savedCount }),
      okLabel: t('ai.chats.clear_ok'),
      danger: true,
    });
    if (!ok) return;
    try {
      await api.aiChatsClear();
      this.#setChats();
      this.newChat();
    } catch (e) {
      toasts.error(t('ai.chats.delete_failed'), [errText(e)]);
      this.loadChats();
      if (this.chatId) api.aiChatOpen(this.chatId).catch(() => {}); // như deleteChat
    }
  }

  /** Cài đặt → Trợ lý AI → "Giữ cuộc trò chuyện khi đóng app". Tắt = xoá mọi cuộc đã lưu (hỏi trước nếu có);
   *  cuộc đang mở vẫn còn tới khi đóng app. Bật = lưu ngay cuộc đang mở. Trả true nếu đã đổi. */
  async setKeepChats(on) {
    if (!on) {
      if (!this.chats) await this.loadChats();
      // không đọc được danh sách: vẫn phải hỏi, vì tắt là xoá mọi cuộc đã lưu
      if (!this.chats || this.savedCount) {
        const ok = await store.confirm({
          title: t('ai.chats.off_title'),
          message: this.chats ? t('ai.chats.off_msg', { count: this.savedCount }) : t('ai.chats.off_msg_unknown'),
          okLabel: t('ai.chats.off_ok'),
          danger: true,
        });
        if (!ok) return false;
      }
    }
    if (!(await this.setConfig({ keep_chats: on }))) {
      const details = this.saveStatus?.text ? [this.saveStatus.text] : [];
      await this.loadConfig(); // công tắc về đúng trạng thái thật
      this.chats = null;
      this.chatsError = '';
      if (!on && this.cfg && !this.cfg.keep_chats) {
        // đã tắt (ai.json đã lưu) nhưng còn tệp chưa xoá được: Cài đặt hiện cảnh báo + "Thử lại" (gọi lại hàm này)
        this.keepLeft = true;
        this.showChats = false;
        toasts.error(t('ai.chats.off_partial'), details);
        return true;
      }
      toasts.error(t('ai.chats.keep_failed'), details);
      return false;
    }
    this.keepLeft = false;
    if (on) {
      savePref(CHAT_PREF, this.chatId);
      this.chats = null;
      if (!this.busy && this.msgs.some((m) => m.role === 'assistant')) {
        api.aiChatSave(this.chatId).then(() => this.#saved(), (e) => this.#saved(errText(e))).then(() => this.#savedChanged());
      }
    } else {
      this.#setChats();
      this.saveError = '';
      this.showChats = false;
    }
    return true;
  }
}

export const ai = new Ai();

// Store dùng chung (một bản duy nhất): sửa file khi dev -> tải lại cả trang, tránh hai bản cũ / mới cùng chạy sau HMR.
if (import.meta.hot) import.meta.hot.decline();
