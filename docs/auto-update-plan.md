# Tự cập nhật, phát hành và CI/CD

Người dùng cài app **một lần** bằng `…_x64-setup.exe`. Từ đó, mỗi lần bạn đưa một version mới vào `main`, GitHub Actions tự build và phát hành; app của họ hiện thông báo, họ chọn **Cập nhật**, **Để sau** hoặc **Bỏ qua bản này**. Bấm Cập nhật thì app tải bản mới, kiểm chữ ký, đóng lại, cài đè và tự mở lại.

Trạng thái: **đã làm xong** (code + CI). Còn các bước một lần ở mục 5 do bạn tự làm (tạo khoá ký, thêm secrets).

---

## 1. Stack

| Phần | Dùng gì |
|---|---|
| Bộ cài Windows | **NSIS** (Tauri tự tải lúc build), cài cho toàn máy vào Program Files |
| Cập nhật trong app | **`tauri-plugin-updater` 2** gọi từ Rust (`src-tauri/src/update.rs`), không dùng API JS của plugin |
| Chữ ký bản cập nhật | Cặp khoá minisign của Tauri (`npx tauri signer generate`) |
| Nơi chứa bản phát hành | **GitHub Releases**: `…_x64-setup.exe`, `…_x64-setup.exe.sig`, `latest.json` |
| Build + phát hành | **GitHub Actions**: `ci.yml` (kiểm tra) + `release.yml` (build trên `windows-latest`, ký và phát hành ở job riêng) |
| Phụ thuộc | Dependabot mở PR vào `dev` mỗi tháng (`.github/dependabot.yml`) |

## 2. Luồng nhánh

```
dev (push: không chạy gì)  ──►  PR dev → main  ──(PR: CI)──►  merge vào main
                                                    │
                                  version trong package.json đã có Release?
                                     ├─ rồi  → không làm gì (merge sửa chữ, tài liệu… không làm phiền người dùng)
                                     └─ chưa → build bộ cài có chữ ký → Release v<version> → app tự báo
```

- Làm việc trên `dev`; push lên `dev` **không** chạy CI (đỡ chờ). Trước khi push có thể tự kiểm tra nhanh trên máy: `npm test`, `npm run build`, `cargo clippy` (trong `src-tauri`).
- **CI** (`.github/workflows/ci.yml`) chạy khi mở / cập nhật PR vào `main` (và PR vào `dev` của Dependabot), sau khi merge vào `main` (chỉ để lưu cache cho các PR sau, không ai phải chờ), hoặc bấm tay ở tab Actions: kiểm tra đa ngôn ngữ, test giao diện, build giao diện, `cargo test` + `cargo clippy -D warnings` với profile `ci` (= release bỏ LTO, nhanh hơn nhiều) cho cả workspace (app + MCP, chung một Cargo.lock nên PR của Dependabot cũng xanh). Lần đầu khoảng 10–15 phút (chưa có cache), sau đó vài phút.
- Muốn phát hành: trên `dev` chạy `npm run bump 0.3.1` (hoặc `patch` / `minor` / `major`), commit, mở PR `dev → main`, merge.
- **Release** (`.github/workflows/release.yml`) chạy khi `main` thay đổi: nếu chưa có Release `v<version>` thì build và phát hành (không chạy lại CI: code đã qua CI ở PR, nên bật branch protection bắt buộc CI xanh); có rồi thì bỏ qua. Có thể chạy tay ở tab Actions (`workflow_dispatch`).
  - **Ba job**: `version` (có gì để phát hành không) → `build` (biên dịch, không có khoá ký, không có quyền ghi) → `publish` (ký, viết `latest.json`, tạo Release). Code của các thư viện npm / cargo chỉ chạy ở `build`; khoá ký chỉ có ở bước ký của `publish`, nơi chỉ dùng action của GitHub và Tauri CLI.
  - **Bản nháp trước, công bố sau**: Release là bản nháp cho tới khi có đủ `setup.exe`, `.sig`, `.sha256`, `latest.json`. Lỗi giữa chừng thì người dùng không thấy gì; sửa xong bấm **Re-run failed jobs** (giữ bộ cài đã build) hoặc chạy lại từ đầu, bản nháp cũ của CI tự bị thay.
  - Version có hậu tố (`0.4.0-beta.1`) thành bản thử (pre-release), app đã cài không thấy.
  - **Build thử**: chạy tay ở nhánh khác `main` (vd. `gh workflow run release.yml --ref dev`) thì chỉ có job `build`; bộ cài nằm ở mục Artifacts của lần chạy (7 ngày), chưa ký, không phát hành. Dùng để thử cài trên máy ảo.
  - Action ghim theo mã commit, có ghi chú version ở cuối dòng để Dependabot cập nhật. Thêm action mới cũng phải ghim.
