# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Details live in `docs/`. Read the matching doc before working in that area:
- `docs/architecture.md`: how each backend module and page works (scanners, monitor, Disk/MFT, Cleanup, Apps, leftovers, last used, AI, agent tools, MCP, tray, update), with measured numbers.
- `docs/design-system.md`: UI rules (page anatomy, shared components, tables, inspector, Settings page, look). **Read it before any UI work.**
- `docs/contract-v2.md` (JS ⇄ Rust contract + AI spec), `docs/i18n.md`, `docs/agent-tools-plan.md`, `docs/auto-update-plan.md` (release, signing, CI).

## Project

Windows-only desktop app "Vietnamese's Ultimate W App" (Tauri 2 + Svelte 5 + Vite, plain JS; the Rust backend calls Windows APIs directly). It views and toggles everything that auto-starts with Windows (Registry Run/RunOnce/Policy, Startup folders, Scheduled Tasks, services, MSIX StartupTasks) and has pages for processes, performance, services, disk usage, cleanup, installed apps, environment variables and ports, plus an AI assistant and a read-only MCP server.

- **Names:** only the display name is "Vietnamese's Ultimate W App". Everything internal is `fomeg-windows-app`: exe, lib `fomeg_windows_app_lib`, `fomeg-windows-app-mcp.exe` / MCP server name, data dir `%LOCALAPPDATA%\fomeg-windows-app`, registry backup key `Software\fomeg-windows-app\Disabled` (HKCU, or HKLM for machine-wide entries), identifier `com.fomeg.windows-app`, env vars `FOMEG_*`. Never reintroduce the old names (`quanlykhoidong`, `QuanLyKhoiDong`, `com.quanlykhoidong.app`); `core/migrate.rs` moves old data once at startup.
- **Language:** the UI is bilingual, Vietnamese (default) and English. Comments, log messages and README stay Vietnamese.
- **Layout:** `src/` (Svelte UI), `src-tauri/` (Rust backend, `locales/` for backend strings), `mcp/` (MCP server crate), `docs/`, `scripts/`. The root `Cargo.toml` is a workspace (`src-tauri` + `mcp`) with one `Cargo.lock`, one `target/` and the profiles (`release`, `ci`). `RustWTM/` is a reference project only (the look and icons follow it).

## Commands (repository root)

```powershell
npm install
npm run tauri dev       # Vite :1420 + debug exe, NOT elevated (writes fail with "Không đủ quyền"); debug builds use their own browser profile (`…windows-app.dev`)
npm run dev             # UI only in a browser, mock backend (src/lib/mock.js + mock-v2.js)
npm run tauri build     # target\release\fomeg-windows-app.exe (builds and embeds the MCP exe first)
npm run build:mcp       # target\release\fomeg-windows-app-mcp.exe
npm run build:setup     # NSIS installer like CI (unsigned; release.yml signs it)
npm test                # daily check: quick Rust tests + JS tests + i18n in parallel, skips what did not change
npm run test:full       # everything, also the machine_* tests that read (one writes and undoes) the real PC
npm run test:js         # only tests/js (frontend logic + commands vs mocks vs contract)
npm run check:i18n      # missing i18n keys (frontend + tr!) / hard-coded Vietnamese (CI runs it)
npm run bump 0.3.1      # or patch|minor|major; package.json is the only version source
npm run notes           # preview the GitHub Release body
npm run licenses        # rewrite THIRD-PARTY-NOTICES.txt after adding or updating a dependency (a JS test checks it)

# backend: inside src-tauri/, or at the root with -p fomeg-windows-app
cargo check
cargo clippy
cargo test --lib --test ai_http -- --skip machine_
cargo test --lib exe_path_parsing                   # single test
cargo test --release --test tick -- --ignored --nocapture   # timing only
```

