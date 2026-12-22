# Design system (must follow)

Read before any UI work. Moved out of `CLAUDE.md`.

The current pages (Processes, Startup, Services, Ports, Cleanup) are the reference: compact, dense, calm, like RustWTM / Task Manager. A new page or feature must look and behave the same, built from the shared pieces below. If a piece is almost right, extend it with an optional prop (as `DataTable` got `onfocus`/`ontoggle`) instead of copying it. If two pages grow the same markup or logic, move it into a shared component or module.

## Page anatomy (top to bottom)
1. **Page head** `header.page-head`: `h1` + ONE muted line, then `.ph-actions` on the right (nowrap). The muted line is a summary: plain text, or `.ports-sum` with `<b>` numbers separated by `.dot-sep` (`|`); warnings use `.warn-text`. Actions, in this order: small timing (`.faint.small`, e.g. "1.8 s"), "Hỏi AI" (`Glyph chat`), the inspector toggle (`insp.fits` only, `pane`/`paneClose`), refresh / re-scan as `RefreshButton` (timing goes in its `info`), then at most one primary or danger action (`btn danger solid`). Refresh is never `primary`.
2. **Filter bar** `.toolbar.wtm-bar`: `SearchBox` (280 px) + `FilterTabs` (underlined tabs with counts; `[id, text, count]`) + `span.grow` + `label.check` checkboxes on the right.
3. **Optional chips** `.chips.src-chips` with a label `span.chips-lbl` ("Nguồn:", "Khởi động:"). Chips have counts and toggle on click. When a non-default filter is on, offer a way back ("Mọi nguồn", "Về mặc định").
4. **Count line** `p.muted.small.count-line`: "N mục · …". Short status goes here (e.g. "đang đo 2 mục…" with `span.spin.xs`, and what needs admin rights: `<AdminHint text={…} />` as the last part).
5. **Table**: `DataTable` fills the rest. Cards (`.card`, e.g. the Ports tools card) go above the table only when they are the page's main tool.