- Nên bật **branch protection** cho `main` (Settings → Branches): bắt buộc PR + CI xanh (`Build + lint + test (Windows)`), cấm push thẳng.

## 3. Người dùng thấy gì

1. Mở app. 10 giây sau app kiểm tra bản mới ở nền, rồi cứ 6 giờ một lần, **chỉ khi cửa sổ đang hiện** và người dùng bật "Tự kiểm tra bản mới" (mặc định bật).
2. Có bản mới → popup `UpdateDialog` giữa cửa sổ: phiên bản đang dùng → bản mới, ghi chú của bản đó (theo ngôn ngữ đang chọn, vẽ bằng `markdown.js`), rồi [Bỏ qua bản này] [Để sau] [Cập nhật ngay].
   - **Để sau**: ẩn popup của bản đó tới lần mở app sau, nhiều nhất một ngày; có bản mới hơn thì báo ngay. **Bỏ qua bản này**: không báo bản đó nữa (`update:skip`); bản sau báo lại.
   - **Cập nhật ngay**: chính là bước xác nhận (không hỏi lần nữa); popup chuyển thành thanh tiến trình "Đang tải 4.2 / 9.8 MB" → "Đang cài…". Cài xong bộ cài tự mở lại app bằng quyền thường (`RunAsUser` của Tauri). Cập nhật không đụng tới mục "Chạy app cùng Windows" (cùng đường dẫn trong Program Files); chỉ gỡ app thật mới xoá nó (`src-tauri/windows/hooks.nsh`, `NSIS_HOOK_POSTUNINSTALL`).
3. App đóng; bộ cài chạy chế độ passive (`/P /UPDATE /R`: chỉ có thanh tiến trình) rồi tự mở lại app. Windows hỏi UAC một lần cho bộ cài; chọn Không thì app vẫn chạy và báo chưa cài được. Đang tải thì có nút **Huỷ tải**. Tệp bộ cài bị khoá (không ai ghi / xoá / đổi tên được) từ lúc so với dữ liệu đã kiểm chữ ký tới khi nó chạy (`core/installer.rs`).
4. **Cài đặt → Thông tin**: công tắc "Tự kiểm tra bản mới", dòng "Kiểm tra bản mới" (trạng thái + nút **Kiểm tra ngay**, kiểm tra tay vẫn báo bản đã Bỏ qua, có nút Cập nhật khi có bản mới). Bản tự build: công tắc bị khoá, ghi "Bản tự build, không tự cập nhật".

## 4. Thiết kế kỹ thuật

### Backend: `src-tauri/src/update.rs`
- Repo và khoá công khai **không ghi trong code**: CI nhúng lúc build bằng `option_env!("FOMEG_UPDATE_REPO")` (= `${{ github.repository }}`) và `option_env!("FOMEG_UPDATE_PUBKEY")` (= variable `TAURI_UPDATER_PUBKEY`). Thiếu một trong hai → `enabled: false`: bản `npm run tauri build` / `tauri dev` trên máy không bao giờ tự cập nhật. `build.rs` có `rerun-if-env-changed` cho cả hai.
- `tauri.conf.json` **bắt buộc** có `plugins.updater` (plugin đòi trường `pubkey`, thiếu là app lỗi lúc mở): `{ "pubkey": "", "windows": { "installMode": "passive" } }`. Khoá thật được đặt lúc chạy qua `Builder::pubkey`.
- Command (async, không chặn webview):

  | Command | Trả về |
  |---|---|
  | `update_info()` | `{ enabled, version, repo }` |
  | `update_check()` | `null` (đã mới nhất) hoặc `{ version, current, notes, date_ms }`. Endpoint `https://github.com/{repo}/releases/latest/download/latest.json`, timeout 30 s. Bản tìm được giữ trong `State<Pending>` để cài đúng bản người dùng đã thấy. |
  | `update_install()` | tải và kiểm chữ ký bằng plugin, rồi `core/installer.rs` chạy bộ cài; sự kiện `update_progress { stage: download\|install, got, total }` tối đa ~7 lần/giây. Thành công: bộ cài đã chạy thì app thoát (không trả về). `update_cancel()` huỷ lúc đang tải. Lỗi: `Err` (đã dịch, `locales/update.yml`), bản đã báo vẫn giữ để thử lại, ghi `util::log_line`. |