- Test in the dev profile (a one-line edit builds in seconds); `--release` links with LTO for minutes and is only for timing and shipping. A test that touches the real PC (registry, processes, scans) starts with `machine_`: `npm test` skips it, `test:full` and CI run it. Under `cfg!(test)` `util::data_dir()` is a temp folder (`tests/*.rs` call `util::use_test_data_dir()`).
- Every build embeds `app.manifest` (`asInvoker`): the app opens with normal rights and `core/elevate.rs` restarts it as administrator on request. Write code and UI for the normal-rights case first; a "needs admin" error must start with U+2063 (`errors.need_admin`), then the UI offers the restart by itself. The manifest must keep the Common-Controls v6 dependency (Tauri needs it).
- A panic stops only the work it happened in (logged as `[SẬP]`, the UI gets `errors.internal`), except on the window thread or in a callback Windows calls: those end the app, so bounds-check there and in raw byte parsing. Whatever other threads wait for (a counter, a "done" flag, a busy slot) must be released by a `Drop` value or run inside `crash::caught`; lock with `util::lock`, never `.lock().unwrap()` or `if let Ok(..) = x.lock()`.
- Release has no console (`windows_subsystem = "windows"`). Diagnose with `util::log_line` (`%LOCALAPPDATA%\fomeg-windows-app\log.txt`) or by returning `Err(String)` to the UI.
- `tauri.conf.json` must keep `plugins.updater` (pubkey `""`) or the app fails at startup. The release `productName` uses a typographic `’`; an ASCII apostrophe breaks Tauri's NSIS script.

## Where things are

- Backend `src-tauri/src/`: `lib.rs` (setup + handler list), `commands.rs` (every Tauri command), `state.rs` (`AppState`, metrics history 15 min – 6 h), `monitor.rs` (the single sampling thread), `tray.rs`, `update.rs`, and `core/`, one module per feature (`scan`, `actions`, `procs`, `metrics`, `gpu`, `du` + `du/mft`, `cleanup`, `apps`, `leftovers`, `usage`, `env_vars`, `ports`, `ai`, `agent_tools`, `mcp`, `agent_pipe`, `autostart`, `elevate`, `shell`, `i18n`…).
- Frontend `src/lib/`: `App.svelte` (lazy `PAGES` map), per page a `*Page.svelte` + `*Inspector.svelte` + `*.svelte.js` store, `api.js` (every backend call), shared components (see `docs/design-system.md`).

## Rules

### Backend and contract
- The JS ⇄ Rust contract is `docs/contract-v2.md`, wrapped by `src/lib/api.js` and mirrored by `src/lib/mock.js` / `mock-v2.js`. A new or changed command updates `commands.rs` (+ the handler list in `lib.rs`), the contract doc, `api.js` and the mocks together. Tauri converts args to camelCase; the AI commands use `rename_all = "snake_case"`.
- A sync (non-`async`) command runs on the window thread and may only read or write a variable. Anything that touches the disk, spawns a process, sorts or copies bulk data is `async` + `spawn_blocking`.
- `Item.kind` decides how an entry is toggled (`core/actions.rs::toggle`) and how its RAM is matched (`core/track.rs`); the meaning of `key1/key2/key3` per kind is documented on `Item` in `core/mod.rs`. A service appears twice (`Svc` + a startup `Service` copy with the same `key1`): after a change, update both.
- Send codes, not labels: `start_type` auto|delayed|demand|disabled|boot|system, `state` running|stopped|starting|stopping|paused|pending. The UI translates them.
- `CRITICAL` (`core/mod.rs`) services are never set to Manual/Disabled or stopped; critical system processes are never killed.
- Caching: cheap change detection + explicit invalidation after our own actions, never a long blind TTL (the Apps cache in `docs/architecture.md` is the model).
- Every write, rename or delete in the data folder or the log folder goes through `core/user_rights.rs` (`enter` / `as_user`, or `util::write_atomic`), so an elevated app writes there with the user's normal rights. If that fails, skip the write.

