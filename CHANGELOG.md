# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
Vietnamese version: [CHANGELOG.vi.md](CHANGELOG.vi.md).

## [Unreleased]

The app opens with normal rights, can stay in the system tray, has an Overview page you can arrange, and fixes many bugs on every page.

### Added

- **Stay in the system tray, start with Windows.** Closing the window hides the app in the tray next to the clock; right-click the icon → Quit to exit. Change both in Settings → Windows.
- **An Overview page you can arrange.** Click "Customize" to add, remove, move and resize widgets. "Quick clean…" scans and cleans the safe items right there.
- **Undo on Startup and Services.** "Recent changes" keeps the last 100 times you switched something on or off or changed its type; undo one change or a whole group.
- **AI assistant conversations survive closing the app.** The 20 most recent are stored encrypted on this PC. Turn it off in Settings → AI assistant.
- **See the largest files.** The "Largest files" tab on the Disk page lists the 200 biggest files in what was scanned. Right-click a folder to measure just that folder again.
- **Filter out broken entries.** The Startup page has a "File missing" tab and the Apps page a "No uninstaller" tab, so you can turn them off or remove them from the list.
- **Text size and accessibility.** Enlarge everything up to 150 % in Settings → Appearance; the app works with contrast themes and screen readers.
- **More choices in Settings.** Keep up to 6 hours of performance history, delete folders left after an uninstall or move them to the Recycle Bin, and decide whether command lines go to the AI assistant.

### Changed

- **The app opens with normal rights, without a UAC prompt each time.** When more rights are needed, click "Restart as administrator" in the status bar. The title then says "Administrator" and closing the window quits the app.
- **The installer speaks Vietnamese and only installs into Program Files.** An older copy somewhere else is moved there when you run the new installer, and its data is kept.
- **End task gives programs the chance to ask about saving.** The app asks the program to close first. To end it right away, press Shift + Delete.
- **New versions are announced in a popup.** It shows what changed, the download progress and a "Cancel download" button.
- **Lighter on your PC.** The app loads less when it opens, and almost stops while minimized or in the tray.
- **Search ignores accents.** Typing "tep tam" also finds "Tệp tạm". The app also remembers the size and position of its window.

### Fixed

- **An error in one part no longer closes the whole app.** A blank window reloads by itself, and quitting or updating no longer cuts off running work.
- **Startup and Services match reality better.** The app sees that Zalo and Discord are running, keeps the "Automatic (Delayed)" type when a service is turned back on, and no longer waits for files on another PC.
- **Processes and Ports no longer end the wrong thing.** The app acts only on the process you see and keeps the `svchost` that Windows needs to run. Restarting a program keeps its working folder.
- **Performance numbers are more accurate.** CPU speed is the real speed, the Disk column counts only drives, and an added GPU or drive is noticed without reopening the app.
- **Disk and Cleanup.** OneDrive and other cloud folders are measured, sizes are up to date right after deleting, and confirmations name what will be deleted.
- **Uninstalling apps is more reliable.** The app waits until you finish in Steam or Riot, gives the real reason when an uninstall did not happen, and no longer lists folders in use as leftovers.
- **The AI assistant is more stable.** Look-ups work with DeepSeek, Gemini and OpenRouter, it works behind a proxy, and Stop stops at once; an interrupted answer has a "Try again" or "Continue" button.
- **Keyboard and mouse in tables.** Shift+click selects the right range of rows, F5 refreshes every page, Esc closes the details pane. The light theme is also remembered correctly.

### Security

- **The administrator window is safer.** Windows' own dialog asks before a permanent deletion or a system variable change, and this window loads no add-ons of other programs.
- **Uninstallers and the app's own data use normal rights.** When an uninstaller needs administrator rights, Windows asks separately. The log folder must be one your account can write to.
- **The Microsoft label depends on file location and digital signature.** Entries that borrow rundll32, cmd… to run something else are always listed.
- **The app says clearly when it runs as another account.** Store apps of other people can't be removed by mistake. The environment variable history is now encrypted too.

## [0.3.3] - 2026-12-23

Bug fixes: your data stays right when you save, the app asks before easy-to-misclick actions, and private details are hidden more thoroughly.

### Changed

- **The app asks before actions that are easy to trigger by mistake.** "Restart" on the Processes page always asks first and works only when the group has a single running instance; changing the mode of, starting or stopping 2 or more services, disabling 2 or more startup items and deleting a saved API key also ask first and list the names. Switching a single startup item still takes effect right away.
- **An API key stays with its server.** In Settings → AI assistant, the app asks before the Base URL moves to another server; unless you tick "Keep using the saved key with the new address", the old key is deleted. http:// addresses work only for this PC and the local network; everything else must be https://.

