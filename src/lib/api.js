// Lớp mỏng bọc invoke/listen. Trong trình duyệt thường (không có Tauri) dùng backend giả lập.
import { errText } from './format.js';

export const isTauri = typeof window !== 'undefined' && !!window.__TAURI_INTERNALS__;

// Bản build của Tauri (CLI đặt TAURI_ENV_PLATFORM khi chạy beforeBuildCommand) không bao giờ dùng backend giả lập
// -> không đóng mock.js (~97 KB) vào exe. `npm run dev` / `npm run build` chạy tay vẫn có mock cho trình duyệt.
const NO_MOCK = import.meta.env.PROD && !!import.meta.env.TAURI_ENV_PLATFORM;

let backendP = null;
function backend() {
  if (!backendP) {
    backendP = isTauri
      ? Promise.all([import('@tauri-apps/api/core'), import('@tauri-apps/api/event')]).then(([core, ev]) => ({
          invoke: core.invoke,
          listen: ev.listen,
        }))
      : NO_MOCK
        ? Promise.reject(new Error('Tauri backend not available'))
        : import('./mock.js').then((m) => m.createMockBackend());
  }
  return backendP;
}

async function call(cmd, args) {
  const b = await backend();
  try {
    return await b.invoke(cmd, args);
  } catch (e) {
    throw new Error(errText(e));
  }
}

/** Đăng ký sự kiện; trả về hàm huỷ. cb nhận payload. */
export async function listen(name, cb) {
  const b = await backend();
  return b.listen(name, (e) => cb(e.payload));
}

export const scan = () => call('scan');
export const toggleItems = (items, on) => call('toggle_items', { items, on });
export const serviceSetMode = (names, mode) => call('service_set_mode', { names, mode });
/** Những lần bật / tắt, đổi kiểu khởi động gần đây (mới nhất trước): [{ id, at, steps: [{ kind: 'item'|'svc', key, before, after }] }]. */
export const changesList = () => call('changes_list');
export const changesClear = () => call('changes_clear');
export const serviceControl = (names, action) => call('service_control', { names, action });
/** trạng thái + PID lúc này của vài dịch vụ (không đọc cấu hình): [{ name, state, pid }] */
export const serviceStates = (names) => call('service_states', { names });
export const openLocation = (item) => call('open_location', { item });
export const getSettings = () => call('get_settings');
export const setRestartApps = (on) => call('set_restart_apps', { on });
export const openLog = () => call('open_log');
/** Đổi thư mục lưu log (null = mặc định); trả Settings mới */
export const setLogDir = (dir) => call('set_log_dir', { dir });
/** MCP server chỉ đọc (fomeg-windows-app-mcp.exe): { path, exists, embedded }. */
export const mcpInfo = () => call('mcp_info');
/** Giải lại exe nhúng trong app khi nó biến mất khỏi máy -> như mcpInfo. */
export const mcpInstall = () => call('mcp_install');

// ---------- v2: hiệu năng, tiến trình, AI (xem docs/contract-v2.md) ----------
// Sự kiện: 'metrics' (mỗi tick), 'procs' (khi set_watch procs=true), 'ai' (luồng trả lời).
export const systemInfo = (refresh = false) => call('system_info', { refresh });
/** lịch sử dạng cột (độ dài: setHistoryLen); since (ms) = chỉ các điểm t > since (lấp khoảng trống sau khi ẩn) */
export const metricsHistory = (since = null) => call('metrics_history', { since });
/** ms ∈ {500, 1000, 2000, 5000}, 0 = tạm dừng */
export const setTickInterval = (ms) => call('set_interval', { ms });
export const setVisible = (visible) => call('set_visible', { visible });
/** chu kỳ lấy mẫu khi cửa sổ ẩn: 5000 (mặc định), 15000, 60000, 0 = không lấy mẫu */
export const setIdleInterval = (ms) => call('set_idle_interval', { ms });
/** độ dài lịch sử hiệu năng: 900000, 1800000, 3600000 (mặc định), 10800000, 21600000 ms */
export const setHistoryLen = (ms) => call('set_history_len', { ms });
/** ngôn ngữ của backend (thông báo lỗi, trợ lý AI): 'vi' | 'en' */
export const setLocale = (locale) => call('set_locale', { locale });
/** Nút đóng (X) thu cửa sổ xuống khay hệ thống thay vì thoát. Sự kiện 'tray' { hidden } khi ẩn / hiện từ khay. */
export const setCloseToTray = (on) => call('set_close_to_tray', { on });
/** { autostart, hidden, page, private }: Windows tự mở lúc đăng nhập / cửa sổ chưa hiện lần nào (main.js đợi 'tray' { hidden: false } rồi mới vẽ) /
 *  trang cần mở khi app vừa được mở lại bằng quyền Admin (null = mở bình thường) / cửa sổ có quyền Admin, localStorage mất khi đóng. */
