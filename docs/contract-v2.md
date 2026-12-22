# Backend contract

Every command and event between the UI (`src/lib/api.js`) and the Rust backend. `tests/js/contract.test.mjs` checks that no command, event,
AI tool or action kind is missing here. All sizes are bytes, rates are bytes/second,
percentages are 0..100 floats, times are Unix milliseconds unless stated.

## System metrics

### Event `metrics` (every tick; default 1000 ms, see `set_interval`)
```json
{
  "t": 1764000000000,
  "cpu": { "total": 27.4, "cores": [12.0, 30.5, ...], "mhz": 3120 },
  "mem": { "used": 13900000000, "total": 16800000000, "avail": 2900000000,
           "committed": 24000000000, "commit_limit": 32000000000, "cached": 2500000000,
           "paged_pool": 600000000, "nonpaged_pool": 300000000 },
  "disks": [ { "id": "0", "name": "Đĩa 0 (C: D:)", "active": 1.5, "read": 5600000, "write": 130000 } ],
  "nets":  [ { "id": "19985273102270464", "name": "Wi-Fi", "desc": "Intel(R) Wi-Fi 6E AX211 160MHz", "kind": "wifi",
               "rx": 2400, "tx": 3000, "link_bps": 1201000000 } ],
  "gpus":  [ { "id": "0", "name": "NVIDIA GeForce RTX 3050 Laptop GPU", "util": 8.0,
               "engines": [ { "name": "3D", "util": 8.0 }, { "name": "Copy", "util": 0.0 },
                            { "name": "Video Decode", "util": 0.0 }, { "name": "Video Encode", "util": 0.0 } ],
               "ded_used": 500000000, "ded_total": 4000000000, "shared_used": 100000000, "shared_total": 8000000000 } ],
  "gpu_counters": true,
  "counts": { "processes": 313, "threads": 6052, "handles": 157737 },
  "uptime_s": 15600,
  "battery": { "percent": 100, "charging": false, "plugged": true }
}
```
`battery` is `null` on desktops. `disks`, `nets`, `gpus` keep a stable order and stable `id`s.
`cpu.mhz` is the speed the CPU runs at now (turbo included), averaged over the logical CPUs.
`nets` lists only adapters that are up (not loopback / virtual-filter duplicates); `id` is the adapter's LUID (an internal number, never
shown), `name` the connection name, `desc` the adapter model.
`gpus[].id` belongs to the card: it stays the same when the card's driver restarts or the card comes back later in the same run.
When Windows' performance counters are damaged or turned off, `disks` is empty and `gpu_counters` is `false` (the GPU numbers are then
meaningless zeros): show "–", not 0. The backend tries again every minute.

### Event `ram` (every tick)
`{ t, used, total, items: [[item id, MB]], top: [{ name, mb, count }], reset }`: memory of the startup entries and services
(`core/track.rs`), only the values that changed since the last tick; `reset: true` = the full list, forget the old one. `top` = the ten
program names using the most memory, `count` = how many processes have that name.

### Command `system_info({ refresh? })` → static facts + the disks and GPUs present
The answer is kept for the session. Ask again with `refresh: true` when the disks or GPUs (`id` + `name`) in `metrics` are no longer the
ones it lists (a drive plugged in, a driver reinstalled).
```json
{ "cpu_name": "12th Gen Intel(R) Core(TM) i5-12450H", "cores": 8, "logical": 12, "base_mhz": 2000,
  "mem_total": 16800000000,
  "gpus":  [ { "id": "0", "name": "...", "ded_total": 4000000000, "shared_total": 8000000000 } ],
  "disks": [ { "id": "0", "name": "Đĩa 0 (C: D:)", "model": "KXG60ZNV1T02 NVMe KIOXIA 1024GB", "size": 1024000000000, "ssd": true } ],
  "os": "Windows 11 Home 26H2 26300.1234", "hostname": "DESKTOP-ABC", "user": "An", "boot_ms": 1763990000000,
  "os_installed_ms": 1730000000000,
  "mem_modules": [ { "slot": "Bottom - Slot 1 (left)", "maker": "Micron Technology", "part": "4ATF1G64HZ-3G2F1",
                     "size": 8589934592, "kind": "DDR4", "form": "SODIMM", "speed": 3200 } ],
  "mem_slots": 2, "board": "HP 8A4F",
  "system": "HP Victus by HP Gaming Laptop 15-fa0xxx", "bios": "AMI · F.28 · 08/19/2024" }
```
`mem_modules` / `mem_slots` / `board` / `system` (SMBIOS type 1 maker + product) / `bios` (type 0 vendor · version · date) come from the firmware SMBIOS table (`core/smbios.rs`, ~0.1 ms, read once and cached
with the rest of `system_info`). Any of them may be empty/0 when the firmware doesn't fill them in; `speed` is the configured
speed in MT/s (0 = unknown); JEDEC maker codes like `802C` are mapped to names.

`base_mhz` is the highest rated speed of the CPU's cores. `disks[].ssd` is `true`, `false` or `null` when the drive does not say (USB
sticks, card readers, virtual disks).

### Command `metrics_history({ since? })` → columnar history (length set by `set_history_len`, default 1 h)
```json
{ "t": [..], "cpu": [..], "mem": [..used bytes..],
  "disks": { "0": { "active": [..], "read": [..], "write": [..] } },
  "nets":  { "<id>": { "rx": [..], "tx": [..] } },
  "gpus":  { "0": [..util..] } }
```
All arrays have the same length as `t`, oldest first, and `t` is strictly increasing (if the PC clock goes back, points newer than the
new sample are dropped). A device that appeared later is padded with 0.
The last 15 minutes hold every sample (at the live interval, or the idle interval while hidden). Older samples are merged into one point
per 5-second slot (`floor(t / 5000)`): the point keeps the time of the slot's first sample and the HIGHEST value of each series, so short
spikes stay visible (the same max the charts take per pixel column). `since` (ms, optional, `null` = everything) returns only points with
`t > since`; the UI uses it to fill the gap after the window was hidden, minimized or paused (no `metrics` events meanwhile).

### Command `set_history_len({ ms })`
`ms` ∈ {900000 (15 min), 1800000 (30 min), 3600000 (1 h, default), 10800000 (3 h), 21600000 (6 h)}; anything else → `Err` (localized).
Sync: it only stores the value, the monitor drops older points on its next sample. The value lasts for the session; the frontend re-sends
the saved value (`ui:historyMs`) at startup (also while an app started with Windows waits in the tray, see `launch_info`). Size: ≤ 1 801 full-resolution points + ≤ (length − 15 min) / 5 s merged points, about 0.55 KB
each in the backend with 2 disks / 2 adapters / 1 GPU (at most ≈ 1.3 MB for 1 h, ≈ 3.3 MB for 6 h), plus the UI's own arrays (same two tiers).

### Command `set_interval({ ms })`
`ms` ∈ {500, 1000, 2000, 5000} or `0` = pause updates. Default 1000. Persists for the session.

### Event `window_state` + command `set_visible({ visible })`
Event `window_state` → `{ hidden: bool }` when the window is minimized, restored, hidden to the tray or shown again. Minimizing does not change `document.hidden` in WebView2, so the UI uses `win.hidden` (`src/lib/win.svelte.js` = this event or `document.hidden`) for every timer and poll, never `document.hidden` alone. `set_visible` only reports `document.hidden` itself (on `visibilitychange`); the backend knows the window's state without it.
While hidden the backend keeps sampling every `set_idle_interval` ms (default 5 s) for history but emits no `metrics`/`procs` events.

### Command `set_idle_interval({ ms })`
`ms` ∈ {5000 (default), 15000, 60000} or `0` = take no samples while hidden / minimized / paused (the history gets a gap). The frontend re-sends the saved value (`ui:idleMs`) at startup.

### Commands `relaunch_admin({ page, prefs })`, `ui_prefs_save({ prefs })`
The app runs with normal rights (`asInvoker`). This starts its own exe with `ShellExecuteEx("runas")` (UAC prompt) and exits this instance; the new copy waits for the old one (`--after=<pid>`) and opens `page` (`--page=<id>`, a lowercase page id; anything else opens the Overview). Returns `false` when the user answers No (the app keeps running), `Err` when Windows could not start it. The UI goes through `admin.relaunch()` (`src/lib/admin.svelte.js`), which asks first.

`prefs` = every UI preference as `{ key: string }` (`storage.js` `snapshot()`). The elevated window runs in private mode, so its localStorage starts empty and is lost when it closes: the backend keeps `prefs` in `<data_dir>\ui_prefs.json` and the next instance reads it once, deletes it and fills localStorage before the page runs (without the "don't ask again" choices when that window is elevated). `ui_prefs_save` does the same from the elevated window after each change, for the next normal start; a normal instance ignores it.