### Fixed

- **Saving environment variables no longer overwrites changes made by other programs.** If an installer adds a Path entry while you are editing, the app keeps it, applies your edits to the new list and lets you check it before saving. Undoing an older change takes back only that change, and unsaved edits survive switching to another variable or page.
- **When data can't be read, the app stops and says so.** If an environment variable, a service's state, the Recycle Bin, a folder to delete or one of the app's own settings files can't be read, the app shows an error instead of treating it as empty and overwriting it or reporting success.
- **Rows no longer move right after you turn an item off.** The Startup page keeps the item you just turned off in its place, so a second click can't turn off the program below it.
- **Stray keystrokes no longer change your PC.** Arrow keys or typing on a service's startup type only open the list. The AI assistant's proposal popup no longer starts with the confirm button focused.
- **The AI assistant's cleanup proposals no longer pre-tick items that need a second thought.** Items such as the Recycle Bin come with a note and the reason, so you decide.
- **Downloading an update no longer hangs when the connection drops.** After 60 seconds without data, the app shows an error so you can try again.

### Security

- **Passwords and keys are hidden more thoroughly before anything goes to the AI assistant.** Environment variables and command lines are checked by name and by content (addresses with a password, connection strings, common token types); "Ask AI" on the Processes, Startup and Services pages hides them the same way. The assistant sees values only for variables known to be harmless.
- **The AI assistant and MCP don't open network paths on their own.** The folder-measuring tools accept only folders on this PC's drives.
- **The app uses only Windows' own components.** System libraries and the MSI uninstaller are always opened from the Windows folder, and the app's window uses the app's own WebView2 settings.
- **The app ignores environment variables that could change how it runs.** The account's `WEBVIEW2_*`, `COR_*`, `CORECLR_*` and `DOTNET_STARTUP_HOOKS` variables no longer affect the app.

## [0.3.2] - 2026-12-22

Bug fixes: the app no longer closes by itself on some PCs, and takes more care before deleting.

### Changed

- **The right-click menu on the Disk page is the app's own.** While the app runs as administrator, right-click opens the app's menu (open, scan, ask AI, copy path, delete, Properties) instead of the Windows one, because items other software adds to the Windows menu would also run as administrator.

### Fixed

- **The app no longer closes when a path has accented letters.** A startup entry in a folder such as D:\Phần mềm, or a very long name in the registry, could close the app right after it opened. If your version closes before it can update, download the 0.3.2 installer and install it over the old one.
- **When the app hits an error, it says so and keeps a record.** Instead of the window just disappearing, a message shows where the log file with the details is.
- **The app reopens after an update.** Updating used to close the app and leave you to open it by hand. This applies from the update to 0.3.2.
- **Leftovers no longer preselects folders of installed apps.** The Apps page preselects only folders that exactly match the name of an uninstalled app and that no other app uses; reinstalled apps, apps with the same name, Store apps and websites installed as apps are told apart. Right before cleaning, the app reads the app list again and keeps folders that are in use.
- **System folders are protected from deletion everywhere.** The Disk page, the AI assistant's proposals and Leftovers share one block list, which also recognizes paths written another way (short names, links). Program folders and personal folders carry a note and are not preselected in AI proposals.
- **Removing duplicate Path entries keeps one copy.** Accepting the AI assistant's "remove duplicate" proposal used to remove every copy of that folder from Path. The system Path also can't be saved if it would lose System32.
- **The proposal popup shows what it checked.** Each line tells the current value and whether the folder still exists; lines that overwrite the whole Path or a secret value are not preselected.
- **Cleanup leaves plugins, Python environments and chat history alone.** Installed Claude Code and Codex plugins, Poetry virtual environments and the "logs" folders of chat apps are no longer treated as cache or logs. "Keep recent files" now also keeps files that were just unpacked with an old date.

### Security

- **Updated the library that reads JSON data.** Fixes a bug that could close the app when it receives unusual data.

## [0.3.1] - 2026-11-27

Adds the Environment variables and What’s new pages, per-app cleanup, and whole-drive scans about 10× faster.

### Added