export const launchInfo = () => call('launch_info');
/** Sắp vẽ giao diện và quét lần đầu: backend đánh dấu quãng dễ sập (core/start_guard.rs). */
export const startBegin = () => call('start_begin');
/** Thoát hẳn dù còn việc đang chạy: chỉ gọi khi người dùng chọn "Thoát luôn" ở câu hỏi của sự kiện 'quit_asked' { jobs }. */
export const quitApp = () => call('quit_app');

// ---------- Chạy app cùng Windows (core/autostart.rs, docs/contract-v2.md "Autostart") ----------
/** { state: 'off'|'on'|'disabled'|'changed', can_on, can_off, reason: ''|'dev'|'other_user'|'long_path', target, exe } – target = lệnh đang ghi trong khoá Run */
export const autostartGet = () => call('autostart_get');
/** Ghi (true) / xoá (false) mục Run của tài khoản này; trả trạng thái đọc lại như autostartGet. */
export const autostartSet = (on) => call('autostart_set', { on });

// ---------- tự cập nhật (src-tauri/src/update.rs) ----------
/** { enabled, version, repo } – enabled = false ở bản tự build */
export const updateInfo = () => call('update_info');
/** null = đang là bản mới nhất, hoặc { version, current, notes, date_ms } */
export const updateCheck = () => call('update_check');
/** tải + cài + mở lại app; chỉ trả về khi lỗi (ném) hoặc bị huỷ lúc đang tải. Sự kiện 'update_progress' { stage: download|install, got, total } */
export const updateInstall = () => call('update_install');
/** dừng tải bản mới (updateInstall đang chờ sẽ trả về) */
export const updateCancel = () => call('update_cancel');
/** mở lại app bằng quyền Admin (UAC) ở trang `page` với tuỳ chọn giao diện `prefs` (storage.js snapshot) rồi đóng bản này; false = người dùng chọn Không. Nơi gọi dùng admin.relaunch() (admin.svelte.js) */
export const relaunchAdmin = (page, prefs) => call('relaunch_admin', { page, prefs });
/** Cửa sổ có quyền Admin: giữ tuỳ chọn giao diện { khoá: chuỗi } cho lần mở sau (bản thường: không làm gì). */
export const uiPrefsSave = (prefs) => call('ui_prefs_save', { prefs });
/** Phóng to / thu nhỏ cả giao diện (%, xem ZOOMS trong prefs.svelte.js). Backend không nhớ: main.js gửi lại lúc mở app. */
export const setZoom = (percent) => call('set_zoom', { percent });
export const setWatch = (procs) => call('set_watch', { procs });

/** targets = [{ pid, start_ms }] (procRef trong procEnd.js). -> [{ pid, ok, code?, error?, left? }], đọc bằng killOutcome.
 *  ask = yêu cầu cửa sổ của chúng đóng trước; chưa đóng sau 5 giây thì không kết thúc, trả mã 'open' */