### Command `set_zoom({ percent })`
Zooms the whole window content (WebView2 zoom factor, clamped to 50–200 %): "Cỡ chữ và giao diện" in Settings → Giao diện (`ui:zoom`, one of `ZOOMS` in `prefs.svelte.js`). The backend does not keep it: `main.js` sends the saved value before mounting the UI (only when it is not 100). The smallest window size grows and shrinks with it (never larger than the screen's work area). `devicePixelRatio` includes this zoom, `screen.width` / `screen.height` do not.

Errors that only say the user chose Cancel in a question drawn by Windows (admin window, `core/ask.rs`: `ask.err.declined`) start with U+2064; toasts drop them (`format.js` `declined`). In the admin window these commands ask that way before they act: `du_delete` / `du_delete_paths` / `leftovers_delete` with `permanent`, `leftovers_remove_packages`, `env_set` / `env_restore` for `system`, and `toggle_items` for entries with `user_backup`.

"Needs admin rights" errors of every command start with the invisible character U+2063 (`errors.need_admin` and the like in `src-tauri/locales`), also when they are part of a longer message. `needsAdmin(text)` in `format.js` finds it, so the UI can offer the restart in both languages.

### Command `set_locale({ locale })`
`"vi"` (default) or `"en"`: language of backend messages (`tr!`, `src-tauri/locales/*.yml`) and of the AI assistant's replies.

### Command `set_close_to_tray({ on })` + event `tray`
`on = true`: the window's close button hides the window to the system tray instead of exiting (only while the tray icon exists). The UI calls it at startup with `prefs.trayOnClose` and when the option changes; the backend default is off. Event `tray` → `{ hidden: bool }` whenever the window is hidden to / shown from the tray (also when a second start of the app shows the running one).

### Event `quit_asked` + command `quit_app()`
Quit in the tray menu (or the close button when it exits the app) while work is running (`core/jobs.rs`: deleting files, cleanup, removing packages, changing services, waiting for an uninstaller) shows the window and sends `quit_asked` → `{ jobs: string, cut: bool, uninstall: bool }` (translated list; some work would stop halfway; an uninstaller is running) instead of exiting. The UI asks and calls `quit_app` to exit anyway. Quitting again within 30 s exits without asking. `update_install` and `relaunch_admin` return an error (`app.err.busy`) while such work runs. Deleting and cleaning exclude each other the same way (`jobs::start_deleting`): `du_delete`, `du_delete_paths`, `leftovers_delete` and `cleanup_apply` reject with that error while another of them runs.

### Command `launch_info()` → `{ autostart, hidden, page, private, safe }`
- `autostart`: Windows started the app at sign-in (`fomeg-windows-app.exe --autostart`, see Autostart).
- `page`: page to open first when the app was just restarted as administrator, else `null`.
- `private`: the window was restarted as administrator; send preference changes with `ui_prefs_save`.
- `safe`: the last start did not survive its first 20 seconds (`core/start_guard.rs`). The UI then draws only `SafeStart.svelte`, reads nothing and checks for updates at once; "Mở app bình thường" goes on as usual.
- `hidden`: the main window has not been shown yet. It is created hidden (`visible: false` in `tauri.conf.json`), and a normal start shows it in `setup`.

Sync command (reads flags and the command line). `main.js` subscribes to `tray` first, then calls it before mounting the UI. While `hidden`, it only re-sends `set_idle_interval` (when not 5000), `set_history_len` (when not 1 h) and `set_close_to_tray`, then mounts on the first `tray` `{ hidden: false }` (tray icon, tray menu, or the app started again). An app started with Windows therefore draws and scans nothing until it is opened. A second start with `--autostart` while the app already runs exits quietly and never shows the running window.

### Command `start_begin()`
The UI calls it right before its first scan (and after "Mở app bình thường"). The backend puts the mark `starting` in the data folder again for 20 seconds, so a crash in that scan is noticed at the next start; it also clears `safe`.

### Command `get_settings()` → `Settings`
`{ restart_apps, is_admin, admin_session, exe_protected, webview_shared, other_user, log_path, log_dir, log_dir_custom, data_dir }`. `is_admin`: the app has admin rights now. `admin_session`: it has them because the user agreed at the UAC prompt (closing the window then quits); false when `is_admin` comes from UAC being off or the built-in Administrator account. `exe_protected`: the exe is in Program Files, where only admins can replace it; when false the UI warns before restarting as administrator. `webview_shared`: WebView2 is installed for the whole PC; when false (only this account has its own copy) the UI warns there too. `other_user`: null, or `{ running, signed_in }` (account names) when the app runs under another account than the one signed in to Windows (another admin's password was typed at the UAC prompt); per-user data is then that of `running` and the UI shows a banner on every page. `log_dir` is the folder holding `log.txt`
(the user's choice, else `data_dir` = `%LOCALAPPDATA%\fomeg-windows-app`).

### Commands `set_restart_apps({ on })`, `open_log()`
`set_restart_apps` writes the Windows setting "restart apps after signing in" (`restart_apps` in `Settings`). `open_log` opens `log.txt`
in the default text editor through Explorer, with normal rights (creates it when missing).

### Command `set_log_dir({ dir })` → `Settings`
`dir` = an absolute folder (from `du_pick_folder`), or `null` = back to the default. Refused: drive roots, UNC paths,
`du::protected` folders, anything under Windows / Program Files. The folder is created and
write-tested (with the user's normal rights, also when the app is elevated) before it is saved to `<data_dir>\log_dir.txt`; an existing `log.txt` is moved over when the new folder has none.

## Startup items and services — `core/scan.rs`, `core/actions.rs`

`Item` is documented on the struct in `core/mod.rs` (`kind`, `key1`–`key3`). A service appears twice: `Svc` in `services` and a `Service` copy in `startup`. `untracked: true` = a startup entry the app can't tie to a process (it runs through cmd, PowerShell, rundll32… or names no file): the UI says "unknown", not "not running". `host` = the Windows program that only runs something else for the entry (`rundll32.exe`, `cmd.exe`…; list `GENERIC_HOSTS` in `core/track.rs`), empty for an entry with its own file or one of Microsoft; `publisher` is then empty, because the publisher of that program says nothing about the entry. `network: true` = the program file is on another PC or a network drive (`util::on_network`): the app never reads such a file, so `publisher` is empty and `get_icons` answers `null`; the UI says so. `missing: true` = the program file is gone: a full path on a connected local drive for which Windows says "not found" (`util::file_missing`). Unknown (network, drive not plugged in, access denied, bare name, a task that uses `%LOCALAPPDATA%`-like variables) is `false`.

- `scan()` → `{ startup: Item[], services: Item[], took_ms, timings: [[name, ms]], warnings: string[] }`
- `toggle_items({ items, on })` → `[{ id, ok, item?, error? }]` — `item` = the entry read again after the change. RunOnce / Policy entries (`RegMove`) are refused when their command is no longer the one in `item`, when the original key is not one of the known keys (`MOVE_DEFS`), or when another command already has that name. `item.user_backup`: a machine-wide entry an older version stored in HKCU; the page shows the command and asks before enabling it.
  For a service, on/off is compared with its start type read at that moment, and switching on keeps the "delayed" flag it had. A service the app switched off stays listed as off (`services_off.json`, names only).
- `service_set_mode({ names, mode })` → `[{ name, ok, error?, service? }]` — `mode` ∈ auto|delayed|demand|disabled. `service` is the state read again, also on failure (absent when it can't be read). `disabled` also stops the service and waits up to 2 s. `delayed` is refused before anything changes for a service in a load order group. `item.per_user`: a per-sign-in copy (`name_xxxxx`); name, description and start type are the template's, and a new start type is written to the template (all accounts, from the next sign-in).
- `changes_list()` → `[{ id, at, steps: [{ kind, key, before, after }] }]`, newest first (`core/changes.rs`, `<data_dir>\changes.json`, last 100 calls of the two commands above that changed something). `kind: "item"` = startup entry, `key` = `Item.id`, states `on`|`off`; `kind: "svc"` = service, `key` = its name (per-sign-in copy: the template's name), states auto|delayed|demand|disabled. One entry per call, so a bulk change is undone as one.
  There is no undo command on purpose: other programs of the user can edit that file. The UI finds the entry in a fresh `scan` and calls `toggle_items` / `service_set_mode` with the `before` state, so every check and question applies as for a click.
- `changes_clear()` deletes that file.
- `service_control({ names, action })` → same rows — `action` ∈ start|stop; waits up to 8 s for each service, at most 8 at a time; services that others in the list depend on are stopped after them. `ok` with `service.state` starting|stopping = not finished yet.
- `service_states({ names })` → `[{ name, state, pid }]` — state and PID only, for services that are still changing (the page asks once a second, at most 60 s). Services that can't be read are left out.
- `open_location({ item })` — selects its file in Explorer, or shows where the entry is stored when the file is gone (Registry Editor, Task Scheduler, Services, Startup folder). Registry Editor and the consoles need higher rights: a normal-rights app opens them through UAC, and answering No is not an error.

## Autostart (Cài đặt → Windows → "Chạy app cùng Windows") — `core/autostart.rs`
One value in the account's Run key, like any other app: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` → `fomeg-windows-app` = `"<this exe>" --autostart`. The app then starts with normal rights, hidden in the tray. The value is the only source of truth (no UI pref). The Startup page and Task Manager list it as a normal `Run` item and can turn it off (`StartupApproved\Run`).

### Type `Autostart`
`{ state, can_on, can_off, reason, target, exe }`
- `state`:
  - `off`: no value.
  - `on`: runs this exe with `--autostart` and is not turned off in Windows.
  - `disabled`: right command, but turned off (Startup page / Task Manager).
  - `changed`: runs another exe or lacks `--autostart` (wins over `disabled`).
- `can_on` / `can_off`: this copy may write / remove the value.
- `reason` (code; `""` when `can_on`):
  - `dev`: debug build (it loads the UI from Vite).
  - `other_user`: the app runs under another account than the desktop's (explorer) owner, so HKCU is not that account's.
  - `long_path`: the command is longer than the 260 characters Windows runs from the Run key.
- `target`: the command now in the Run key (`""` when `off`). `exe`: this app's exe.

### Command `autostart_get()` → `Autostart`
Reads the value on a blocking thread. `Err` when it cannot be read (never treated as "off").

### Command `autostart_set({ on })` → `Autostart`
- `on: true`: when `!can_on`, `Err` with the reason (localized). Otherwise it writes the command and marks it enabled (this also repairs `disabled` / `changed`), reads it back, and returns `Err` if the state is not `on`.
- `on: false`: deletes the value and its `StartupApproved` mark; needs `can_off`.

Both are logged in `log.txt`. The UI re-reads `autostart_get` each time Settings → Windows opens, and rescans the startup list after a change. Settings shows the switch state as `–` while loading, a read failure with a Retry button, and a "Remove entry" button for `disabled` / `changed` when `can_off`.

### Uninstall
The NSIS uninstaller deletes the value and its `StartupApproved` mark for the account that runs it (`src-tauri/windows/hooks.nsh`, `NSIS_HOOK_POSTUNINSTALL`, skipped when `$UpdateMode = 1`, i.e. during in-app updates). A manual reinstall that picks "Uninstall before installing" keeps the option: the new installer runs the old uninstaller in place (`$EXEDIR = $INSTDIR`), and the value is then deleted only when the "delete app data" box is ticked. Another account that had turned it on keeps a value that points to a missing file, which Windows skips.

## Auto update (`src-tauri/src/update.rs`, see `docs/auto-update-plan.md`)

### Command `update_info()` → `{ enabled, version, repo }`
`enabled` is true only in CI release builds (repo + public key embedded at compile time); self-built / dev copies never update themselves.

### Command `update_check()` → `null | { version, current, notes, date_ms }`
Reads `https://github.com/{repo}/releases/latest/download/latest.json` (30 s timeout). `null` = up to date. The found update is kept for `update_install`. Network / signature errors → `Err(string)` (localized).

### Command `update_install()`
Downloads the update found by the last `update_check`, verifies its signature, runs the NSIS installer (`/P /UPDATE /R`: passive, restart the app) and, once the installer is running, exits the app. Returns only on error (`Err`: no network, bad signature, the user answered No at the UAC prompt, the app is open in another Windows account…) or when `update_cancel` stopped the download (`null`). The update stays available for a retry.

### Command `update_cancel()`
Stops a running download. No effect once installing has begun.

### Event `update_progress`
`{ stage: "download" | "install", got, total }` (bytes; `total` 0 when unknown), at most ~7 per second while downloading, one `install` event when the download is verified.

## Processes

### Command `set_watch({ procs })`
`procs: true` while the Processes page (or anything needing per-process rows) is mounted. When it turns
true the next `procs` event has `reset: true` with every process in `added`.

### Event `procs` (every tick while watched)
```json
{
  "t": 1764000000000,
  "reset": false,
  "added": [ { "pid": 17824, "ppid": 1234, "name": "claude.exe", "exe": "C:\\...\\claude.exe",
               "desc": "Claude", "publisher": "Anthropic", "cmd": "\"C:\\...\\claude.exe\" --type=renderer",
               "start_ms": 1763999000000, "session": 1, "elevated": false, "user": "ADMIN",
               "kind": "app" } ],
  "removed": [ 1111, 2222 ],
  "rows": [ [17824, 0.4, 1180000000, 0, 0.0, 326, 5708], ... ],
  "windows": { "17824": "Claude", "21384": "Brave" }
}
```
- `rows`: one per live process: `[pid, cpu %, private working set bytes, disk bytes/s (read+write on the drives only: no network, pipes or cached reads), gpu %, threads, handles]`.
  CPU % is of the whole machine (like Task Manager, 0..100).
- `kind`: `"app"` (has a visible top-level window, or its ancestor in the same exe group does),
  `"background"`, or `"windows"` (system process: in a part of %windir% only admins can write to, a system process name running
  from System32, or session 0 without a readable path). `odd_place`: named like a Windows system process but running from another folder.
  `kind` can change: the frontend should treat `windows` (sent every ~3 s, else `null`) as the source of truth for
  "has a window" and `added[].kind` as the initial guess.
- `own: true` (left out otherwise): this app's exe or a `msedgewebview2.exe` it started, which draws its window. Never ended.
- `start_ms` names the process together with `pid`: every action sends it back (below).
- `exe`, `cmd`, `user` may be `""` when access is denied.

### Commands
- A process is named by `{ pid, start_ms }`, both taken from the row the user sees (`procRef` in `src/lib/procEnd.js`), never
  looked up again by PID. Windows reuses PIDs: a different or missing `start_ms` is refused as `gone`.
- `proc_kill({ targets: [{ pid, start_ms }], tree, ask })` → `[{ pid, ok, code?, error?, left? }]`, one per PID. `ask: true` first
  posts `WM_CLOSE` to the main windows of the targets (`core/win_close.rs`; not to Explorer's desktop process, console windows, the
  shared frame of Store apps or a hung program, which are ended as before) and waits up to 5 s: a program that is still open, with its
  helper processes (same exe or descendants) in the list, is left alone and comes back as `open`. The rest, and everything when `ask`
  is false, gets an immediate `TerminateProcess` with SeDebugPrivilege. All targets are opened and checked first, then ended parents first without waiting in
  between, then waited for together (3 s in all), so a child that exits with its parent counts as ended. `tree` adds every
  descendant, re-reading the process list up to 3 times for children started meanwhile; `left: [{ pid, code, error }]` = descendants
  still running. `code` ∈ `gone` (already exited, or the PID is another process now), `own` (this app's exe or its WebView2: kept,
  and a tree stops there), `critical`, `service` (a svchost.exe hosting a service of the `CRITICAL` list, named in `error`; or the
  service list could not be read), `open` (asked to close, still open, not ended), `running` (3 s passed), `""` (anything else). `error` is translated. `killOutcome` reads the list.
- `proc_lookup({ targets })` → `[{ target, pid, name, exe, desc, mem, children, started, blocked? }]`: re-checks a `ket_thuc`
  proposal (target = PID or image name = every process with that name, most memory first). One own sample, read-only. `blocked` for
  critical system processes, svchost.exe and the app itself with its WebView2. Targets after the 50th come back blocked. `started` = when the process started (ms, 0 = unknown): Windows
  reuses PIDs, so the UI refuses a PID whose process started after the assistant wrote the proposal.
- `proc_restart({ target: { pid, start_ms }, ask })` → `{ ok, pid?, exited?, code?, error? }` (`code` as above; every svchost.exe is `service`). Creates
  the replacement suspended with the original's image, command line, working folder and environment (read from its process
  parameters, 32-bit included), then ends the original (`ask` as above; still open after 5 s = `open`, nothing ended), waits up to 30 s for it to exit and lets the replacement run. If the folder or
  environment cannot be read, or the folder is gone, nothing is ended. A replacement that exits within 1.2 s with a non-zero code is an
  error naming the code; with code 0 it is `exited: true` (its PID is already gone). A non-elevated original is relaunched
  non-elevated (via the shell). Not kept: the old console window and redirected input/output (a console program gets a new window).
  Explorer gets a fresh environment from the registry. The environment may hold secrets: it is never logged, returned or shown to the AI.
- `proc_open_location({ path })` → null (Explorer with the file selected).
- `proc_properties({ path })` → null (Windows file Properties dialog).
- `proc_set_priority({ target: { pid, start_ms }, level })`, level ∈ `idle|below|normal|above|high|realtime` → `{ ok, error? }`.
- `get_icons({ paths })` → `{ "<path>": "data:image/png;base64,..." | null }`. 32×32 PNG; cached in backend.

## AI chat (3 providers: Anthropic, OpenAI, Custom OpenAI-compatible) — v3

Provider ids: `"anthropic"` (Anthropic Messages API, base `https://api.anthropic.com/v1`), `"openai"` (OpenAI Chat Completions,
base `https://api.openai.com/v1`), `"custom"` (any OpenAI-compatible Chat Completions endpoint; base URL required, key optional —
e.g. LM Studio `http://localhost:1234/v1`, Ollama `http://localhost:11434/v1`, OpenRouter, a proxy...).
Each provider keeps its own settings; only one is active.

### Commands
- `ai_get_config()` →
```json
{ "provider": "anthropic", "include_context": false, "tools": true, "command_lines": true, "keep_chats": true,
  "providers": {
    "anthropic": { "model": "claude-opus-5-5", "effort": "medium", "base_url": "", "default_base_url": "https://api.anthropic.com/v1", "has_key": true },
    "openai":    { "model": "", "effort": "", "base_url": "", "default_base_url": "https://api.openai.com/v1", "has_key": false },
    "custom":    { "model": "", "effort": "", "base_url": "http://localhost:1234/v1", "default_base_url": "", "has_key": false } } }
```
  `model` may be `""` (OpenAI/custom start empty — the user picks one from `ai_list_models`). `base_url` `""` = use the default.
  `effort` is only meaningful for Anthropic (`low|medium|high|xhigh|max`); `""` for others.
- `mask_secrets({ text })` → the text with passwords / tokens replaced (same rules as the agent tools). The UI calls it before it puts a
  command line into a question for the assistant.
- `ai_set_config({ provider?, include_context?, tools?, command_lines?, keep_chats?, target?, model?, effort?, base_url?, api_key?, keep_key? })` → same shape as get.
  `tools` (default true) lets the assistant call the read-only agent tools (see "Agent tools").
  `command_lines` (default true, stored as `no_command_lines`; an unreadable `ai.json` counts as off) decides whether the tools of the
  assistant and of the MCP server, and the "Ask AI" questions about one process or item, contain (masked) command lines. Off = only the
  path of the exe.
  `keep_chats` (default true, stored as `no_keep_chats` in `ai.json`; an unreadable `ai.json` counts as off, and `ai_get_config`
  then reports `keep_chats: false`) keeps conversations when the app closes (see "Saved conversations"). `keep_chats: false` also
  deletes every saved conversation; the open one keeps working in RAM until the app closes. If a file can't be deleted, the call
  rejects (the setting is already off); the UI then says so under the Settings row with a Retry that sends `keep_chats: false` again.
  `provider` switches the active provider. `target` (a provider id) selects which provider's settings `model/effort/base_url/api_key`
  apply to (default: the active provider). A `base_url` with another scheme, host or port deletes the saved key unless the same call has
  a new `api_key` or `keep_key: true` (the user agreed in the UI). `http://` is accepted only for this PC and the local network. The key
  in the environment variable is used only with the provider's default address. `api_key: ""` deletes that provider's key. Keys are DPAPI-encrypted per provider in
  `%LOCALAPPDATA%\fomeg-windows-app\ai.json` (the old single-key format is migrated to the anthropic entry).
  Invalid input (bad URL, unknown provider/effort) rejects with a translated error.
- `ai_list_models({ provider })` → `["model-a", "model-b", ...]` sorted; uses that provider's saved base URL + key
  (`GET {base}/models`). Also used as "Kiểm tra kết nối": rejects with a translated error (401 → key sai, connection refused → ...).
- `ai_send({ chat_id, text, disk?, ports?, cleanup?, replaces? })` → `null` immediately; the reply streams as `ai` events. Uses the ACTIVE provider at send time.
  `replaces` ("Thử lại"): the text of the last question, when it got no finished answer (stopped, failed, refused). The backend forgets that turn
  first; when it does not remember one with this text, nothing is forgotten.
  `disk: { focus: path | null }` attaches a `<disk_scan>` summary of the current disk scan (see "Disk usage → AI") to this
  user turn, independent of `include_context`; omit / `null` = none. The UI sends it only from the Disk page or "Hỏi trợ lý AI
  về thư mục này", and not again in the same chat unless the scan changed, a new folder is asked about, or items were deleted.
  `ports: true` attaches a `<ports>` block (see "Ports → AI"): the backend re-reads the port tables itself, so the UI never
  sends free text. The UI sends it from the Ports page: always for "Hỏi AI về các cổng", otherwise at most once per 60 s.
  Rejects if no model is chosen ("Chưa chọn model cho <provider>.") or the provider needs a key and has none.
  A chat may switch provider between turns: history is kept provider-neutral (text). A turn's look-up messages, Claude's raw content
  blocks (thinking) and the reasoning fields of an OpenAI-compatible server go back only to the server that produced them (same provider
  and same base URL).
- `ai_cancel({ chat_id })`, `ai_reset({ chat_id })` → null. `ai_reset` only forgets the chat in memory; a saved copy stays in the saved list.
All AI command args are snake_case exactly as written.

### Event `ai`
```json
{ "chat_id": "c1", "kind": "delta", "text": "..." }
{ "chat_id": "c1", "kind": "thinking" }                 // Anthropic thinking block, or OpenAI-compatible reasoning_content
{ "chat_id": "c1", "kind": "retry" }                    // temporary server error before any text of this round: waiting, then sent again
{ "chat_id": "c1", "kind": "done", "stop_reason": "end_turn",
  "usage": { "input_tokens": 1200, "output_tokens": 300, "cache_read_input_tokens": 9400, "cache_creation_input_tokens": 2100 } }
{ "chat_id": "c1", "kind": "error", "message": "..." }
{ "chat_id": "c1", "kind": "tool", "id": "toolu_1", "name": "process_tree", "label": "cây tiến trình",
  "args": { "pid": 42 }, "phase": "start" | "done", "ok": true, "chars": 1830 }   // a read-only tool call of this turn
```
A turn with tools may stream text, then `tool` events, then more text (a `"\n\n"` delta separates rounds). `usage` sums all rounds;
it is `null` when the server sent no token counts. The two `cache_*` counts come only from Claude, whose `input_tokens` leaves them out; the UI
shows the sum and how much of it was read from the cache. `done` and `error` carry `save_error: "<reason>"` only when the finished turn could not be
written to the saved conversation (full drive, blocked folder); the turn itself is fine. `done` carries `notes: [code]` only when there is
something to say about the answer (an unknown code shows nothing): `no_lookups` = the server rejected requests with tools, so this answer was
finished without (further) look-ups; `short_context` = the token count of a Custom server says that it read only part of what was sent (its
context length is too small). `stop_reason` is the server's own code or `cancelled`. The UI says why an answer ended for `cancelled`,
`max_tokens` / `length` (with "Viết tiếp"), `model_context_window_exceeded` and `content_filter`; any other code shows nothing.
The state shown for `retry` ends with the next event of the
chat, whatever it is. A turn may finish without any text: the UI says that there is no answer. A refusal is an `error` whose text ends with the
server's explanation, when it gave one.

### Saved conversations (`core/ai/store.rs`)
Files: `%LOCALAPPDATA%\fomeg-windows-app\chats\<chat_id>.chat`, one per conversation = `FWCHAT1\n` + a DPAPI (current user) blob of
JSON `{ v: 1, id, title, updated_ms, dropped, turns: [HistoryTurn] }`. At most 20 conversations (on save, the oldest by `updated_ms`
are deleted), ≤ ~512 KiB of JSON each (a single turn is never cut); files over 8 MiB are never read and never written. `chat_id` must match
`^c[0-9a-z]{6,40}$` (the UI's `newChatId()`); other ids are never written and are rejected by the commands below. The `chats` folder
must be a real folder (a junction / symlink there is an error: the elevated app writes and deletes in a user-writable place) and is
held open without delete sharing during each operation; `.chat` files are opened without following links and must be plain files,
and only our own file names (`<valid id>.chat`, `.chat.bad`, `.chat.<pid>.<n>.tmp`) are ever deleted.
The backend writes the file after every completed turn (a `done` turn, or a refusal), on the `ai_send` background thread, BEFORE
the terminal `ai` event, atomically (temp file + rename). Cancelled or failed turns are never saved. While the app runs, the chat still
remembers a cancelled turn, and one that failed because of the connection or the server (no reply, 408, 409, 429, 5xx): the question without
its page blocks and the text shown so far, with a note for the model where the answer ended. A turn that failed for another reason (400, 401…)
is forgotten, since its content would be rejected again. The saved copy contains NO
`thinking` / `redacted_thinking` blocks (Anthropic binds them to the exact model and conversation) and no reasoning or signature fields of
OpenAI-compatible servers. Tool exchanges, `<system_snapshot>` /
page blocks and Anthropic raw blocks are kept only for the last 4 turns; older turns replay as plain question + full answer text.
While the JSON is over the cap the oldest turns are dropped (`dropped` counts them). The running session's in-memory history is never trimmed.
After a chat saved before this run of the app is loaded from disk, the next completed turn's user message carries one `<resumed_chat>`
block (model-facing, Vietnamese) saying the chat was reopened after a restart, how long ago the last turn was, and that machine data
in earlier turns may be stale. Reopening a chat this run already saved (switching back to it) adds no note.

- `ai_chats_list()` → `{ chats: [{ id, title, updated_ms, turns }], locked }`, newest first; empty when `keep_chats` is off. `title` = the
  first question (≤ 80 chars). Damaged files (cut off, changed, wrong JSON, too big) are renamed `<id>.chat.bad` (removed after 30 days),
  logged and left out. A file that Windows can't decrypt although its data is fine (DPAPI error other than invalid data / parameter: the
  account's key is missing, e.g. right after a password reset, or another account saved it) is left alone, logged once and counted in
  `locked`. Files saved by a newer app version (`v` > 1) are left alone and out.
- `ai_chat_open({ chat_id })` → `null` (not in memory and not saved / gone / option off) or `{ id, title, dropped, msgs: [Msg] }`.
  If the chat is still in memory (e.g. after a webview reload), memory wins. Otherwise the saved turns are loaded into the backend under
  `chat_id`, so the next `ai_send` with that id continues the conversation. `Msg` = `{ role: "user", text, disk, ports, cleanup }` |
  `{ role: "assistant", text, stop, usage, tools: [{ id, name, label, args, done: true, ok, chars }], at, notes? }` (tool ids unique per
  message; `at` = when the reply was finished, ms, 0 = unknown; `text` may be empty) |
  `{ role: "error", text }` (a refused turn; from memory also a failed one; `stop: "cancelled"` = stopped). Rejects: bad id (`ai.err.chat_id`), a turn of that chat is running (`ai.err.busy`),
  unreadable file (`ai.err.chat_unreadable`; the file is set aside), no key to decrypt it (`ai.err.chat_locked`; the file stays), I/O error
  (`ai.err.chat_read`).
- `ai_chat_save({ chat_id })` → bool: saves the chat's in-memory history now (the UI calls it when the option is turned on).
  `false` = nothing to save, a turn is running (it saves itself when done), or the option is off.
- `ai_chat_delete({ chat_id })` → null: cancels a running turn, deletes the file (+ `.bad`), then forgets the chat in memory. When the file
  can't be deleted it rejects and an idle chat stays in memory, so the next turn continues it instead of overwriting the file.
- `ai_chats_clear()` → number of conversations deleted: the same for every saved conversation.
All args are snake_case. Every command reads or writes the disk and runs on a background thread.

## Agent tools (read-only) — `core/agent_tools.rs`, `core/mcp.rs`
Shared by the in-app assistant (tool-use loop in `ai_send`) and `fomeg-windows-app-mcp.exe` (MCP over stdio). Names: `system_overview`,
`hardware`, `metrics_history` (app only, `minutes` 1–360, limited to what the app keeps), `list_processes`, `process_report`, `process_tree`, `startup_items`, `services`,
`service_details`, `recent_changes` (the change history above with names and the state now), `ports`, `drives`, `disk_usage` (current Disk scan, app only), `largest_files` (from the current Disk scan, app only; optionally inside `path`), `scan_folder` (measures one folder now, ≤ 12 s, tree `depth` 1–3, and its 10 largest files), `folder_files`,
`cleanup_report`, `installed_apps`, `app_folders` (folders of one app, measured, shared ones marked), `leftovers`, `environment_variables`, `app_info`.
Results are plain text ≤ 6000 chars (`environment_variables` is sent in full, `UNCAPPED`). No tool writes, deletes, stops, ends or starts anything.
`app_info` also reports the performance history length and whether the app starts with Windows (its entry in the Run key); `startup_items` marks that entry (`autostart::is_own`).
- `mcp_info()` → `{ path, exists, embedded, live }`. `live` = the pipe that serves the app's live data is open (see below); when false the page says so. Release builds embed `fomeg-windows-app-mcp.exe` and extract it to
  `%LOCALAPPDATA%\fomeg-windows-app\fomeg-windows-app-mcp.exe` on launch (`embedded: true`); dev builds look next to the app's exe.
  The Settings page shows `claude mcp add fomeg-windows-app -- "<path>"` and a JSON `mcpServers` entry. `embedded` without `exists` = the
  extracted file is gone (antivirus): the page says so and offers `mcp_install`.
- `mcp_install()` → same shape as `mcp_info`: extracts the embedded exe again; rejects with the reason. Only on the user's click.
- Live app data for MCP (`core/agent_pipe.rs`): while the app runs it serves `\\.\pipe\fomeg-agent-<session>` (DACL =
  current user + SYSTEM, Medium label, remote clients rejected, ≤ 16 clients; debug builds add `-dev` to the name). One JSON per line, at
  most 64 KiB (a longer one gets one error and the connection is closed):
  `{"op":"call","name","args"}` → `{"ok","text"}`, `{"op":"ping"}` → app info. Only Toolbox tools run there, except
  `scan_folder` and `folder_files` (`agent_pipe::LOCAL_ONLY`): the app may be elevated, so those read the disk with the agent's own rights.
  `fomeg-windows-app-mcp` forwards every other tool call through it when the pipe's server process is `fomeg-windows-app.exe`, else runs locally
  (retries the pipe every 5 s).
`stop_reason` for OpenAI-compatible providers is their `finish_reason` (`stop`, `length`, ...); `usage` may be null.

## Disk usage (trang Ổ cứng) — `core/du.rs`, `core/shell.rs`

One scan at a time. `du_start` opens the new root first and only then replaces the scan on screen, so a mistyped path or a dead
network drive keeps the current result. The full folder tree lives in Rust; the UI asks only
for the children of folders it shows, so a whole drive (≈600k folders) costs ~45 MB in Rust and almost nothing in JS.
Files are NOT kept in the tree: `du_files` lists one folder's files on demand (the "[N tệp]" row). The only exception is a
fixed-size list of the largest files (`du_biggest`).

| Command | Args | Returns |
|---|---|---|
| `du_drives` | – | `[{ root:"C:\\", letter:"C:", label, fs, kind: fixed\|removable\|network\|cdrom\|ram, total, free, ready, remote? }]` (network drives are detected locally and never queried, so they are `ready: false` with sizes 0; `remote` = their `\\server\share`; mapped drives this session doesn't have, e.g. in the elevated app, come from `HKCU\Network`; every drive answers within 1.5 s) |
| `du_start` | `root` (drive root or folder; `Z:\…` of a mapped drive this session doesn't have is read through its `\\server\share`) | `Progress` (below); `null` if a newer `du_start` or `du_close` came while the root was being opened (a network drive can take half a minute); error text if the path can't be opened |
| `du_progress` | – | current `Progress` or `null` (used to restore the page) |
| `du_children` | `scan, ids[], sort: size\|alloc\|files\|dirs\|name\|mtime, desc, limit` | `[{ node: Node, path, children: Node[] (top-k by sort), more }]`; `null` if `scan` is no longer the current scan |
| `du_files` | `path, limit` | `{ total, items: [{ name, size, alloc, mtime, online? }] }` largest first; `online` = full size of a file that is only in the cloud (`size` = what it takes on this PC) |
| `du_biggest` | `scan` | `{ files: [{ path, name, dir, size, alloc, mtime, locked? }], over? }`: at most 200 files that take the most space on disk in what was scanned so far, ranked by `alloc` (online-only and sparse files count for what they really take); `dir` = node of the folder; `locked: true` = kept by Windows or in a place the app never deletes from (pagefile.sys, hiberfil.sys, `C:\Windows`…), so the page offers no delete; `null` if `scan` is no longer the current scan. A deleted file, or files in a deleted or re-measured folder, leave the list by themselves. `over` = the list is shorter because only files taking more than this many bytes are known (a folder read from the MFT, or many deletions) |
| `du_cancel` | – | stops the scan (what was measured stays usable) or, when the scan is over, the re-measure that is running |
| `du_close` | – | stops and frees the tree, and drops a `du_start` that is still opening its root |
| `du_delete` | `paths[], permanent` | `{ done, error?, inexact: string[] }`. `done` = nothing was aborted. `error` = Windows' message (the deletion may be partial), or the translated `du.err.cancelled` when the operation was cancelled / skipped (a Windows dialog answered No / Skip / Cancel, e.g. "too big for the Recycle Bin, delete permanently?", or a silent abort) and a path is still there. `inexact` = paths whose numbers in the tree may still be off (see "Tree sync" below). Refuses every path `du::delete_blocked` blocks (see "Delete guard" below). Each path is logged. Items sent to the Recycle Bin still take space, so the drive's `$Recycle.Bin` is re-measured in the background (see "Background refresh") |
| `du_exists` | `path` | bool (after a native-menu command). `false` only when the item is certainly gone; a path that can't be read counts as existing |
| `du_open` | `path, is_dir` | folder → opens it in Explorer; file → Explorer with the file selected |
| `du_menu` | `path, is_dir, shift` | error while the app is elevated (menu commands run with the app's rights and any program can add one), and the page opens its own menu. Otherwise the native Explorer context menu at the cursor (plus app items "Quét thư mục này", "Đo lại thư mục này" (not on the scan's root), "Hỏi trợ lý AI về thư mục này", "Sao chép đường dẫn"; "Rename" removed, also "Delete" / "Cut" on paths `delete_blocked` blocks). Error for names Windows would take for another item (`du::odd_name`). `{kind:"none"}` \| `{kind:"app", id:"scan"\|"measure"\|"ask_ai"\|"copy_path"}` \| `{kind:"shell", verb}` |
| `du_lookup` | `paths[]` (≤ 200), `exact?` (true = paths from the scan tree, kept letter for letter; default = text written by the AI, trimmed and unquoted) | `[{ path (normalized), exists, is_dir, size, files, blocked?, warn?, cloud? }]`; `cloud: true` = inside a synced cloud folder, so deleting it also deletes the online copy (the Disk page says so in its question); a network path (`\\server\share`) outside the current scan is `blocked` without being touched; folder `size`/`files` come from the current scan (`null` if outside it); `blocked` = translated reason it can't be deleted (not absolute, missing, `delete_blocked`); `warn` = deletable but worth a look (a program's own folder, a personal folder, a cloud folder): the review popup shows it and does not pre-tick the row |
| `du_delete_paths` | `paths[], permanent` | `[{ path, ok, error?, inexact? }]`. One `SHFileOperation` for the batch, retried per item only when the batch FAILED. After a cancel / skip (batch or retry), nothing more is retried and items still there get `du.err.cancelled`, so the user is not asked again for each folder. Refuses relative paths and those `delete_blocked` blocks. Every attempted item is logged (`[Xoá] vĩnh viễn\|vào Thùng rác <path>: xong\|<error>`). The current scan tree is synced (see "Tree sync") |
| `du_sync_paths` | `paths[]` (first 20 used), `budget_s?` (1–600, default 8) | `{ inexact: string[] }`. Called after an operation outside the app that changed the disk (Windows context menu delete / cut / paste), and by "Đo lại thư mục này" with a longer budget (`du_cancel` stops it). Applies the same tree-sync rules as `du_delete` (no sizes taken beforehand, so the item kind is read from the disk, or from the tree if it is gone). Does not rescan the drive |
| `du_pick_folder` | – | folder path from the Windows folder picker, or `null` (cancelled, or a picker is already open). It has its own thread, so events keep coming while it is open. Pages call `folderPick.pick()` instead, which uses this only in a window with normal rights: the Windows picker loads Explorer extensions of other programs into the app |
| `fs_dirs` | `path` (absolute; `.` and `..` are resolved) | `{ path, parent: string\|null, dirs: string[] }`: names of the folders directly in it, without hidden, system and linked ones; error `du.err.open_folder` when it can't be read. Data of the app's own picker (`FolderPicker.svelte`), used in the elevated window |

**Names and paths.** Paths that come from the scan tree are used letter for letter (`du::exact_abs`: `D:\a ` and `D:\a` are two folders);
typed, AI-written and registry paths go through `du::normalize_abs` (trimmed, unquoted). The app shows items whose name ends in a dot or a
space, is a device name (CON, NUL…) or can't be decoded, but never deletes them or opens their Windows menu (`du::odd_name`): Windows
would act on another item.

**Delete guard (`du::delete_blocked`).** One check for every delete command and for the native menu. It judges the normalized spelling (`/`, `.`, `..`,
trailing dots, `\\?\`) and the real name on disk (8.3 names, links in a parent folder); a link itself may be deleted. Blocked: drive roots and boot
files, share roots and admin shares (`X$`), names with `*` / `?`, everything inside Windows except `Temp`, `SoftwareDistribution\Download`, the Delivery
Optimization cache, `Minidump`, `LiveKernelReports`, `Logs` and `MEMORY.DMP`; the containers Program Files, Common Files, ProgramData,
ProgramData\Microsoft, Users, every profile and its AppData / Documents / Desktop… folders themselves (their contents stay deletable); WindowsApps
and Package Cache with their contents; the OneDrive folder itself (`OneDrive*` environment variables); every `du::odd_name`; a path with a
NUL character. The same rules hold for profiles that were moved to another folder or drive (`ProfileList`) and for the Windows, Program Files,
ProgramData and Users folders of another Windows installation on any drive. Everything
inside a synced folder (`du::cloud_roots`: OneDrive, Dropbox, iCloud…) is deletable with a warning. A path on the system drive whose real
name can't be read is blocked.

**Deleting (`core/shell.rs::delete`).** `SHFileOperationW` with `FOF_NOCONFIRMATION` (+ `FOF_ALLOWUNDO | FOF_WANTNUKEWARNING` when not
`permanent`), with Windows' own progress and error dialogs (no owner window). Result: 0 = done unless `fAnyOperationsAborted`;
`DE_OPCANCELLED` (0x75) / `ERROR_CANCELLED` (0x4C7) = aborted, which is not an error; other codes = a translated error. With the
Recycle Bin, Windows itself asks before permanently deleting an item that is too big for the bin or is on a drive without one.
Yes deletes it permanently; No / Cancel keeps it. Junctions / symlinks inside a deleted folder are removed as links, never followed.
In an elevated app the parent folders are held open until Windows is done, and a path that goes through a link or a mapped drive is
refused with `shell.err.admin_link`. A permanent delete confirmed in the Windows dialog remembers which item each path was when the question
was drawn (`shell::see`: volume and file id); a path that now leads to another item is refused with `shell.err.replaced`.

**Tree sync after delete (`du_delete`, `du_delete_paths`, `du_sync_paths`).** The backend updates the current scan tree itself, right after
Windows finishes, so the UI only refreshes its view and never rescans. `du_delete` and `du_delete_paths` take each item's size
before deleting it and then:
- a folder that is gone is removed from the tree and its totals are subtracted from every ancestor (`forget`);
- a folder that still exists (e.g. files in use) is re-measured on its own branch, in place (`sync_dir`, 8 s budget);
- a file that is gone makes the backend re-list its parent's direct files (`resync_files`); a file that is still there is unchanged.
  In a whole-drive scan, a deleted file that had other names (hard links) changes nothing: its space is still in use.

This also runs when Windows reports an error, because a partial delete still changed the disk. `inexact` (per path;
`inexact: true` on the `du_delete_paths` row) flags a path whose numbers may still be off:
- `Stale`: the re-measure ran out of its time budget or was cancelled, the folder could not be read, or a part that the old tree could read could not be read now. The old numbers are kept, and the UI shows them as possibly out of date;
- `Busy`: the running scan has not finished that folder yet, so its numbers are not updated by this call (the scan counts the current state itself).

Those paths are not re-measured again in this call. Application sizes and leftover caches that mention a changed path are dropped at the same time.

**Background refresh (`du_refresh`).** `cleanup_apply` (every cleaned folder inside the open scan, and `$Recycle.Bin` when the bin was
emptied) and every delete that goes to the Recycle Bin (`$Recycle.Bin` of the item's drive) answer first; the branches are then re-measured
on a background thread, largest first, 8 s each and 20 s in total. Results arrive as `du` events with `changed`; `inexact` is not reported.

A whole-drive scan reads the disk directly, where a deletion of the last seconds may not be written yet. Items the app deleted or cleaned
from 15 s before the scan started are therefore checked again when the tree is ready (`Scan::settle`, ≤ 3 s).

**Stopped scans.** Folders that were not finished keep `done: false` for good; the page marks them "chưa đo hết" instead of a spinner, and
"Đo lại thư mục này" measures one of them completely. Deleting inside a stopped scan syncs the tree like in a finished one.

`Progress`: `{ scan, root, files, dirs, bytes, errors, elapsed_ms, done, cancelled, fraction? }` (`fraction` 0..1 only while the MFT is read – a whole NTFS drive, or a big folder of one – the UI shows a progress bar; absent for listing scans and when done; for a folder the counts stay 0 until it is done), emitted as event `du` every 250 ms
while scanning and once at the end. After a background refresh the same event also carries `changed: string[]`, the paths whose numbers and
file lists may differ now; the page reloads them.

`Node`: `{ id, name, size, alloc, files, dirs, own_files, own_size, own_alloc, mtime (ms), done, denied?, link?, cloud?, online?, shared_files?, shared_size?, kids }`.
Totals are recursive and grow while the scan runs; `done` = this folder and everything below it is final. `own_*` = files
directly in the folder. `link` = junction/symlink (not followed, counted as 0). `denied` = couldn't be listed.
`cloud` = the top of a synced cloud folder (measured like any folder). `online` = a folder whose content isn't on this PC: it is not opened,
because listing it would download it. Files that are only online count with the space they take on this PC, in `size` too.
`shared_files` / `shared_size` = files in this folder that were counted in another folder (hard links; whole-drive scans only); they are not
part of `own_*` or of any total.

### Disk usage → AI

`Scan::ai_summary(focus)` builds the `<disk_scan>` text (≤ 4000 chars, ~6 ms on a 600k-folder C:): one header line
(root, state, totals, drive free space, unreadable folders), the 15 largest folders (expanding the largest node first,
≥ 1 % of the root), up to 15 "likely junk/cache" folders ≥ 100 MB matched by path-suffix rules (`JUNK` in `du.rs`;
installed programs, global npm packages, WinSxS/System32 and app `resources` are excluded), and, with `focus`, that
folder's 12 largest subfolders and 8 largest files. Sizes are compact (`9.1G`), dates `YYYY-MM`.

The model proposes deletions as a fenced `xoa` block, one `full path | short reason` per line (see "AI action proposals").
The review popup checks each path with `du_lookup`, offers "Xoá vĩnh viễn" (default: Recycle Bin), then calls `du_delete_paths`.

## Ports (trang Cổng) — `core/ports.rs`

| Command | Args | Returns |
|---|---|---|
| `ports_list` | `udp` | `{ uses: [PortUse], took_ms, pending }`. Listening TCP ports (+ bound UDP if `udp`), one row per (proto, port, pid), sorted by port. ~2 ms (IP Helper `GetExtendedTcpTable`/`GetExtendedUdpTable`, LISTENER + CONNECTIONS tables). `pending` = some PIDs have no CPU figure yet (the monitor was just woken; ask again in ~0.4 s) |
| `port_probe` | `port` | `"free" \| "reserved" \| "held"`. For a port nobody listens on: binds a TCP socket on 127.0.0.1 once (no listen, no SO_REUSEADDR) and closes it. `reserved` = access denied (a range kept by Windows for Hyper-V / WSL / Docker), `held` = bound by a program that isn't listening. Any other result counts as free. The page asks 350 ms after typing stops |
| `open_port` | `port` | opens `http://localhost:<port>` in the default browser via explorer.exe (not elevated); the URL is built from the number only |
| `open_tool` | `name: services\|tasks\|startup_folder\|storage` | `storage` = the Storage page of Windows Settings (`ms-settings:storagesense`, link on the Cleanup page), opened by the user's own Explorer when the app is elevated. The others: opens `<System32>\mmc.exe "<System32>\services.msc"` / `taskschd.msc`, or the user's Startup folder (`FOLDERID_Startup`) through `<Windows>\explorer.exe`; never ShellExecute (the elevated app must not run the account's own `.msc` / folder association from `HKCU\Software\Classes`); other names are rejected |

`PortUse`: `{ proto: "tcp"|"udp", port, addrs: ["0.0.0.0", "::"], pid, conns (established TCP), reach: "local"|"network"|"all", name, exe, start_ms (0 = unknown), block: ""|"system"|"critical"|"svchost"|"own"|"gone"|"unknown" (why it can't be ended), holders?, cpu, mem (bytes) }`.
`gone` = Windows still lists the port under a program that has exited: a child process inherited it. `holders: [{ pid, name, start_ms, block }]` are its children that still run; the page shows their names and ends them only after the user confirms.
`name/exe/cpu/mem` come from the monitor's last sample: `ports_list` stores the PIDs (with a timestamp) and the monitor copies
just those PIDs' info each tick while the page asked within the last 6 s, so the Ports page needs no `set_watch`. PIDs the monitor
doesn't have yet, or a sample older than 6 s (the PID may belong to another program by now), are looked up at once (`procs::lookup`,
one snapshot), so names are there on the first call. `freePorts`
(`src/lib/procEnd.js`, also used by the assistant's popup) reads the ports again, ends with `proc_kill` only the programs that still
hold them, then reads again for up to ~1 s: the port being free is the success, whoever ended it. The UI polls every 2 s only while the page is open, the window is visible and updates aren't paused; opening the page, Refresh and the read after an action work while paused. "Free" is said only after a successful read.
The well-known port catalog (Vite 5173, PostgreSQL 5432…) and the "why not end this" rules (System/PID 4, svchost,
lsass/wininit/services/csrss/smss; WSL/Docker relays warn) live in `src/lib/ports.js`.

### Ports → AI

`ports::ai_summary` builds the `<ports>` block (≤ 3500 chars; ~2.5k chars for ~95 ports): one header line with counts, then
one compact line per port (`3000 tcp all node.exe(18820) 0kn 96MB`), ports open to all networks first. The model proposes
closing ports with a fenced `dong_cong` block, one `port | short reason` per line; the review popup re-reads `ports_list`,
blocks Windows-owned / free ports, and frees the chosen ports with `freePorts`.

## AI action proposals (shared)

Model replies may contain fenced blocks whose language is a registered action (`src/lib/aiActions.js`). Each line is `target | short reason`:

| Kind | Does | Target |
| --- | --- | --- |
| `xoa` | delete a file or folder | full path |
| `dong_cong` | end the programs holding a port | port number |
| `don_dep` | clean items of the Cleanup page | item id from `<cleanup>` (`user_temp`, `cache:discord`) |
| `tat_khoi_dong` | switch a startup entry off | its name or id |
| `dich_vu` | change a service | `name: thu_cong / tat_han / tu_dong / tu_dong_tre / dung / chay` |
| `ket_thuc` | end processes | `name.exe` (all of that name) or `PID name.exe` |
| `bien_moi_truong` | edit an environment variable | `user / system NAME += entry`, `-= entry`, `= value`, `xoa` |

 `markdown.js` renders a card
(max 4 lines + "Xem lại…" button with `data-act` = kind, `data-idx` = action-block index in the message); `parseActionBlocks`
reads the raw text. Clicking sets `ai.review = { kind, items }` and `ActionReview.svelte` opens: it loads/validates the items
with that kind's handler in `src/lib/reviewKinds.js` (`load`, `options`, `confirmLabel`, `summary`, `run`, `after`).
Options are `{ id, label, warn?, init?(), danger?, when?(review, rows) }`. `init` gives the first value (e.g. `go_cai`'s
"Xoá vĩnh viễn" starts from the user's setting). `danger` draws the label red while ticked (irreversible choices). `when` hides
an option that does not apply to these rows (checked once loading is done). A hidden option always counts as off: the handler's
`title` / `hint` / `view` / `summary` / `confirmLabel` / `run` / `after` only see the values of the options shown. `title` / `hint`
may be functions of `(review, opts)`, so the text follows the ticked options. The popup shows
per-item checkboxes (pre-checked unless blocked, or marked `warn`: worth a look, e.g. a "Cân nhắc" cleanup item or a value that would be overwritten), "Chọn tất cả", the kind's extra options, then runs only the checked ones
and marks each row done / failed. The model never acts by itself. The backend checks each target again as far as its command does (deletes: the
delete guard; startup entries and services: `AppState::known` and `CRITICAL`; processes: PID + start time; cleanup: ids of the latest scan).
To add a kind: register it in `aiActions.js` (title, button, parse), add a handler in `reviewKinds.js`, and teach the
block in `SYSTEM` (`core/ai.rs`).

## Env (trang Biến môi trường) — `core/env_vars.rs`

| Command | Args | Returns |
| --- | --- | --- |
| `env_list` | – | `{ vars: [Var], can_system: bool, took_ms, history: [Change], errors: { user, system, history } }` (history oldest first). `errors.*` = translated text when that scope or the undo history could not be read, else `null`; the rest is still returned |
| `env_check` | `entries: string[]` (typed, not saved yet; no `;` inside) | `[Entry]` in the same order, `dup` / `other` not filled in |
| `env_set` | `scope: "user"\|"system"`, `name`, `value: string \| null` (null = delete), `base: string \| null` (the raw value the page shows, null = no such variable) | `Outcome` |
| `env_restore` | `id`, `old: string \| null` (the value the page shows for that change, null = delete the variable) | `Outcome` – puts back `old` of change `id` (recorded with `undo_of`), only while the variable still has that change’s `new`; an error when the stored `old` is not the one shown |
| `env_history_clear` | – | deletes the undo history |

`Var = { name, scope, value (raw, %VAR% unexpanded), expand (REG_EXPAND_SZ), expanded, list, entries: [Entry], secret, protected, issues }`,
`Entry = { raw, expanded, exists: bool | null (null = not known, see note), note: null | "net" (network drive or path, never touched) | "drive" (drive not connected or not ready) | "literal" (%NAME% in a REG_SZ variable: Windows keeps the text), dup, other (user entry already in the system variable) }`,
`Change = { id, at (ms), scope, name, old: Val | null, new: Val | null, undo_of? }`, `Val = { value, expand }`.
`Outcome = { change: Change | null, conflict: { current: Val | null } | null }`; both null = nothing changed. **`conflict` = nothing was written**
because the value in the registry is no longer `base` (an installer added a Path entry while the page was open). The page then reloads and
applies the unsaved edits to the new list (`rebase` in `env.svelte.js`); the user presses Save again. Undo of a system variable, or of an older change, shows what
will change and asks first; for lists it takes back only that change. The undo step is stored before the registry is written; if it can't be stored, or the current
value can't be read, nothing is written. The log gets scope + name, never the value.
Errors (translated): bad scope / name, protected name deleted or saved empty, value > 32 766 chars, empty Path, missing history id, no admin
for `system`. After every write the backend broadcasts `WM_SETTINGCHANGE "Environment"`. AI: tool `environment_variables`
(`name` filter, full output; values shown only for names and shapes known to be harmless, secrets by name or shape masked) and the `bien_moi_truong` action block.

## Apps (trang Ứng dụng) — `core/apps.rs`

```
apps_list({ force? }) -> { apps: [App], took_ms, store_error: string|null, usage_full /* BAM / Prefetch readable */,
                           usage_since /* ms: oldest Prefetch entry, 0 = unknown; "not seen" is only true back to here */ }
App = { id, kind: 'win32'|'store', name, publisher, version, installed /* ms, 0 = ? */, est_bytes,
        location /* cleaned: '\', no '.' or '..'; '' = not declared and not guessed */, location_guessed,
        location_gone /* declared folder no longer exists: show that, not est_bytes */, icon /* exe/ico/png path for get_icons */,
        last_used /* ms, 0 = not seen */, launches, usage_known /* false = no program to look up: last_used 0 means UNKNOWN, not unused */,
        scope: 'machine'|'user', arch: '64-bit'|'32-bit'|'',
        can_uninstall, broken /* 'gone' = the uninstall program no longer exists, 'setup' = the cached vendor setup needed to
        uninstall was deleted (redistributables), '' = fine or not certain; never set for Windows Installer apps */, can_modify, msi, system, key /* registry key or package full name */, command, url }
id = 'w|m64|<key>' | 'w|m32|<key>' | 'w|u|<key>' | 's|<PackageFullName>'

apps_measure({ gen, paths }) -> ()        // biggest first, ≤ 6 threads; calling again or apps_measure_stop() cancels
event `app_size` { gen, path, bytes, files, done /* false = budget hit, bytes is a minimum */ }   // none for a folder that can't be listed
apps_measure_stop() -> ()

apps_uninstall({ id }) -> name            // starts the app's own uninstaller (or RemovePackageAsync); one at a time
event app_uninstall { id, name, state, via, late, restart /* Windows Installer wants a restart */, error: string|null, took_ms }
  state 'removed'   entry gone and no uninstaller left running
        'kept'      uninstaller closed, app still installed (cancelled, or `error`: Windows / Windows Installer text)
        'waiting'   the user still has to confirm in another program (`via`: Steam, a browser, Riot…), or Windows is still
                    removing a Store package (`via` '')
        'detached'  the user pressed "Thôi chờ" (or 2 h passed); the uninstaller may still run
        'expired'   30 min of watching over, or the entry was only replaced by a new version
  After kept / waiting / detached the next uninstall can start, and exactly one more event follows with late: true
  ('removed' | 'expired'), unless the same app is uninstalled again. Never clean by itself after a late 'removed': ask.
apps_uninstall_stop() -> ()               // stop holding the running uninstall ('detached'); it keeps running and is still watched
apps_modify({ id }) -> ()                 // ModifyPath / MsiExec /I, not tracked
apps_remove_entry({ id }) -> { name, backup } // only `broken: 'gone'`: checks again, exports the Uninstall key to
                                          // <data_dir>\removed_entries\*.reg, then deletes that key (no files). HKLM needs admin
// uninstall and modify always start with the user's normal rights (through Explorer when the app is elevated); Windows asks UAC when needed
apps_open({ id, what: 'folder'|'registry' }) -> ()
```

Related folders and leftovers (`core/leftovers.rs`):

```
apps_related({ id }) -> [Found]           // install folder first, then related folders, measured (≤ 5 s)
leftovers_scan() -> { items: [Found], took_ms, removed_known, windowsapps_error: string|null,
                      incomplete /* part of the Uninstall registry could not be read: nothing is pre-checked */ }
Found = { path, package: string|null, kind: 'folder'|'package'|'info', area, owner, reason, sure /* pre-check */,
          shared: string|null /* another installed app also matches */, bytes, files, newest, partial }
leftovers_delete({ items: [{ path, owner, shared }], permanent }) -> [{ path, ok, error?, inexact? }]   // like du_delete_paths
leftovers_remove_packages({ names }) -> [{ name, ok, error }]   // only packages no account uses any more (checked again here); removed for all users
leftovers_forget({ name }) -> ()          // drop a removed app from the history
```

An install folder declared in the registry (or guessed) that is a shared folder (drive roots, anything in `%SystemRoot%`,
AppData / Programs / profile roots, Program Files / ProgramData / Users on any drive, Local / Roaming / LocalLow, OneDrive, Temp /
Installer / Package Cache / Common Files, or names such as Documents, Desktop, Downloads, AppData; judged on both the spelling and
the real path, so `/`, `.`/`..` and 8.3 names don't slip through) comes as `kind: 'info'` with a reason and can never be ticked
(`leftovers::install_shared`); `leftovers_scan` never lists such a remembered install folder. An install folder that contains (or
is) another installed app's install folder is also `kind: 'info'`, with that app in `shared`.

Folders are deleted with `leftovers_delete(items, permanent)`: each item is the row as shown (`owner`, `shared`), `permanent` is
the user's choice. The backend first re-reads the app list and refuses a folder that an installed app uses now and the row did not
name (the app was installed again while the popup was open, another app lives inside it), and refuses everything when a part of the
list that was readable when the rows were shown is not readable now. The rest goes through `du_delete_paths`' code and guard.
`sure` needs an exact name match inside AppData and no other owner; folders protected by the delete guard or owned by
TrustedInstaller are `kind: 'info'`. Never `sure`: a folder with parts that could not be read (the reason says so), a folder in the profile of
the account that gave admin rights when another user is signed in to Windows, and a match by name while the list of Store apps is unreadable.
Registered services (their program or `ServiceDll` exists) and nameless Uninstall entries own the folder their file is in, so such a folder is
not offered as left over and `leftovers_delete` refuses it. `apps_uninstall` of a Store app is refused in that other-user case
(`apps.err.other_user`). The UI setting
`ui:leftoverMode` (`'recycle'` default → `false`, `'permanent'` → `true`; Settings → Các trang → "Dọn thư mục liên quan sau khi
gỡ") gives the first value of a per-run checkbox. Uninstalling from the Apps page opens the shared `ActionReview` popup with kind
`go_cai`. Its option "Xoá vĩnh viễn (không qua Thùng rác)" is shown whenever a folder can be selected (Store apps included) and
counts as off when hidden. Checked folders are deleted only after `app_uninstall` says `state: 'removed'`, with the mode captured when
the user confirmed. When `removed` is `late`, the page only offers the cleaning (toast button + confirm). The Leftovers tab's "Dọn" offers the same setting as the checkbox of its confirm; packages
(`leftovers_remove_packages`) are always removed by Windows. The backend never picks a mode on its own.

The backend re-reads every entry by `id`; the UI never sends paths or commands to run. AI: the `installed_apps` tool
(`name`, `sort: size|name|date|last_used`, `limit`, `include_system`, `measure`) – read-only, uninstalling is always the user's click.

## Cleanup

| Command | Args | Returns |
| --- | --- | --- |
| `cleanup_scan` | – | `{ id, items: CleanItem[], took_ms, admin, system_drive }` after ≤ ~3.5 s (discovery ≤ 2.5 s + measuring ≤ 0.8 s). `system_drive` = the drive letter of the Windows folder (`"C:"`), or `null` if unknown; the UI uses it for the free-space line of drive C: |
| `cleanup_apply` | `{ id, items: string[], keepRecent: bool, parts?: { [itemId]: number[] } }` (`parts`: only these root indexes of `paths` are cleaned; other listed items are cleaned whole; bad indexes are ignored) | `{ results: [{ id, removed, skipped, skipped_bytes, skipped_recent_bytes, kept_recent, bytes, error? }], items: CleanItem[], took_ms }` (`items` = the cleaned items, re-measured) |

Event `cleanup_item` → `{ scan, item: CleanItem }`: an item that was still `pending` when `cleanup_scan` returned has
finished measuring. Ignore it if `scan` is not the current scan id. It can arrive BEFORE the answer of `cleanup_scan`, so the
store keeps the events of a running scan and applies them once it knows the id.

Event `cleanup_progress` (only while `cleanup_apply` runs, every 250 ms, skipped while the window is hidden; the
`measure` step is always sent) → `{ stage: 'delete'|'measure', done_files, total_files, freed_bytes, total_bytes, item,
recycle, elapsed_ms }`. `done_files` = files handled (removed + skipped + kept), counted by the delete threads with
atomics once per folder; totals come from the scan and exclude the Recycle Bin (emptied in parallel, `recycle: true`).
The UI (`CleanupProgress.svelte`, a 24 px line above the status bar on the Cleanup page only) caps the bar at 99 %
until the call returns, then shows the result for 6 s.

`CleanItem`: `{ id, group: 'temp'|'system'|'cache'|'dev'|'other' (cache = recognised apps, dev = developer tools / dot-folders, other = unknown programs), parts?: [{ kind: 'cache'|'log'|'crash'|'', bytes, files, recent_bytes, recent_files }] (one per `paths` entry, same order), name, note, paths: string[], bytes, files, recent_bytes,
recent_files, newest (ms, 0 = none), safety: 'safe'|'caution', default_on, pending, error?, kinds?: ('cache'|'log'|'crash')[],
icon?: string }`.
- Ids: fixed ones are `user_temp`, `windows_temp`, `error_reports`, `crash_dumps`, `windows_update`, `delivery_opt`,
  `shader_cache`, `inet_cache`, `recycle`. App caches are `cache:<lower-cased app name>` (e.g. `cache:google chrome`), one
  item per app with all its cache, log and crash-report folders in `paths`; `kinds` says which of those it has, `icon` is the
  installed app's exe / Store logo (load it with `get_icons`), absent when unknown. The name is the installed app's display
  name when it could be matched (versions stripped), else the folder-based label.
- Items that need admin (`windows_temp`, `windows_update`, `delivery_opt`) come back with no `paths` and an `error` when
  the app is not elevated. The UI hides `cache` items under 5 MB once measured.
- A fixed folder that is a link or lies behind one is left out of `paths` when listed, with the reason in `error` (cleaning would
  refuse it anyway). No `paths` left = the item can't be ticked.
- `user_temp` also gets the folder the account's `TEMP` / `TMP` variable points to when it was moved: only a folder named Temp or
  Tmp on a drive of this PC, never a drive root, a protected folder or one that overlaps another fixed location.
- `cleanup_apply` accepts only ids of the LATEST scan (≤ 30 min old) and never paths. The UI scans again BEFORE asking when the scan is
  over 25 min old (`cleanup.fresh()`), keeping partial choices by path, and never cleans a plan the user hasn't seen. It permanently deletes everything
  inside each path (the path itself is kept). Files that are open elsewhere, links (junction/symlink, never followed or
  removed), files without access, and (with `keepRecent`) files changed or created in the last 24 h are skipped silently and counted
  in `skipped` / `kept_recent`. `skipped_bytes` = size of the files that could not be deleted (in use, no access; not
  folders or links), `skipped_recent_bytes` = the part of it changed in the last 24 h, counted against the same time mark as
  the re-measure. Both are 0 when nothing was skipped; the UI (`cleanup.svelte.js`) uses them to show the part of an item that is kept, instead of a misleading 0 B.
  `recycle` empties the Recycle Bin of all drives without UI. The scan stays valid; its
  cleaned items are replaced by the re-measured ones (the UI does not rescan).

### Cleanup → AI
`ai_send`'s `cleanup: true` attaches `<cleanup>` (≤ 3500 bytes) built from the last scan: when it was made, the items whose size is not known
(still measuring, or unreadable) by name, then one line per item
`[id] name · size · files · new part · an toàn/cân nhắc · chọn sẵn` + up to two paths. The frontend sends it from the
Cleanup page when the scan (or the number of pending items) changed since the last successful send, or when "Hỏi AI" is
pressed. The model proposes cleaning in a fenced `don_dep` block, one `id | reason` per line; the shared review popup
maps ids to the current scan, offers "Giữ tệp mới" (initially the page's setting) and calls `cleanup_apply`.