- **"What’s new" page.** The button at the bottom of the sidebar (replacing "Open log") shows the changes of every version in your language; when a newer version is waiting, its notes appear on top with an Update button.
- **Notice after updating.** The first launch after an update shows the main changes and where to read the rest.
- **"Environment variables" page.** Under System → Environment variables: user and system variables in one table, with Path split into entries and missing or duplicate entries marked. Edit, add and delete right in the details pane (browse for a folder, move up / down, "Remove them"); every change can be undone under "Recent changes". Values of secret variables (KEY, TOKEN…) are hidden.
- **AI assistant for environment variables.** "Ask AI" and "Let AI tidy Path": the assistant reads the variables (secret values are always hidden), points out broken / duplicate Path entries and proposes fixes; you review and tick them before anything is applied.
- **Pick exactly what to clean.** On Cleanup, each app's details pane has a Cache / Logs / Crash reports → folders tree: tick a whole type or single folders, click to preview the largest files inside, right-click to open a folder or ask AI, then press "Clean selected" at the bottom.
- **"Logs" tab in Settings.** Open the log file or its folder, and pick another folder to store logs in (the old log is moved over); system folders are refused.

### Changed

- **Opening the log moved to Settings → Logs.**
- **Cleaner notes in the update bar.** "What’s new" shows only the part in your language.
- **Per-app cleanup with real icons.** The Cleanup page also finds logs, crash reports (Crashpad…) and Service Worker caches of Discord, Brave, Chrome, Edge, VS Code…, grouped per app with the installed app's name and icon; the "Group" column shows Cache · Logs · Crash reports. A log folder is only cleaned when it holds nothing but log files. The first scan finishes in about 1 second.
- **Clearer Cleanup tabs.** Temporary files, System, Apps (only apps that were recognised), Developer (npm, pip, .bun…) and Other (folders of unknown programs); empty tabs are hidden.
- **Whole-drive scans about 10× faster.** The Disk page reads the NTFS file table directly: drive C with 1.8 million files takes 3–5 seconds instead of about 40. Scanning a single folder, or a drive that isn't NTFS, still uses the old method.
- **More accurate disk usage.** Files with several names (hard links, e.g. between WinSxS and System32) are counted once, and System Volume Information can now be read, so the total matches the drive's used space.

### Fixed

- **Update buttons ask first.** The Update button in Settings → About asks for confirmation before installing, like the update bar.
- **Less background work.** The Ports page stops refreshing after you leave it or while updates are paused, and the RAM chart of startup and service items stops recording while paused.
- **Ending a process re-checks it right before acting.** On the Processes and Ports pages and in AI assistant proposals, a process that exited or whose PID was taken by another program after you confirmed is skipped and reported instead of being hit by mistake.
- **Uninstall no longer waits forever.** If an app's uninstaller could not be started, uninstalling reports the error instead of hanging.
- **Cleanup sizes match and drive C: updates at once.** An item's size, the inspector and the "selected" total agree, and the part that will be kept (files changed in the last 24 hours, files in use at the last clean) is shown instead of a confusing 0 B. After a clean, the free space of drive C: changes right away, with no rescan.
- **Disk updates at once after a delete.** Sizes and free space change immediately without rescanning the drive; a folder that was only partly deleted is re-measured on its own. Deleting from the Windows right-click menu updates the Disk page too, and cleanup keeps the numbers of the cleaned folders right.
- **Restart works again.** Restart on normal apps and Explorer works when the app runs as administrator; the old process is ended only once the new one is ready. A sandboxed process is refused instead of being relaunched with more privileges.

## [0.3.0] - 2026-11-25

First release with an installer and auto update, in two languages.

### Added

- **Installer and auto update.** Installs into Program Files; the app checks for new versions (at launch and every 6 hours) and updates in one click, never without your consent.
- **Vietnamese and English.** Switch instantly in Settings → Appearance → Language, no restart; the AI assistant also answers in the chosen language.
- **New Settings page.** Grouped by category, with MCP setup guides for each AI client (Claude, Codex, Cursor, VS Code…) and detailed machine info.

### Fixed

- **Cleanup skipped Temp folders.** No more false "goes through a link" errors when the Temp path uses a short name (`RUNNER~1`).

[unreleased]: https://github.com/FomeG/FomegWindowsApp/compare/v0.3.3...HEAD
[0.3.3]: https://github.com/FomeG/FomegWindowsApp/compare/v0.3.2...v0.3.3
[0.3.2]: https://github.com/FomeG/FomegWindowsApp/compare/v0.3.1...v0.3.2
[0.3.1]: https://github.com/FomeG/FomegWindowsApp/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/FomeG/FomegWindowsApp/releases/tag/v0.3.0