### AI, agent tools, MCP
- `core/agent_tools.rs` is ONE read-only `Toolbox` shared by the in-app assistant and the MCP server. **No tool may change the machine.** A feature with new data gets its tool in the same change (description + schema + a case in `real_tools_run`).
- The AI never acts. It proposes changes in a fenced block whose language is a registered kind (`xoa`, `don_dep`, `dich_vu`, `ket_thuc`, `tat_khoi_dong`, `bien_moi_truong`…), and the user confirms them in the shared `ActionReview` popup. A new kind = register it in `aiActions.js` + a handler in `reviewKinds.js` + teach the block in `SYSTEM` (`core/ai.rs`).
- Machine/page context goes into the user turn as a tagged block (`<system_snapshot>`, `<disk_scan>`, `<cleanup>`, `<ports>`), never into the cached system prompt, and is not re-sent unchanged.
- API keys are DPAPI-encrypted in `ai.json` and stay in Rust; all AI traffic goes from Rust. Saved conversations (`chats\*.chat`) are DPAPI-encrypted too and never contain thinking blocks. Tests use a temp config path / `ChatStore::at(temp dir, temp ai.json)`, never the user's real `ai.json`, chats or log.
- The MCP server is a separate crate (`mcp/`): the app embeds the finished exe, and the server stays free of the window, tray and updater code.

### i18n (`docs/i18n.md`)
- **Every new user-facing string in BOTH languages**: frontend `t()` + `src/lib/i18n/{vi,en}/<area>.js`; backend `tr!` + `src-tauri/locales/<area>.yml`. Run `npm run check:i18n` before finishing.
- Never call `t()` in a module-level constant (it won't update): use `$derived`, `labels()` or a function. Don't match backend/model text in Vietnamese only (regexes that must read it carry `// i18n-ignore`).
- UI-facing backend errors/labels are translated; model-facing text (agent tools, MCP, AI prompts) is not.

### Frontend
- Svelte 5 runes, plain JS. No UI, chart or icon libraries and no heavy dependencies (WebView RAM/CPU): tables = `DataTable.svelte`, charts = `Chart.svelte`, icons = `Glyph` (Segoe Fluent) / `NavIcon` (RustWTM line icons).
- Every page except the Dashboard is lazy (`PAGES` in `App.svelte`). Never import a page or its store statically from `App.svelte` / `Sidebar` / `StatusBar`.
- Write localStorage only through `src/lib/storage.js` (`setItem`, or `savePref` / `prefs.set`): the elevated window runs in private mode and hands its options over through `core/ui_prefs.rs`.
- Page data lives in a module store (`*.svelte.js`) so switching pages doesn't rescan. Every store calls `import.meta.hot.decline()`.
- Effects that write state must `untrack` the writes. Big lists: `$state.raw`, or plain Maps + a version counter.
- UI changes follow `docs/design-system.md` (shared components, CSS variables only, both themes). Preview them on the mock with `npm run dev`.

### Performance
- Nothing polls or samples unless its page or panel is visible; hidden, minimized or paused = no work (UI: `win.hidden` from `win.svelte.js`; `document.hidden` stays false when minimized). Reuse the monitor's sample or an existing scanner instead of new system calls.
- Long work never blocks the UI: show partial results early and stream the rest through events.
- Filesystem walks: `du::list_dir`, ≤ 6 threads, never follow junctions/symlinks, always a time budget.

### Changelog and release
- Every user-visible change is covered in `## [Unreleased]` of BOTH `CHANGELOG.vi.md` (`Thêm mới`, `Thay đổi`, `Ngừng hỗ trợ`, `Đã gỡ bỏ`, `Sửa lỗi`, `Bảo mật`) and `CHANGELOG.md` (`Added`, `Changed`, `Deprecated`, `Removed`, `Fixed`, `Security`), same order and count. Format: `- **Short bold lead.** What the user sees and where (page / button names as in the UI), numbers when measured.` Never list CI, refactors, renames, docs or test-only changes. **Keep a version short: about 25 lines.** Small fixes on the same page share one line: extend that line instead of adding a new one.
- Release notes / preparing a version: use the `/changelog` skill. Work on `dev` and open a PR into `main`; `main` publishes `v<version>` (see `docs/auto-update-plan.md`). Never commit the signing key.

### Editing
- Text with backslashes (Windows paths, regex, `\n` in JS/Rust/Markdown): edit with the Edit tool, not shell heredocs or Python scripts, which collapse `\\`. Several files use CRLF; scripts that patch files must keep it.
- When a behaviour described in `docs/` changes, update that doc in the same change.