export const procKill = (targets, tree = false, ask = false) => call('proc_kill', { targets, tree, ask });
/** Kiểm tra lại tiến trình trợ lý đề xuất kết thúc (đích = PID hoặc tên exe): [{ target, pid, name, exe, desc, mem, children, blocked? }] */
export const procLookup = (targets) => call('proc_lookup', { targets });
/** target = { pid, start_ms } -> { ok, pid?, exited?, code?, error? }; chờ chương trình cũ đóng tới 30 giây */
export const procRestart = (target, ask = false) => call('proc_restart', { target, ask });
export const procOpenLocation = (path) => call('proc_open_location', { path });
export const procProperties = (path) => call('proc_properties', { path });
/** level ∈ idle|below|normal|above|high|realtime */
export const procSetPriority = (target, level) => call('proc_set_priority', { target, level });
export const getIcons = (paths) => call('get_icons', { paths });

export const aiGetConfig = () => call('ai_get_config');
/** Che mật khẩu / token trong một đoạn văn bản (dòng lệnh) trước khi đưa vào câu hỏi cho trợ lý. */
export const maskSecrets = (text) => call('mask_secrets', { text });
/** api_key '' = xoá khoá của target (mặc định là nhà cung cấp đang dùng).
 *  base_url sang máy chủ khác thì backend xoá khoá đã lưu, trừ khi keep_key = true (người dùng đã đồng ý).
 *  command_lines false = công cụ của trợ lý và MCP không gửi dòng lệnh, chỉ gửi đường dẫn tệp chạy.
 *  keep_chats false = tắt "Giữ cuộc trò chuyện khi đóng app" VÀ xoá mọi cuộc đã lưu (cuộc đang mở vẫn còn trong RAM). */
export function aiSetConfig({ provider, include_context, tools, command_lines, keep_chats, target, model, effort, base_url, api_key, keep_key }) {
  const fields = { provider, include_context, tools, command_lines, keep_chats, target, model, effort, base_url, api_key, keep_key };
  return call('ai_set_config', Object.fromEntries(Object.entries(fields).filter(([, value]) => value !== undefined)));
}
export const aiListModels = (provider) => call('ai_list_models', { provider });
/** disk: null = không gửi; { focus: đường dẫn | null } = kèm tóm tắt lần quét ổ cứng hiện tại.
 *  ports: true = kèm danh sách cổng đang nghe (backend tự đọc, khối <ports>). */
export const aiSend = (chat_id, text, disk = null, ports = false, cleanup = false, replaces = null) =>
  call('ai_send', { chat_id, text, disk, ports, cleanup, replaces });
export const aiCancel = (chat_id) => call('ai_cancel', { chat_id });
/** Chỉ quên cuộc trò chuyện trong RAM; bản đã lưu vẫn ở danh sách "Cuộc trò chuyện đã lưu". */
export const aiReset = (chat_id) => call('ai_reset', { chat_id });
/** Cuộc trò chuyện đã lưu (Giữ cuộc trò chuyện khi đóng app): [{ id, title, updated_ms, turns }], mới nhất trước. */
export const aiChatsList = () => call('ai_chats_list');
/** Mở lại một cuộc đã lưu: backend nạp lịch sử để trò chuyện tiếp. Trả { id, title, dropped, msgs } hoặc null (không còn). */
export const aiChatOpen = (chat_id) => call('ai_chat_open', { chat_id });
/** Lưu ngay cuộc đang mở (khi vừa bật tuỳ chọn); true = đã lưu. */
export const aiChatSave = (chat_id) => call('ai_chat_save', { chat_id });
/** Xoá một cuộc đã lưu (huỷ lượt đang chạy của nó). */
export const aiChatDelete = (chat_id) => call('ai_chat_delete', { chat_id });
/** Xoá mọi cuộc đã lưu (huỷ mọi lượt đang chạy); trả số cuộc đã xoá. */
export const aiChatsClear = () => call('ai_chats_clear');

