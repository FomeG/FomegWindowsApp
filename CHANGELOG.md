# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
Vietnamese version: [CHANGELOG.vi.md](CHANGELOG.vi.md).

## [Unreleased]

### Added

- **Widget-based Overview you can customize.** Click "Customize" to add, remove, reorder and resize (Small / Medium / Wide) the widgets: System resources, Quick clean, Drives, Ask the AI assistant, Heaviest startup items, Top processes by RAM, Startup & services, Path, Open ports and Shortcuts (pick the pages, Windows tools and actions you use). There is a "Reset to default" button.
- **Quick clean from Overview.** "Quick clean…" scans, then lists the safe items with their sizes; you tick and confirm before anything is deleted.
- **Minimize to the system tray.** Closing the window hides the app in the tray next to the clock and keeps it running; click the icon to reopen, right-click → Quit to exit. Turn it off in Settings → Windows. Starting the app again while it is running shows the existing window instead of opening a second copy.
- **Start the app with Windows.** Turn it on in Settings → Windows → "Start the app with Windows": each time you sign in, the app starts in the system tray without showing its window; until you open the window it draws no UI and scans nothing. The entry is in the account's Run key, so you can see it and turn it off on the Startup page or in Task Manager, and uninstalling the app removes it.
- **Choose the performance history length.** In Settings → Updates & performance → "Performance history length", pick 15 minutes, 30 minutes, 1 hour (default), 3 hours or 6 hours; each choice shows the estimated RAM for your PC. The Performance page gets 3 h and 6 h ranges (shown up to the chosen length), and the AI assistant / MCP can look back over the whole period.
- **Option to permanently delete related folders after uninstalling.** Settings → Pages → "Clean related folders after uninstall" offers Move to Recycle Bin (default) or Delete permanently. Whenever there are folders to clean, the uninstall popup and Clean in the Leftovers tab (Apps page) show a "Delete permanently (skip the Recycle Bin)" box that follows the setting and can be switched for each run; while it is ticked, the confirm button says the folders are deleted permanently.
- **AI assistant conversations survive closing the app (on by default).** Reopen the app and the assistant panel, and the conversation you were in is back, with the assistant still remembering what was said. The "Saved conversations" button at the top of the panel lists the 20 most recent to reopen or delete. Conversations are stored encrypted on this PC (DPAPI), and the app tells you right away if one cannot be saved; turn this off in Settings → AI assistant → "Keep conversations when the app closes", which also deletes the saved ones.
- **Measure a single folder again on the Disk page.** Right-click a folder → "Measure this folder again" to update its numbers without rescanning the drive, or to finish what was left when you pressed Stop.
- **Choose whether command lines go to the assistant.** Settings → AI assistant has a new switch, "Send command lines": when it is off, the assistant and the MCP server only send the program path of processes, startup items and services. The descriptions there also name each kind of data that is sent.
- **Text size.** Settings → Appearance → **Text and interface size** makes everything in the app larger or smaller, from 90 % to 150 %. The app remembers it for the next start.
- **Support for Windows contrast themes.** The selected row, switches, the open tab, size bars and the keyboard position now stay visible when a contrast theme is on. They used to disappear.
- **Tables work with screen readers.** The current row is reported to the screen reader as you press the arrow keys, and the app also says when the assistant has answered. Shift+F10 opens the row’s right-click menu, in tables that have one.
- **See the licences of the open-source software inside the app.** Settings → About → Open-source software lists every library the app uses, with its version, source address and full licence text.
- **Review and undo changes on Startup and Services.** The overview pane on the right has Recent changes: the last 100 times you switched something on or off or changed a start type, each with an Undo button. A bulk change is undone as a group, and services return to their exact earlier type (including Automatic (Delayed)). The AI assistant can read this list when you ask what you turned off.
- **See which startup entries lost their program.** On the Startup and Services pages, entries that point to a file no longer on this PC are labelled "File missing", and the Startup page has a "File missing" tab so you can turn them off together. Network drives and unplugged drives are not counted.
- **Remove dead apps from the list.** The Apps page has a "No uninstaller" tab for apps that can no longer be uninstalled. If the uninstaller was deleted by hand, "Remove from list" deletes that line from the Windows app list, touches no files and keeps a .reg copy to restore it. For packages such as Visual C++ whose saved setup file is missing, the app explains how to download that version again to uninstall it.
- **See the largest files at once.** The Disk page has a new "Largest files" tab: the 200 files that take the most space on disk in what was scanned, however deep they are; open, delete and right-click work as in the folder tree. Files of Windows such as pagefile.sys and hiberfil.sys are marked and cannot be deleted. The AI assistant and the MCP server can read this list too.
- **Shortcut to the Storage page of Windows.** The Cleanup page has an "Open the Storage page" button that goes straight to Windows Settings, where previous Windows installations and update files can be removed.
- **After closing unexpectedly right after opening, the app asks first.** Instead of scanning again and maybe closing again, it shows a small screen: check for an update at once, open the log, or open the app normally.