- Plugin tự kiểm chữ ký trước khi chạy bộ cài; bộ cài bị tráo / hỏng bị từ chối.

### Frontend
- `src/lib/update.svelte.js` (store `updater`): `info`, `avail`, `checking`, `error`, `lastCheck`, `phase`, `got`, `total`, `hidden`; `init()` (gọi trong `App.svelte`), `check({ manual })`, `later()`, `skip()`, `install()`.
- `src/lib/UpdateDialog.svelte`: popup `.modal.upd` + thanh `.cp-track`/`.cp-fill` (transform, không hoạt ảnh liên tục), tải khi cần (`App.svelte`). Nút Cập nhật ở trang khác gọi `updater.open()`.
- Chữ: `src/lib/i18n/{vi,en}/update.js`. Tuỳ chọn: `prefs.updateAuto` (`ui:updateAuto`). Mock (`mock-v2.js`) giả lập bản 0.3.1 + tiến trình tải.

### Version: một nguồn duy nhất
- `package.json` là nguồn. `tauri.conf.json` có `"version": "../package.json"`, giao diện đọc qua `src/lib/version.js` (import từ package.json).
- `npm run bump <x.y.z|patch|minor|major>` (`scripts/bump.mjs`) đổi package.json + package-lock.json + version của 2 crate Rust + Cargo.lock chung của workspace (giữ CRLF), và từ chối version không lớn hơn bản hiện tại (người dùng chỉ nhận bản lớn hơn). So theo thứ tự SemVer (`0.4.0-beta.1` < `0.4.0-beta.2` < `0.4.0`); từ bản thử, `patch` ra bản chính thức cùng số. Một tệp sai dạng thì chưa tệp nào bị sửa; ngày trong changelog là ngày theo giờ máy.

### Cấu hình phát hành: `src-tauri/tauri.release.conf.json`
Build trên máy giữ nguyên (exe portable, `bundle.active: false`). CI thêm `--config src-tauri/tauri.release.conf.json`: NSIS, `installMode: perMachine`. Không có `createUpdaterArtifacts`: bộ cài được ký riêng ở job `publish`.
- **Vì sao perMachine (Program Files)**: app có thể được mở lại bằng quyền Admin; exe trong `%LOCALAPPDATA%` thì chương trình thường nào cũng ghi đè được rồi chờ bạn mở bằng Admin (leo thang quyền). Program Files chỉ Admin sửa được.
- `productName` của bộ cài dùng dấu nháy cong `’` ("Vietnamese’s Ultimate W App"): script NSIS của Tauri đặt đường dẫn shortcut trong dấu nháy đơn, dấu `'` thường làm makensis lỗi ("macro NSISCOMCALL requires 4 parameter(s), passed 9"). Tên cửa sổ vẫn là tên gốc (`app.windows[].title`).
- `mainBinaryName: fomeg-windows-app` giữ tên exe sau khi cài (named pipe của MCP kiểm tra tên tiến trình này).
- Bộ cài có tiếng Anh và tiếng Việt, theo ngôn ngữ hiển thị của Windows (`languages`, tiếng Anh đứng đầu là ngôn ngữ dự phòng). Chữ riêng của app nằm trong `hooks.nsh` (`LangString`, đủ 2 ngôn ngữ).
- `windows/hooks.nsh` (`installerHooks`):
  - Chỉ nhận thư mục trong Program Files: trang chọn thư mục khoá nút Cài đặt, thư mục nhớ từ bản cũ nằm ngoài thì về mặc định, `/S /D=` nằm ngoài thì từ chối. Riêng cập nhật trong app (`/UPDATE`) cài đè đúng chỗ cũ, app nhắc ở Cài đặt → Thông tin.
  - Đổi thư mục mà không gỡ bản cũ: xoá exe cũ, chuyển shortcut và mục "Chạy app cùng Windows".
  - Gỡ thật: xoá mục đó và chương trình MCP. Bộ cài mới gọi bộ gỡ cũ (`$EXEDIR = $INSTDIR`) thì giữ. Tích ô xoá dữ liệu: xoá `%LOCALAPPDATA%\fomeg-windows-app`, thư mục WebView2 và khoá registry (giữ khoá `Disabled` khi còn mục). Dùng `rd /s /q` vì `RMDir /r` của NSIS đi theo liên kết thư mục.
  - Cập nhật không thành: mở lại bản đang có bằng quyền thường.