// ---------- Ổ cứng (phân tích dung lượng, xem docs/contract-v2.md "Disk usage") ----------
// Sự kiện: 'du' (Progress, ~4 lần/giây trong lúc quét và một lần khi xong).
export const duDrives = () => call('du_drives');
/** -> Progress, hoặc null khi đã có lần bắt đầu mới hơn / đã đóng trong lúc mở thư mục */
export const duStart = (root) => call('du_start', { root });
export const duProgress = () => call('du_progress');
/** Tệp chiếm nhiều chỗ nhất trong lần quét: { files: [{ path, name, dir, size, alloc, mtime, locked? }], over? }, null = lần quét không còn. */
export const duBiggest = (scan) => call('du_biggest', { scan });
export const duChildren = (scan, ids, sort = 'size', desc = true, limit = 500) => call('du_children', { scan, ids, sort, desc, limit });
export const duFiles = (path, limit = 2000) => call('du_files', { path, limit });
export const duCancel = () => call('du_cancel');
export const duClose = () => call('du_close');
/** Đưa cây quét về đúng với đĩa cho các đường dẫn này -> { inexact: string[] }. `budgetS`: đo tối đa bao nhiêu giây (mặc định 8). */
export const duSyncPaths = (paths, budgetS = null) => call('du_sync_paths', { paths, budget_s: budgetS });
export const duDelete = (paths, permanent) => call('du_delete', { paths, permanent });
/** Thông tin các đường dẫn sắp xoá: [{ path, exists, is_dir, size, files, blocked?, warn?, cloud? }]. `exact`: đường dẫn của cây quét, giữ
 *  đúng từng chữ (tên có thể kết thúc bằng khoảng trắng); không có thì là chữ trợ lý viết. */
export const duLookup = (paths, exact = false) => call('du_lookup', { paths, exact });
/** Xoá nhiều mục đã chọn (permanent = không qua Thùng rác), trả [{ path, ok, error?, inexact? }] và bỏ chúng khỏi cây quét.
 *  Bị huỷ / bỏ qua ở hộp thoại của Windows -> mục còn đó có error = du.err.cancelled (không hỏi lại từng mục). */
export const duDeletePaths = (paths, permanent) => call('du_delete_paths', { paths, permanent });
export const duExists = (path) => call('du_exists', { path });
export const duOpen = (path, isDir) => call('du_open', { path, is_dir: isDir });
export const duMenu = (path, isDir, shift) => call('du_menu', { path, is_dir: isDir, shift });
/** Hộp chọn thư mục của Windows. Trang không gọi thẳng: dùng `folderPick.pick()` (folderPick.svelte.js). */
export const duPickFolder = () => call('du_pick_folder');
/** Thư mục con của một thư mục cho hộp chọn của app: { path, parent, dirs: [tên] } */
export const fsDirs = (path) => call('fs_dirs', { path });
// Dọn dẹp: quét trả kết quả sau ~2 s; mục đo xong sau đó đến qua sự kiện 'cleanup_item' { scan, item }.
export const cleanupScan = () => call('cleanup_scan');
/** Dọn các mục (theo mã) của lần quét `id`. */
/** `parts`: { id: [chỉ số thư mục gốc] } cho mục chỉ dọn một phần (mục khác dọn hết). */
export const cleanupApply = (id, items, keepRecent, parts = {}) => call('cleanup_apply', { id, items, keepRecent, parts });

// ---------- Biến môi trường (docs/contract-v2.md "Env") ----------
/** { vars: [Var], can_system, took_ms, history: [Change], errors: { user, system, history } } */
export const envList = () => call('env_list');
/** các mục vừa gõ, chưa lưu -> [{ raw, expanded, exists, note, … }] cùng thứ tự */
export const envCheck = (entries) => call('env_check', { entries });
/** Đặt (`value` chuỗi) hoặc xoá (`value` null) biến. `base` = giá trị gốc đang hiện (null = chưa có). Trả { change, conflict }: conflict =
 *  { current } khi giá trị trong Windows đã khác base (chưa ghi gì); cả hai null = không đổi gì. */