### Changed

- **The app opens with normal rights, without a UAC prompt each time.** To change services, startup items of the whole PC or system variables, or to scan a whole drive fast, click "Restart as administrator" in the status bar, in a page's count line or in an error message: Windows asks once and the app reopens on the page you were on. While it has administrator rights, the window title says "Administrator" and closing the window quits the app.
- **Overview no longer has the "RAM over time" chart.** The chart is still on the Performance page.
- **Lighter startup.** Only the Overview page is loaded at launch; the other pages, the AI assistant panel and the proposal popup load on first use. The UI code loaded at startup dropped from 583 KB to about 263 KB.
- **Whole-drive scans show progress.** When scanning the root of an NTFS drive, the Disk page's status line shows the percentage read instead of only a spinner.
- **New versions are announced in a popup.** When an update is found, a popup shows the versions, what changed and the buttons Update now / Later / Skip this version; the download progress is shown right in the popup, with a "Cancel download" button. The popup waits until you stop typing.
- **Easier default sources for the Startup page.** In Settings → Pages, tick the sources you want to see when the page opens (with the presets "Like Task Manager" and "All sources") instead of the old switch; the Startup page's "Reset to default" button returns to this choice.
- **Performance history uses less RAM.** The last 15 minutes still keep every sample; older data is merged into one point per 5 seconds that keeps the highest value, so short spikes still show on the charts.
- **The installer speaks Vietnamese and only installs into Program Files.** If an older copy is somewhere else, running the new installer moves the app into Program Files and keeps its data and settings; Settings → About reminds you while the app is outside Program Files.
- **Minimized or in the tray, the app almost stops.** The interface stops all periodic work and gives memory back to Windows; only the samples for the performance history go on, at the rate chosen in Settings.
- **The app remembers the window's size and position.** Open it again and the window is where you left it, maximized too; if a second monitor is gone, the window moves to one that is there. The window can now be as small as 960 × 520.
- **"Don't ask again" when ending a process has limits.** It now skips the question only for one ordinary row; ending several rows, a whole tree or a Windows process on the Processes page always asks, and for `svchost` the question names the services running inside.
- **End task gives programs the chance to ask about saving.** A program with a window is asked to close first; if it is still open after 5 seconds, the app asks whether to end it now. This applies to End task, Restart and AI assistant suggestions; to end it right away, press Shift + Delete or choose "End now" in the right-click menu.
- **The AI assistant and MCP answer faster and say how fresh the numbers are.** While the app is measuring, the tools for processes, CPU, RAM and GPU use the numbers it has just taken instead of measuring on their own and waiting another half second. Old numbers (the app hidden or paused) say how long ago they were taken.
- **The Overview and Processes pages use less CPU while open.** Usage bars jump straight to the new value instead of sliding: drawing work drops from about 72 to 5 ms per second on the Overview and from 121 to 7 ms on Processes (measured on the test build in a browser). When you leave the Disk page during a scan, the app only follows the progress.
- **The Users folder is scanned through the file table with administrator rights.** Scanning `C:\Users`, your own profile or a folder with very many files on the Disk page now also reads the file table directly, as for a whole drive, with a progress bar.
- **Questions to Claude cost less.** The assistant turns on caching for the whole conversation: what was already sent in earlier questions and look-up steps is billed at the cache price, much lower than sending it again. The token count below an answer shows the total and how much came from the cache.
- **AI apps know that the MCP tools are read-only.** The MCP server now says so for each tool, so apps that ask for permission based on it may ask less often.
- **Faint text and switches that are off are easier to see** in both the dark and the light theme.
- **Search ignores accents.** Typing "tep tam" also finds "Tệp tạm", on every page with a search box.
- **The first start follows Windows.** On a new PC the app picks Vietnamese when Windows has Vietnamese or the time zone is Vietnam’s, otherwise English, and the light or dark theme Windows uses. PCs that already use the app keep their settings.
- **One failing part no longer closes the whole app.** When reading an app, a folder or a service fails in an unexpected way, only that task reports an error (details in Settings → Logs) and the rest goes on. The numbers in Performance and Processes start again by themselves after a few seconds.