- Ký: `npx tauri signer sign --app-version <version> <setup.exe>` ra tệp `.sig`. `scripts/latest-json.mjs` viết `latest.json` và **tự kiểm chữ ký bằng variable `TAURI_UPDATER_PUBKEY`** (khoá nhúng trong app): ký nhầm khoá, tệp đã đổi hoặc chữ ký không ghi đúng version thì dừng trước khi tạo Release. Test: `tests/js/release.test.mjs`.
- Chỉ kiểm bộ cài có biên dịch được không (không ký, ~10 giây, cần sẵn `target\debug\fomeg-windows-app.exe`): `npx tauri bundle --debug --bundles nsis --config src-tauri/tauri.release.conf.json`.
- Thử bộ cài trên máy: `npm run build:setup` (không cần khoá ký; bản này không có repo nhúng nên không tự cập nhật).
- Cache của `ci.yml` (job phát hành không dùng cache): chỉ lần chạy trên `main` lưu cache Rust (PR đọc được cache của main, cache tạo trong PR thì PR khác không dùng được). Lần đầu sau khi đổi đường dẫn cache (vd. chuyển sang workspace) build từ đầu ~10 phút, các lần sau chỉ biên dịch lại crate của app.

## 5. Việc bạn tự làm một lần

1. **Tạo khoá ký cập nhật** trên máy bạn (PowerShell):
   ```powershell
   npx tauri signer generate -w "$env:USERPROFILE\.tauri\fomeg-updater.key"
   ```
   Đặt mật khẩu khi được hỏi. Ra hai tệp: `fomeg-updater.key` (**bí mật**) và `fomeg-updater.key.pub` (công khai).
2. **GitHub → repo → Settings → Secrets and variables → Actions**:
   - tab **Secrets**: `TAURI_SIGNING_PRIVATE_KEY` = toàn bộ nội dung tệp `.key`; `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` = mật khẩu.
   - tab **Variables**: `TAURI_UPDATER_PUBKEY` = toàn bộ nội dung tệp `.key.pub`.
   Thiếu thứ nào thì lần chạy dừng và báo rõ thiếu gì.
   - (Nên) **Settings → Environments → `release`** (GitHub tự tạo ở lần phát hành đầu tiên, hoặc bấm New environment): *Deployment branches and tags* → *Selected branches* → `main`; thêm 2 secret ở trên vào **Environment secrets** rồi xoá chúng ở tab Secrets của repo. Khi đó chỉ job `publish` chạy từ `main` đọc được khoá. Muốn tự bấm duyệt mỗi lần phát hành: bật *Required reviewers*. Chưa làm bước này thì mọi thứ vẫn chạy với secret của repo.
3. Nếu job Release báo lỗi 403 khi tạo Release: **Settings → Actions → General → Workflow permissions** → *Read and write permissions*.
4. **Sao lưu tệp `.key` và mật khẩu** ở chỗ an toàn (password manager). Mất khoá = các bản đã cài không nhận cập nhật được nữa, người dùng phải tự tải lại bộ cài. Không bao giờ commit tệp `.key` (`.gitignore` đã chặn `*.key`).
5. (Nên) bật branch protection cho `main` như mục 2.
6. Repo nên **public**: Actions miễn phí và người dùng tải được bộ cài / `latest.json` không cần đăng nhập. Repo private thì app không đọc được Release.