## Shared building blocks (use these, don't re-create them)
| Need | Use |
| --- | --- |
| Table + right detail pane | `SplitView` + `InspState(key)` (`inspector.svelte.js`) + an inspector built on `InspectorShell` |
| Any list / table | `DataTable.svelte` (virtual rows, resizable columns saved under `storageKey`, sort, keyboard, check column via `selection` or `checked`/`oncheck` with Shift ranges) |
| Search | `SearchBox.svelte` (debounced, Ctrl+F) |
| Tabs with counts | `FilterTabs.svelte` |
| Row / item actions | `ContextMenu.svelte` (`items: [{ id, label, glyph?, danger?, disabled?, sep? }]`, `onpick(id)`) + the inspector's action row |
| Multi-select actions (≥ 2) | `BulkBar.svelte` |
| On/off | `Toggle.svelte`. Service start type: `ModeSelect`. Service state: `StatePill` |
| Live RAM | `RamCell.svelte`. Charts: `Chart.svelte` (canvas, redraws only on new data) |
| Confirm a dangerous action | `store.confirm({ title, message, okLabel, danger, checkLabel?, checked?, checkWarn?, checkDanger? })` (`ConfirmModal`). `message` / `okLabel` may be functions of the checkbox state, e.g. the Leftovers tab's "Xoá vĩnh viễn" box, which starts from a setting and turns red with a warning while ticked |
| Notify a result | `toasts.success/error(title, lines[])`. Never `alert` |
| AI proposes actions | a registered block kind (`aiActions.js`) + handler (`reviewKinds.js`) + the shared `ActionReview` popup. Options: `{ id, label, warn?, init?(), danger?, when?(review, rows) }` (`danger` for irreversible choices such as permanent delete; `when` hides an option that doesn't apply, and a hidden option counts as off) |
| Refresh / re-scan | `RefreshButton.svelte` (`onclick`, `busy`, `label`, `busyLabel`, `info`, `title`; plain `btn`, spinning icon). Startup/Services/Overview: `<RefreshButton {...store.refreshProps} />` |
| Drive / folder / file icon | `FsIcon.svelte` (`kind`: disk, folder, file, files, recycle; folders use `--folder` yellow). Same icon on every page that shows files (Disk, Cleanup…) |
| Page icon | `NavIcon` (RustWTM line icons). Small UI icons: `Glyph` (Segoe Fluent) |
| Formatting | `format.js` (`fmtBytes`, `fmtInt`, `fmtPct`, `collator`, `errText`, `copyText`) |
| Saved UI prefs | `loadPref` / `savePref` (`prefs.svelte.js`) for sort / toggles a user expects to persist |
| A setting / option | `OptionRow.svelte` (RustWTM `option`: one card per option, `glyph` + `title` + muted `desc` on the left, the control on the right; `on`/`onchange` alone = switch with "Bật/Tắt"; `stateLabel` replaces that text while the real state is unknown (`'–'`, never "Tắt"); `below` snippet for status/small buttons, buttons in `.opt-actions`). Groups get an `h2.opt-group` heading. Rows sit in a container (`.set-col` / `.opt-list`, `container-type: inline-size`) and stack below 520 px, so the same rows work in the AI panel |
| Something needs admin rights | `AdminHint.svelte`: a quiet sentence + the link "Mở lại bằng quyền Admin", drawn only while the app runs with normal rights (`text` = in the count line; without `text` = after a sentence of your own). Error toasts and `ActionReview` rows add the button by themselves for errors with the admin mark (`admin.helps(text)`). Normal rights are the normal state: no warning colors, no banner, controls stay enabled |
| AI provider settings | `AiSettings.svelte` (used by the Settings page and the AI panel; never copy its form) |

## Tables
- `DataTable` with `selection` (a `SvelteSet`): click = select one row (the inspector shows it), Ctrl/Shift-click or the checkbox column = multi-select, double-click/Enter = `insp.open()`, right-click = `onmenu(e, row)`. Arrows, PgUp/PgDn, Home/End, Space, Ctrl+A, Esc work.
- Without `selection` the table is read-only. It still has a focused row: `onfocus(id)` drives the inspector, and Space calls `ontoggle(row)`.
- **Every row checkbox is DataTable's own check column, never a checkbox drawn inside a `cell` snippet.** When the tick means something other than "selected" (Cleanup's "will clean"), pass `checked` (a reactive Set of ids) + `oncheck(ids, on)` (+ `canCheck(row)`, `checkLabel`, and `canCheckAll(row)` for rows the header box must leave alone, such as app packages in Leftovers) to a read-only table. Both modes behave the same: header box = all visible rows, click a box = toggle one, Shift+click a box or row = the whole range from the last clicked/focused row, Ctrl+click = toggle one, Space = toggle the focused row, checked rows are highlighted. Any other list of checkboxes (e.g. the `ActionReview` popup) must also support Shift+click ranges. Don't `preventDefault` a checkbox click to "control" it: the browser flips the box back after Svelte has drawn it.
- Row height 30–32 px, one line per row, text ellipsized with a `title` tooltip. Numbers right-aligned in `.mono`. Size columns: a thin `.res-bar` + value (`.size-cell`). Status: a small pill (`.pill`, `.safety.ok/.warn`), not colored text blocks.
- Don't put several buttons in a row. Row actions live in the inspector and the context menu. If a fixed action column is really needed (Ports tools card), use `.act-slots` so missing buttons keep their space and columns stay aligned.
- Unknown / still-loading values show `đang đo…` / `–` in `.faint`, never 0. Loading tables use the built-in skeleton (`loading`).
- `BulkBar` shows only for ≥ 2 selected. A single selection acts through the inspector.