### Fixed

- **Long AI replies no longer stutter.** Streamed text is batched and drawn at most about 16 times a second instead of re-drawing the whole reply after every chunk.
- **The window no longer freezes on disk checks.** Checking a path (e.g. a Path entry on a disconnected network drive), expanding folders during a Disk scan, closing a scan and opening the log no longer run on the window's thread.
- **Fresh numbers as soon as you restore the window from the taskbar.** They used to stay frozen for up to 5 seconds, or up to a minute depending on the settings.
- **The window no longer opens larger than a laptop screen.** On small screens or at 125–150% scaling, the status bar and notifications used to sit under the taskbar.
- **Quitting no longer cuts off running work.** While the app deletes files, cleans up, changes services or waits for an uninstaller, it asks before quitting; "Update now" and "Restart as administrator" wait until that work is done.
- **Performance charts include the time the window was hidden.** After the window was hidden to the tray, minimized or paused, the charts show what the app measured meanwhile instead of a straight line across the gap.
- **Answering No / Cancel when Windows asks to delete permanently is reported correctly.** When a folder sent to the Recycle Bin is too big for it (or the drive has no Recycle Bin), Windows asks whether to delete it permanently; No / Cancel keeps the folder, the app says "Not deleted: the operation was cancelled or skipped…" instead of "locked or access denied" or an error code, and you are not asked again for each folder (Disk page, the AI assistant's delete popup, uninstall, Leftovers tab).
- **Shared folders can no longer be ticked by mistake when uninstalling.** If an app declares a shared folder (such as AppData, Program Files on any drive, the Windows folder or Documents) as its install folder, or a folder another app is installed in (such as a Steam game library), the uninstall popup shows it as "not cleaned" and it can't be ticked; the Leftovers tab doesn't list it either.
- **Rows on the Overview page no longer move right after you turn an item off.** The "Heaviest startup items" widget keeps the item you just turned off in its place, like the Startup page does, so a second click can't turn off the program below it.
- **Closing the startup type list without choosing keeps the old type.** On the Services page, moving through the open list with the arrow keys and then clicking outside or pressing Esc leaves the service's type as it was.
- **The app stays open when an update doesn't go through.** If you answer No to Windows' question or the installer can't run, the app keeps its window and says why instead of disappearing. If the app is also open in another Windows account, it says so before downloading.
- **The uninstaller's delete data box deletes the app's real data.** With the box ticked, the AI settings, conversations, history and log of the app are removed instead of being left behind; the MCP program is always removed on uninstall. Turned-off startup entries kept by the app are not deleted, and the uninstaller says so.
- **The AI assistant no longer suggests ending the wrong program.** Windows reuses PIDs, so the suggestion popup now compares both the name and the start time of the process with when the assistant wrote it: if they no longer match, that row cannot be selected. Nothing is pre-checked for suggestions written before the last Windows start.
- **The AI assistant's suggestion cards always match the popup.** A card could say 0 items, open another card's list or have a button that did nothing. Unfinished or unreadable suggestions now say so.
- **The AI assistant shows Windows paths correctly.** `C:\Users\An\.gradle` or `D:\Game\_CommonRedist` lost the `\` before a dot or an underscore.
- **"Ask AI" buttons keep the question you are typing.** The chat also scrolls to the question just asked, and returns to where you were reading after you open Settings.
- **No more "{input} → {output} tokens" text under replies.** It appeared when a custom AI server sent no token counts.
- **Ending the WebView2 group no longer blanks the app's own window.** The Processes page, the Ports page and AI assistant suggestions keep the processes that draw this app's window; other WebView2 processes can still be ended.
- **A `svchost` that hosts services Windows needs can no longer be ended.** Pressing Delete on that group could make Windows restart by itself. The message names the services and points to the Services page.
- **Ending a whole group or tree is faster and reported correctly.** The app ends every process in one pass instead of waiting for each, including child processes started meanwhile; processes that exit together with the main one no longer count as errors.
- **A paused process list no longer ends the wrong program.** End task, Restart and Set priority act only on the process you see in the row; if its PID now belongs to another program, the app says the process has exited.
- **Freeing a port reports the real state of the port.** A free port is a success even when the program had just exited by itself; if the program starts again and holds the port, the app says so.
- **AI assistant suggestions to end an app cover all of its processes.** An app with more than 40 processes used to be ended only in part.
- **Restart keeps the working folder and environment variables.** A program started with a relative path, such as `node server.js`, used to exit right after the restart while the app reported success. The app now says so with the exit code when a program exits right away, and waits up to 30 seconds when the old copy closes slowly.
- **The window no longer stays blank when WebView2 fails.** If the part that draws the app exits (out of memory, ended from outside), the page reloads by itself; if WebView2 exits as a whole, the app reopens after its running work is done.
- **The Disk column on the Processes page measures the drives only.** It used to include network traffic and data read from the cache, so it could point at the wrong program; the numbers are now usually lower and close to the Performance page. The AI assistant and MCP use the same figure.
- **The Startup page finds Zalo, Discord and other apps that open through a launcher.** RAM and status include the copy running in a version folder instead of saying "Not running". Entries that run through cmd, PowerShell or rundll32 say "Unknown".
- **RAM of services that share a `svchost` counts once.** The total for several selected services and the "Most RAM" list no longer add it repeatedly, and a PID that now belongs to another program no longer counts for the service.
- **The Tree view on the Processes page shows the right parent.** When Windows reused a PID, a process could appear under an unrelated program, and sometimes a whole branch was missing.
- **Pausing updates no longer leaves pages empty.** Opening Processes, Performance or Ports, or pressing Refresh while updates are paused reads the numbers once; a "Updates paused" note next to them has a Resume button.
- **The Ports page says a port is free only when it can really be opened.** It waits until the port list has been read, and tells when Windows has reserved the port (Hyper-V, WSL, Docker) or a program holds it without listening.
- **A port of a program that has exited can be freed.** When a child process still holds the port, the Ports page names it and can end it after you confirm.
- **The AI assistant's suggestions to close ports show program names the first time.** The first popup often said "?" and no port could be chosen.
- **The table of ports is no longer squeezed out in a low window.** The "Developer tools & servers" card shrinks first.
- **Switching a service back on keeps "Automatic (delayed)".** Turning a service off and on again on the Startup page no longer changes it to "Automatic". A Microsoft service you switch off stays in the list as off, so you can switch it back on there.
- **The startup type of per-account services can be changed.** For services with names like `cbdhsvc_ed6e0`, Windows used to refuse the change or drop it at sign-out. The app now changes it for all accounts, from the next sign-in, and the list shows the real name of the service.
- **Service messages say what really happened.** A service that stops slowly is reported as "still stopping" and its row updates by itself. A service for which Windows does not allow "Automatic (delayed)", such as Print Spooler, gets a clear message instead of silently becoming "Automatic". Stopping several services that depend on each other no longer reports false errors, and an app that already runs as administrator no longer suggests restarting as administrator.
- **The startup and service lists no longer go stale.** The app reads them again when you open Overview, Startup or Services or bring the window back after more than 90 seconds, and after an app is uninstalled. AI assistant proposals are always checked against the current state; Cleanup sizes older than 25 minutes are scanned again so you can check them before anything is deleted.
- **Overview cards open the right list.** "Running services", "Automatic third-party services" and "Third-party startup items using the most RAM" open the page already filtered, and an old search text no longer hides the item.
- **The Startup page is more complete and accurate.** It now lists 32-bit RunOnce entries; tasks whose "at logon" trigger is switched off no longer count as starting at sign-in.
- **The Environment variables page no longer says "missing" when it can't know.** Entries on a network drive or on an unplugged drive are labelled as such and are left out of the button that removes broken entries. Entries with %NAME% in a REG_SZ variable are reported as having no effect, with a "Fix the type" button. A variable you just created is used right away when %NAME% is expanded, without reopening the app.
- **You can click the variable you just left.** On the Environment variables page, after adding a new variable or deleting one, clicking the highlighted row opens its details again instead of doing nothing.
- **The Disk page measures OneDrive and other cloud folders.** They used to show 0 B, like a link. Files that are only online count with the space they take on this PC and are not downloaded; when you delete something there, the app says that the online copy goes too.
- **The Disk page is up to date after cleaning and deleting.** Cleaning a browser's cache (hundreds of folders), emptying the Recycle Bin and moving items to it now update the open scan, and items just deleted don't come back when you scan the whole drive right after.
- **Stopping a scan no longer leaves spinners running.** Folders that were not finished on the Disk page are labelled "not fully measured".
- **A mistyped path no longer discards the scan you are viewing.** The Disk page replaces the result only once the new folder has opened; "Scan again" keeps the folders you had expanded.
- **Network drives can be scanned from their card.** Click a network drive on the Disk page to scan it, also while the app runs as administrator; if the drive doesn't answer, there is a "Cancel" button.
- **Folders with shared files no longer look empty.** In a whole-drive scan, folders such as `Windows\Fonts` get a "shares files" label with the number and size of the files counted in another folder.
- **No more deleting the wrong item when a name ends in a dot or a space.** Windows takes such a name for another item, so the Disk page still shows and measures it but doesn't delete it, and says why.
- **System folders on other drives can't be deleted by mistake either.** Account profiles moved to another folder and a Windows installed on another drive are now protected like the ones on drive C.
- **Deleting and cleaning no longer run on top of each other.** If you delete something while a cleanup is running (or the other way round), the app says the other job isn't finished instead of doing both at once and miscounting the space freed.
- **Confirmations name what they will touch.** Cleanup, Leftovers, Services and Startup list the selected items with their sizes and mark the ones hidden by the filter or search. The count line of the Cleanup page and the Leftovers tab has a "Show" link to reveal them.
- **Cleaning works when the scan is old.** If the Cleanup page has been open for too long and you click Clean, the app scans again first and then asks, instead of asking and then failing; folders you picked one by one stay picked.
- **Cleanup items no longer get stuck on "measuring…".** The Cleanup page and the cleanup popup take the numbers as soon as they are ready; a total that is still incomplete is marked with "≥".
- **A Temp folder you moved is cleaned.** If your `TEMP` variable points to a place such as `D:\Temp`, the Cleanup page includes that folder. A folder that is a link shows from the start why it can't be cleaned.
- **Sorting the Cleanup page by Group keeps each group together.** Developer and Other items used to be mixed.
- **The Apps page now waits until you finish uninstalling in Steam, Riot or your browser.** It used to report "still installed" after about 5 seconds and forget the folders you had ticked. Now it says which program it is waiting for, lets you uninstall other apps meanwhile, and asks whether to clean those folders once the app is gone (within 30 minutes).
- **Apps with an unusual uninstall command can be uninstalled.** A path with spaces but no quotation marks, or a folder with ".exe" in its name, now opens the right uninstaller.
- **You can see why Windows Installer could not uninstall an app.** The message names the real cause (you cancelled, another installation is running, the original installer is missing…) instead of always guessing "maybe you clicked Cancel", and tells you when a restart is needed.
- **Uninstalling Store apps is more reliable.** An app that is still installed is no longer reported as uninstalled, and "Stop waiting" now works when Windows takes too long.
- **Web apps and games no longer borrow the size of the browser or Steam.** The total on the Apps page counts each folder once, and web apps with the same name (for example installed from several Chrome profiles) are all listed.
- **"Last used" says "unknown" when there is nothing to look up.** Such apps no longer end up in the "Not used lately" tab, and apps that were not seen running show the date Windows' history starts.
- **Wrong 0 B sizes for some apps.** The Apps page understands unusual paths in the registry, shows "folder is gone" when the install folder no longer exists, and no longer hangs on a disconnected network drive.
- **Refreshing during a measurement no longer loses the sizes already measured.** Leaving the Apps page really stops measuring, and sizes older than 10 minutes are measured again when you open it.
- **The "Leftovers" tab remembers what you unticked after every scan.** Uninstalling an app while a cleanup is running no longer hides its result either.
- **The "Leftovers" tab no longer lists folders that are in use.** A folder that holds the program of an installed service (security software, drivers…) is not treated as left over. A folder with parts that can't be read says so and is not ticked for you.
- **A reminder about folders that were not cleaned when the PC restarted midway.** If an uninstaller restarts the PC, the Apps page tells you the next time you open it and leads to the "Leftovers" tab.
- **The CPU speed is the real one.** On many PCs it used to stay at the base speed; now you see turbo too (test PC: 2.99 GHz instead of 2.00 GHz). The base speed on the Performance page and in Settings → About is also the one the manufacturer states.
- **Charts break where nothing was measured.** While the PC slept, or with no sampling while hidden, the chart leaves that time empty instead of drawing a straight line as if there were readings.
- **GPU numbers stay right after a driver reinstall or when a card is added.** GPU usage used to stay at 0 % until you reopened the app; now the app notices within about 10 seconds and keeps the chart of that card.
- **A drive plugged in while the app is open shows its name and size.** USB drives and memory cards that do not tell their type show "–", no longer SSD or HDD.
- **Performance → Network shows the adapter name instead of a 17-digit number.** The AI assistant and MCP also get the name when they look at the history, and the Network card on the Overview no longer cuts off the connection name.
- **The app says so when Windows performance counters are damaged.** GPU (also of each process) and disk show "–" with a way to repair them instead of 0, and the app tries again every minute.
- **A startup item on another PC no longer keeps the Startup page waiting.** With that PC switched off, the Startup and Services pages used to wait about 8–21 seconds every time they were read. The app no longer reads files on the network and shows "File on the network" in the Publisher column.
- **Numbers keep moving while the folder picker is open.** Charts, scan progress and the AI assistant's answer used to stand still until you had chosen a folder.
- **The AI assistant can look things up on the PC with DeepSeek, Gemini and OpenRouter.** Every question that needed a look-up used to end in an HTTP 400 error. If the server still refuses look-ups, the assistant answers with what it has and says so.
- **A refused question or an empty answer no longer spoils the whole chat.** Later questions used to be refused too, or failed with HTTP 400, until you started a new chat. When Claude refuses, the app also shows the reason.
- **Changing the language, or turning "Let the assistant look things up" on or off, in the middle of a chat with Claude no longer makes every later question fail with HTTP 400.**
- **When the AI server is overloaded, limits the rate or the connection drops for a moment, the assistant tries again by itself, at most twice.** The chat shows "trying again", and what was already looked up is kept. An account without credit now gets its own message instead of "try again in a few minutes".
- **Claude Opus 5.6, Sonnet 5.6 and Fable 5 also switch to a fallback model when they refuse by mistake.** The list of Claude models no longer stops after the first 20.
- **A complete answer from a custom server is no longer dropped because its end marker is missing.** When a server reports an error, its reason is shown for more kinds of servers.
- **The assistant's Stop button stops at once.** Pressing Stop before the AI server had answered, or while the assistant was scanning a folder, used to leave it waiting, sometimes for 2 minutes, and no new question could be sent. Now the question ends immediately.
- **The assistant works behind a proxy and in company networks.** It uses the proxy and certificates of Windows, so it connects when a company network or an antivirus inspects HTTPS. Changing network settings needs no restart of the app.
- **Connection errors of the assistant say what is wrong.** Server not found, server not running, certificate not trusted, blocked by the proxy, no answer for too long, or connection lost while answering: each has its own message instead of a general "Could not connect".
- **The assistant no longer gives up early on models that run on this PC.** A model on the CPU can take minutes until its first word; the assistant now waits up to 10 minutes instead of 2.
- **You can see when Ollama read only part of a question.** By default Ollama cuts long questions without saying so, which leads to wrong answers. The assistant's settings now suggest a larger context length, and an affected answer has a note below it.
- **The assistant remembers a question that was stopped or lost its connection, with a "Try again" button.** After Stop or a network error it used to forget the question although it was still on screen. Now you can go on from the part already written, a question without any answer text returns to the box, and "Try again" sends it again with the same page data.
- **An answer that was cut off has a note and a "Continue" button.** An answer that reached the maximum length used to look finished. A look-up step that was stopped no longer spins forever.
- **Leaving a conversation while the assistant is answering asks first.** Starting a new conversation or opening a saved one no longer silently drops the unfinished answer.
- **You can select and click inside an answer while it is being written.** Selected text used to be lost at once, because the answer was redrawn all the time. An answer that repeats itself endlessly no longer breaks the chat either.
- **The assistant no longer files the largest caches under "smaller items".** While the Cleanup page is still measuring, the answer names the items whose size is not known yet and says when the scan was made. A scan older than 30 minutes is repeated first.
- **Asking the assistant about a port checks both TCP and UDP.** A port used only over UDP used to be reported as not in use. Long lists of services and startup items can now be read to the end instead of being cut off.
- **More agent sessions can use the app’s data at once.** Up to 16 sessions instead of 4. When all places are taken, the agent is told that the app is busy instead of "not open", and it reconnects by itself after the app restarts (update, running as administrator).
- **Settings → Agents (MCP) tells you when the MCP server file is missing.** It used to say "Built into the app" anyway. Now there is a warning and an "Extract again" button. The page also says when agents can't read the app's live data yet.
- **The light theme is remembered correctly.** With the light theme saved, every start left Settings → Appearance on Dark, clicking Dark did nothing and charts were drawn for the dark theme.
- **Shift+click selects exactly the rows you see.** After sorting or filtering, or while the Cleanup page was still measuring, the range could include other rows.
- **F5 and Ctrl+R refresh every page that has a refresh button.** They did nothing on Ports, Disk and Cleanup, and re-read the wrong list on the Leftovers tab.
- **"Later" in the update popup no longer hides newer versions too.** The app reminds you after a day, or at once when an even newer version is out. "Skip this version" also skips only that version.
- **Ctrl+F and F3 no longer open the browser’s find bar on pages with tables.** It saw only the rows currently on screen, so it often found nothing. The app also stopped saving and suggesting what was typed into settings fields.
- **The keyboard keeps working after a right-click menu closes.** On Apps, Cleanup, Environment variables and Ports, the arrow keys, Space and Enter did nothing until you clicked the table again.
- **Esc closes the details pane that lies over the table.** Its button said "Close (Esc)", but the key did nothing on Cleanup, Apps and Environment variables. An entry half typed into the add box of Environment variables is no longer lost when the pane closes.
- **Enter and Delete on a column header no longer act on the selected row.** On Processes and Disk, Enter opened the details instead of sorting and Delete opened the question to end or delete.
- **Sizes and times use the number style of the language.** Sizes just under the next unit no longer show as "1,024 KB", and times on the refresh button use a comma when the app is in Vietnamese.
- **The Memory icon shows on Windows 10.** It used to be an empty box.
- **Available memory is no longer called "free"** on Performance and Processes, because they are two different numbers. In English, the titles of the Startup, Disk and Cleanup pages now match the sidebar.
- **Lists that were incomplete without saying so.** When some services, scheduled tasks or Microsoft Store apps cannot be read, the Startup, Services and Apps pages now say that the list is incomplete.
- **The log is more complete.** Every cleanup item gets its own line (how much was removed, which item failed), and failed actions on startup entries, services, processes, apps, leftovers and environment variables are logged with the reason. Many errors used to appear on screen and then vanish.
- **No more needless horizontal scroll bar in tables.** Even when all columns fit in the window, tables had a horizontal scroll bar that moved only a few pixels.
- **The Disk page no longer shows an empty table after a new scan.** If you closed a result while scrolled down and scanned again, the folder tree could stay empty until you scrolled.

### Security

- **The administrator window asks in a Windows dialog before anything that can't be undone.** Permanent deletion, changes to system variables, removing Store packages for every account and turning on a startup entry of the whole PC from an old copy run only after you agree in a dialog that lists each item. An item that was swapped for another one while the dialog was open is not deleted.
- **Startup entries and services are changed only as the latest scan saw them.** If an entry has changed since then, the app asks you to refresh instead of acting on old information.
- **Windows tools and folders no longer open through the account's file associations.** Services (services.msc), Task Scheduler, the Startup folder (Services and Startup pages, Overview Shortcuts) and "Open install folder" on the Apps page are started straight from the Windows folder, so a program that changed how the account opens `.msc` files or folders can't use the app to run as administrator.
- **Re-enabling startup entries and undoing system variables is safer.** Machine-wide RunOnce / Policy entries you turn off are stored where only administrators can change them, and turning one back on never overwrites another entry with the same name. Before undoing a change to a system variable, the app shows what is added back, removed or replaced and asks first.
- **The Microsoft label no longer relies on what a program says about itself.** Startup items and services count as Microsoft only when the file is in the Windows folder or has a valid Microsoft signature; an entry that uses a Windows program (rundll32, cmd…) to run something else is always shown, and its Publisher column says "Through rundll32.exe" instead of Microsoft. The count line of the Startup page says how many Microsoft items are hidden.
- **Programs named like a Windows process can be ended.** Names such as lsass.exe are protected only when they run from the system folder; when they run from somewhere else, the details pane of the Processes page shows a warning.
- **The environment variable history is encrypted.** The old values the app keeps for undo are no longer stored as plain text on disk; the "Clear history" button in the overview of the Environment variables page deletes them all.
- **The administrator window runs in private mode.** It doesn't use browser data stored in your account. Language, theme, column widths and your other options are kept; only the question before ending a process always comes back. If WebView2 is installed only for your account on this PC, the app says so before it restarts as administrator.
- **The administrator window doesn't load add-ons of other programs.** Choosing a folder on Disk, Environment variables and Settings uses the app's own list, where you can also type or paste a path. "Properties" is opened by your Explorer.
- **The app writes its own data with normal rights.** When it runs as administrator, it still writes its settings, log, history and chats with your account's normal rights. So the log folder in Settings → Logs must be one your account can write to without admin rights.
- **With administrator rights, only the real folder is deleted.** While the app runs as administrator, an item behind a folder link or a mapped drive is no longer deleted; the app says why and how to delete it from a normal-rights window (Disk page, the AI assistant's delete popup, uninstall, Leftovers tab).
- **App uninstallers always open with normal rights.** When the app runs as administrator, Uninstall and Modify on the Apps page no longer hand those rights to the uninstaller; if one needs them, Windows asks, like Windows Settings. Steam and other game launchers that open during an uninstall no longer run as administrator either.
- **An update's installer is locked from the check until it runs.** Other programs can't replace the installer file after the app has verified its signature.
- **Clear notice when the app runs under another account.** If you type another administrator's password at the Windows prompt, a line at the top of every page says whose data is shown. In that case Cleanup and Leftovers don't tick folders of that account for you, and Store apps installed only for that account can't be uninstalled from here.
- **Store apps of other accounts can't be removed by mistake.** The Leftovers tab only offers to remove packages no account uses any more; a package installed for someone else shows their name and can't be ticked. "Select all" ticks folders only, packages are ticked one by one.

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