## 6. Mỗi lần ra bản mới

```powershell
git switch dev
npm run bump patch            # 0.3.0 -> 0.3.1 (hoặc: npm run bump 0.4.0); [Unreleased] của 2 changelog -> [0.3.1]
# kiểm tra / viết mục [0.3.1] trong CHANGELOG.vi.md + CHANGELOG.md (skill /changelog), xem trước: npm run notes
git commit -am "chore: release v0.3.1"
git push
# mở PR dev -> main, chờ CI xanh, merge
```
CI build rồi tạo Release `v0.3.1`. Người dùng thấy thông báo ở lần kiểm tra tiếp theo (lúc mở app, hoặc trong vòng 6 giờ).

**Có gì mới / changelog** (Keep a Changelog, hai tệp cùng cấu trúc): `CHANGELOG.vi.md` (Thêm mới / Thay đổi / Sửa lỗi…) và `CHANGELOG.md` (Added / Changed / Fixed…). Thay đổi người dùng thấy được ghi ngay vào `## [Unreleased]` của cả hai tệp, khoảng 25 dòng mỗi bản, lỗi nhỏ gộp theo trang; `npm run bump` đổi thành version. `scripts/release-notes.mjs` ghép nội dung Release: tiếng Việt ở trên, tiếng Anh ở dưới (dấu `<!-- vi -->` / `<!-- en -->` / `<!-- end -->`, GitHub không hiện), rồi phần Cài đặt; `release.yml` tải thêm `<setup>.exe.sha256` và điền dòng SHA-256. Mục trống thì nhóm các commit `feat:` / `perf:` / `fix:` kể từ tag trước. Trong app: thanh cập nhật chỉ hiện phần đúng ngôn ngữ; trang **Có gì mới** (nút cuối thanh bên) đọc tệp của ngôn ngữ đang chọn (nhúng lúc build); lần mở đầu tiên sau khi cập nhật có toast "Đã cập nhật lên vX" với 3 dòng đầu.

## 7. Hạn chế đã biết

- **SmartScreen**: lần tải `setup.exe` đầu tiên bằng trình duyệt bị cảnh báo "Unknown publisher" vì chưa có chữ ký Authenticode (chữ ký minisign chỉ dùng cho updater). Các lần cập nhật trong app tải trực tiếp nên thường không bị. Muốn hết hẳn: Azure Trusted Signing hoặc SignPath (miễn phí cho mã nguồn mở), cấu hình `bundle.windows.signCommand` trong `tauri.release.conf.json`.
- **UAC khi cập nhật**: bộ cài ghi vào Program Files nên mỗi lần cập nhật Windows hỏi một lần.
- **Bản portable / tự build** không tự cập nhật; người dùng bản cũ (`quanlykhoidong.exe`) cài `setup.exe` một lần, dữ liệu được `core/migrate.rs` chuyển sang tên mới.
- **Chống hạ version**: `plugins.updater.requireSignedVersion` đã bật, nên app từ chối bản cập nhật mà chữ ký không ghi version hoặc ghi khác `latest.json`. Ký tay thì phải có `--app-version`.

## 8. Cách kiểm tra lần đầu

1. Làm mục 5, rồi phát hành `0.3.1` theo mục 6. Kiểm tra Release có `…_x64-setup.exe`, `.sig`, `latest.json`.
2. Cài `0.3.1` bằng setup.exe. Mở Cài đặt → Thông tin: phải thấy công tắc "Tự kiểm tra bản mới" (không bị khoá) và "Đã là bản mới nhất" sau khi bấm Kiểm tra ngay.
3. Phát hành `0.3.2`. Mở `0.3.1`: popup hiện → thử **Để sau** (mở lại app thì báo lại), **Bỏ qua bản này**, **Kiểm tra ngay** (vẫn báo), **Cập nhật** (tải, cài, mở lại, đúng `0.3.2` ở thanh trạng thái).
4. Tắt mạng rồi Kiểm tra ngay: phải có thông báo lỗi dễ hiểu, app không treo.