## Settings page
- Like RustWTM's Settings: page head (the muted line describes the current category), then the category bar (`FilterTabs` without counts in `.toolbar.wtm-bar`, last category remembered as `ui:settingsTab`), then a scrolling `.set-body` with one full-width column (`.set-col`, fills whatever the sidebar and AI panel leave) of `h2.opt-group` headings + `OptionRow`s. Categories: Giao diện, Cập nhật & hiệu năng (update interval `ui:interval`, idle sampling `ui:idleMs`, history length `ui:historyMs` with the estimated RAM in each option), Các trang (per-page prefs: Startup default sources `ui:startupKinds` – one chip per source to tick plus the presets "Như Task Manager" / "Mọi nguồn", `[]` = all sources; an option must be self-explanatory, never a switch whose two states need a "Tắt = … Bật = …" description, `proc:noAskKill`, Apps `ui:staleDays` and `ui:leftoverMode` (`recycle` | `permanent`: how folders ticked in the uninstall popup and cleaned in the Leftovers tab are removed; a select, plus a warning line under the row when permanent; every run still shows the mode and can switch it)), Trợ lý AI, Agent (MCP), Windows (incl. "Thu xuống khay hệ thống khi đóng cửa sổ" and "Chạy app cùng Windows" – its state is read back from the Windows task each time the tab opens, never a pref), Phím tắt, Nhật ký (log file: open it / its folder, change the log folder with the folder picker or reset it – `set_log_dir`, stored in `<data dir>\log_dir.txt`, system folders / Program Files / drive roots refused because the app is elevated, the old log is moved over), Thông tin (version, data folder, full machine specs from `system_info` incl. SMBIOS model/BIOS, with "copy all"). A new setting goes into the matching category as an `OptionRow`; a new keyboard shortcut goes into `KEYS` in `SettingsPage.svelte`. Lists that are not options (shortcuts, machine info) use `.opt-card`.
- **Every row is a real option** (a switch, select, segmented control or action button that does something). Never add an info-only row that looks like a setting. A planned option that is not built yet is an `OptionRow` with `soon` ("Sắp có" badge, its control disabled); build it later instead of leaving text. A safety rule that must not be turned off is shown as a locked switch (`on disabled`) with the reason in `desc`. An option this copy cannot change right now (no admin, dev build…) is a locked switch with the reason in `below` as `.small.warn-text`; `desc` keeps describing the option. If reading the option's state fails, `below` shows the error and a Retry button (`settings.retry`) instead of leaving a locked switch without a reason.
- MCP setup: `mcpClients.js` lists each AI client (Claude Code, Claude Desktop, Codex, Antigravity, Gemini CLI, Cursor, VS Code, Windsurf) with steps, its config file and generated command/JSON/TOML; the user picks one in a select. Snippets always use `mcp_info().path` (release: the current user's `%LOCALAPPDATA%\fomeg-windows-app\fomeg-windows-app-mcp.exe`), never a hard-coded path. Add a client there, not in the page.


## Inspector (right pane)
- Always `InspectorShell`: kicker, icon (`exeIcon` image, else `NavIcon`/`Glyph`), title, `sub` (`span`s separated by `·`), `actions` (controls first, then `.insp-act-break`, then `btn sm` buttons, the AI button as `icon-only`), then the body.
- Body order: one `.insp-card` with `.ic-stats` (2 big numbers) and optionally a `Chart` → a short explanation `p.small` → warnings `p.note.warn` → `.insp-card.res` sections (`.res-head` with a Glyph + bold title + `.res-val`, `.res-row`s, thin `.res-bar`s) → `dl.props.insp-props` → `.cmd-block` for paths/commands (copy button).
- Nothing focused (or several selected) shows an **overview**: `accent` icon, `.insp-counts` (3 numbers), breakdown bars, a "largest / heaviest" list whose rows (`.res-row.link-row`) select that item, and one `.faint.small` hint line.
- Startup and service items show only RAM (live value + chart sampled only while shown, 1/s, ≤ 120 points, paused when hidden), with no CPU/GPU/disk, because the app tracks only RAM for them (`state.rs::matcher`). Link to Processes (`procs.revealPid`) for full metrics. Processes show CPU/RAM/disk/GPU.

## Look and density
- Colors only from the CSS variables in `app.css` (`--bg`, `--panel*`, `--border*`, `--text`, `--muted`, `--faint`, `--accent`, `--green/--orange/--red` + `-soft`). Data colors from `colors.js` (`C.cpu`, `C.mem`, `C.disk`, `C.gpu`…). No hard-coded hex in components; both themes must work.
- Type: 13 px base, 12–12.5 px in tables, 11.5 px for labels and secondary text, 17 px for big numbers (`font-variant-numeric: tabular-nums`), `--mono` for paths, PIDs, ports, sizes in tables. Bold (600) only for titles and key numbers.
- Spacing: 6–10 px gaps, 8 px radius for cards, 6 px for inputs. Buttons: `btn` (30 px), `btn sm`, `btn xs`, `icon-only`. Inputs: `.input` / `.input.sm`.
- Green = good / safe / running, orange = caution, red = danger / destructive. Destructive buttons are `btn danger` (`solid` only for the page's main action) and always go through `store.confirm` or `ActionReview`.
- No continuous animations (only spinners while loading). No new icon or UI libraries.

## Behaviour
- Text is short and plain, written in Vietnamese with an English counterpart (i18n). Say what will happen ("Dọn = xoá vĩnh viễn…") and what is skipped.
- Long work (scans, deletes) never blocks the UI. Show partial results early and stream the rest (Disk page tree, Cleanup `pending` items via events). Keep page data in a module store (`*.svelte.js`) so switching pages doesn't rescan.
- Page-specific AI: a "Hỏi AI" button in the head (`ai.askX()`, sends a backend-built context block, not re-sent unchanged), page suggestions in `AiPanel` (`pageHelp`), and action proposals through the shared `ActionReview` popup. The AI never acts by itself.
- Startup default filter: sources default to the user's choice `prefs.startupKinds` (Settings → Các trang; the app default is Registry Run + Startup folder, `DEFAULT_KINDS` in `store.svelte.js`) on every launch, and the page's "Về mặc định" button returns to that choice. Opening an item from elsewhere (`store.reveal(list, id)`) widens the filters so the item is visible.
- Icons: page/menu icons are RustWTM's line icons (`NavIcon.svelte`, exact coordinates from `RustWTM/crates/wtm-gui/src/navigation.rs`: 19×19, 1.6 px stroke). Use `NavIcon` wherever a page is represented (sidebar, inspector title, overview).