export const envSet = (scope, name, value, base) => call('env_set', { scope, name, value, base });
/** Hoàn tác thay đổi `id` của lịch sử; trả như envSet (conflict: biến đã đổi tiếp sau thay đổi đó). `old` = giá trị sẽ được đặt lại
 *  mà trang đang hiện (null = xoá biến); lịch sử không còn khớp -> lỗi. */
export const envRestore = (id, old) => call('env_restore', { id, old });
/** Xoá lịch sử hoàn tác. */
export const envHistoryClear = () => call('env_history_clear');

// ---------- Ứng dụng đã cài (docs/contract-v2.md "Apps") ----------
/** { apps: [App], took_ms, store_error, usage_full, usage_since } */
/** force = bỏ bản nhớ, đọc lại hết (nút Làm mới). Không force: backend trả bản nhớ nếu chưa cài / gỡ gì (~1 ms). */
export const appsList = (force = false) => call('apps_list', { force });
/** Đo thư mục cài đặt; từng thư mục xong -> sự kiện 'app_size' { gen, path, bytes, files, done }. Gọi lại = huỷ lần trước. */
export const appsMeasure = (gen, paths) => call('apps_measure', { gen, paths });
export const appsMeasureStop = () => call('apps_measure_stop');
/** Chạy trình gỡ của app; trả tên app. Kết quả -> sự kiện 'app_uninstall' { id, name, state, via, late, restart, error, took_ms }, một hoặc hai lần
 *  (state: 'removed' | 'kept' | 'waiting' | 'detached' | 'expired', xem docs/contract-v2.md). */
export const appsUninstall = (id) => call('apps_uninstall', { id });
export const appsModify = (id) => call('apps_modify', { id });
/** Bỏ khỏi danh sách một app mà trình gỡ không còn (`broken` = 'gone'). Trả { name, backup } (tệp .reg để khôi phục). */
export const appsRemoveEntry = (id) => call('apps_remove_entry', { id });
/** Thôi chờ trình gỡ đang chạy: nhả lượt gỡ, app vẫn theo dõi trong nền ('app_uninstall' báo 'detached'). */
export const appsUninstallStop = () => call('apps_uninstall_stop');
/** what: 'folder' | 'registry' */
export const appsOpen = (id, what) => call('apps_open', { id, what });
/** Thư mục cài đặt + thư mục liên quan (đã đo): [Found] */
export const appsRelated = (id) => call('apps_related', { id });
/** Phần còn sót: { items: [Found], took_ms, removed_known, windowsapps_error, incomplete }.
 *  Found = { path, package, kind: 'folder'|'package'|'info', area, owner, reason, sure, shared, bytes, files, newest, partial } */
export const leftoversScan = () => call('leftovers_scan');
/** Dọn thư mục đã chọn: [{ path, owner, shared }] như trên màn hình (backend đọc lại danh sách app trước khi xoá).
 *  Trả từng mục như duDeletePaths. */
export const leftoversDelete = (items, permanent) => call('leftovers_delete', { items, permanent });
export const leftoversRemovePackages = (names) => call('leftovers_remove_packages', { names });
export const leftoversForget = (name) => call('leftovers_forget', { name });

// ---------- Cổng (xem docs/contract-v2.md "Ports") ----------
/** { uses: [{ proto, port, addrs, pid, conns, reach, name, exe, cpu, mem }], took_ms, pending } */
export const portsList = (udp) => call('ports_list', { udp });
/** Cổng không ai nghe có mở được không: 'free' | 'reserved' (Windows giữ chỗ) | 'held' (có chương trình gắn mà không nghe). */
export const portProbe = (port) => call('port_probe', { port });
export const openPort = (port) => call('open_port', { port });
/** name ∈ services | tasks | startup_folder | storage */
export const openTool = (name) => call('open_tool', { name });
