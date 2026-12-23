# Vietnamese's Ultimate W App

Một app hệ thống cho Windows gom nhiều việc vào một chỗ. Bạn xem và tắt được mọi thứ tự chạy cùng máy, quản lý dịch vụ, tiến trình, cổng mạng, ứng dụng đã cài và biến môi trường. App cũng cho biết cái gì đang chiếm ổ cứng và dọn rác theo từng ứng dụng. Đi kèm là một trợ lý AI đọc được tình trạng máy và đề xuất cách sửa, nhưng chỉ làm khi bạn đã xem lại và đồng ý. Phần lõi viết bằng Rust, gọi thẳng Windows API (không qua PowerShell). Giao diện chạy trên WebView2 có sẵn của Windows, có tiếng Việt (mặc định) và tiếng Anh.

**[Tải về bản mới nhất](https://github.com/FomeG/FomegWindowsApp/releases/latest)** · [Làm được gì](#làm-được-gì) · [Từng trang](#từng-trang) · [Trợ lý AI](#trợ-lý-ai) · [Cài đặt và cập nhật](#cài-đặt-và-cập-nhật) · [Câu hỏi thường gặp](#câu-hỏi-thường-gặp)

<!-- ảnh: screenshots/tong-quan.png – trang Tổng quan với bố cục widget mặc định, chủ đề tối -->

## Làm được gì

- **Khởi động gọn gàng.** Một bảng gom mọi thứ tự chạy cùng Windows: Registry Run, RunOnce / Policy, thư mục Startup, Scheduled Task, dịch vụ và app Store (MSIX). Mỗi mục hiện RAM thật đang dùng, bật / tắt bằng một công tắc.
- **Tiến trình, hiệu năng, dịch vụ như Task Manager, nhưng gọn hơn.** Xem CPU, RAM, đĩa, GPU của từng tiến trình. Có biểu đồ CPU, bộ nhớ, đĩa, mạng, GPU và pin. Dịch vụ thì chạy / dừng hoặc đổi kiểu khởi động.
- **Biết ổ cứng đầy vì đâu.** Cây dung lượng hiện dần trong lúc quét. Khi quét cả một ổ NTFS, app đọc thẳng bảng tệp (MFT): trên máy thử, ổ C với 1,8 triệu tệp xong trong 3–5 giây thay vì khoảng 40 giây.
- **Dọn rác theo từng ứng dụng.** App tìm tệp tạm, cache, log và báo cáo lỗi của Windows và của từng app, rồi gộp theo tên và icon thật. Bạn xem trước từng thư mục rồi mới dọn.
- **Gỡ ứng dụng sạch hơn.** Danh sách ứng dụng (cả app Store) có dung lượng đo thật và ngày "Dùng lần cuối". App gỡ bằng trình gỡ của chính ứng dụng, sau đó cho bạn chọn thư mục còn sót để dọn.
- **Cổng mạng dễ hiểu.** Biết cổng nào đang mở, chương trình nào giữ, mở cho mọi mạng hay chỉ máy này. Giải phóng cổng bị chiếm ("address already in use") chỉ một bước.
- **Sửa biến môi trường an toàn.** Path được tách từng mục, mục không còn tồn tại hay bị trùng được đánh dấu. Mọi thay đổi đều hoàn tác được.
- **Trợ lý AI** dùng Anthropic, OpenAI hoặc dịch vụ tương thích OpenAI. Trợ lý tự tra cứu máy bằng công cụ chỉ đọc rồi đề xuất việc nên làm. Bạn xem lại, tích chọn, rồi mới áp dụng.
- **Máy chủ MCP chỉ đọc** cho Claude Code, Codex, Cursor, VS Code… xem máy này.
- **Nhẹ.** App không dùng thư viện UI hay biểu đồ. Khi cửa sổ ẩn thì gần như không làm gì. Tự cập nhật qua GitHub Releases, nhưng không bao giờ cài khi bạn chưa bấm.

## Từng trang

Thanh bên có hai nhóm: **Giám sát** (Tổng quan, Tiến trình, Hiệu năng) và **Hệ thống** (Ứng dụng, Khởi động, Dịch vụ, Cổng, Ổ cứng, Dọn dẹp, Biến môi trường). Cuối thanh bên là **Trợ lý AI**, **Cài đặt** và **Có gì mới**.

| Trang | Dùng để |
| --- | --- |
| [Tổng quan](#tổng-quan) | Xem nhanh tình trạng máy và thao tác ngay bằng các widget tự sắp xếp |
| [Tiến trình](#tiến-trình) | Xem và kết thúc tiến trình, kiểu Task Manager |
| [Hiệu năng](#hiệu-năng) | Biểu đồ CPU, bộ nhớ, đĩa, mạng, GPU, pin, xem tới 6 giờ |
| [Ứng dụng](#ứng-dụng) | Ứng dụng đã cài, dung lượng thật, lần dùng cuối, gỡ cài đặt, phần còn sót |
| [Khởi động](#khởi-động) | Mọi thứ tự chạy cùng Windows, bật / tắt từng mục |
| [Dịch vụ](#dịch-vụ) | Chạy / dừng dịch vụ, đổi kiểu khởi động |
| [Cổng](#cổng) | Cổng đang mở, ai giữ, giải phóng cổng |
| [Ổ cứng](#ổ-cứng) | Thư mục và tệp nào chiếm dung lượng |
| [Dọn dẹp](#dọn-dẹp) | Tệp tạm, cache, log, báo cáo lỗi của Windows và từng app |
| [Biến môi trường](#biến-môi-trường) | Xem, sửa, dọn Path và các biến khác, có hoàn tác |
| [Có gì mới](#có-gì-mới) | Nhật ký thay đổi của từng phiên bản |
| [Cài đặt](#cài-đặt) | Giao diện, hiệu năng, trợ lý AI, MCP, phím tắt, nhật ký, thông tin máy |

**Dùng chung ở mọi trang dạng bảng:**

- Ô tìm kiếm (Ctrl+F, gõ có dấu hay không dấu đều được), tab lọc có số đếm. Cột kéo đổi được độ rộng, bấm tiêu đề cột để sắp xếp.
- Bấm một dòng để xem chi tiết ở ngăn bên phải. Ctrl / Shift + bấm để chọn nhiều dòng. Chuột phải (hoặc phím Menu, Shift+F10) mở menu thao tác.
- Không chọn dòng nào thì ngăn bên phải hiện phần tổng quan của trang: con số chính, phân loại, mục nặng nhất.
- F5 (hoặc Ctrl+R) để làm mới trang đang mở. Thanh trạng thái ở đáy cho chọn chu kỳ cập nhật 0,5 / 1 / 2 / 5 giây hoặc Tạm dừng.

### Tổng quan

- Lưới widget tự sắp: **Tài nguyên máy**, **Dọn nhanh**, **Ổ đĩa**, **Hỏi trợ lý AI**, **Khởi động tốn RAM nhất**, **Tiến trình tốn RAM nhất**, **Khởi động & dịch vụ**, **Path**, **Cổng đang mở**, **Lối tắt**.
- Bấm **Tuỳ chỉnh** để kéo widget đổi chỗ. Nút ở góc mỗi widget để đổi cỡ (Nhỏ / Vừa / Rộng) hoặc bỏ widget. Thêm widget từ thanh **Thêm widget**. **Về mặc định** đưa trang về bố cục ban đầu. Làm được bằng bàn phím (Tab, phím mũi tên, Delete), thay đổi được lưu ngay.
- **Dọn nhanh…** quét các mục an toàn rồi mở danh sách kèm dung lượng. App chọn sẵn những mục mà trang Dọn dẹp cũng chọn sẵn, và chỉ xoá sau khi bạn xác nhận.
- **Lối tắt** là các nút bạn tự chọn. Nút có thể mở một trang, một công cụ của Windows (Services, Task Scheduler, thư mục Startup) hoặc làm một thao tác hay dùng (Quét lại khởi động, Mở trợ lý AI).
- Widget không tự quét và không hỏi liên tục. Mỗi widget chỉ đọc dữ liệu app đã có, hoặc đọc một lần khi hiện ra.

<!-- ảnh: screenshots/tong-quan-tuy-chinh.png – Tổng quan đang ở chế độ Tuỳ chỉnh: thanh "Thêm widget", nút đổi cỡ / bỏ ở góc widget, một widget đang được kéo -->

### Tiến trình

- Ba kiểu xem: **Nhóm** (Ứng dụng / Tiến trình nền / Tiến trình Windows), **Danh sách** và **Cây**. Mỗi dòng có icon thật của app.
- Cột chọn được: CPU, bộ nhớ, đĩa, GPU, luồng, handle, thời gian chạy, người dùng, nhà phát hành, dòng lệnh.
- Lọc nhanh: CPU cao, RAM cao, Khởi động trong 5 phút, Ẩn tiến trình hệ thống. Nút **Tạm dừng cập nhật** giữ số liệu đứng yên để dễ đọc.
- Menu chuột phải có:
  - **Kết thúc tác vụ**: chương trình có cửa sổ được yêu cầu đóng trước để bạn kịp lưu; sau 5 giây chưa đóng thì app hỏi có kết thúc ngay không. **Kết thúc ngay** (Shift + Delete) thì không chờ. Cả nhóm hoặc cả cây được kết thúc trong một lượt.
  - **Kết thúc cây tiến trình**, **Khởi động lại**, **Mở vị trí tệp**, **Thuộc tính**, **Đặt độ ưu tiên**.
  - Sao chép tên / đường dẫn / dòng lệnh, và **Hỏi AI về tiến trình này**.
- Ngăn chi tiết có biểu đồ CPU, RAM, đĩa và GPU của riêng tiến trình đó.

<!-- ảnh: screenshots/tien-trinh.png – trang Tiến trình kiểu xem Nhóm, ngăn chi tiết đang mở một tiến trình (có biểu đồ) -->

### Hiệu năng

- Biểu đồ chi tiết cho:
  - CPU: biểu đồ tổng hoặc từng CPU logic.
  - Bộ nhớ: thành phần bộ nhớ, đã cam kết, thanh RAM.
  - Từng đĩa và từng card mạng.
  - Từng GPU: các engine đo cùng cách với Task Manager, kèm bộ nhớ GPU.
  - Pin, trên máy có pin.
- Chọn xem 1, 2, 5, 15 phút, 1 giờ, 3 giờ hoặc 6 giờ gần nhất, tới độ dài lịch sử đã chọn ở **Cài đặt → Cập nhật & hiệu năng** (15 phút – 6 giờ, mặc định 1 giờ; mỗi lựa chọn ghi kèm RAM ước tính). App giữ lịch sử cả khi cửa sổ ẩn (xem [Nhẹ và nhanh](#nhẹ-và-nhanh)); 15 phút gần nhất giữ từng mẫu, phần cũ hơn gộp mỗi 5 giây và giữ giá trị cao nhất nên các đỉnh ngắn vẫn hiện.

<!-- ảnh: screenshots/hieu-nang.png – trang Hiệu năng đang xem CPU (biểu đồ từng CPU logic) -->

### Ứng dụng

- Liệt kê mọi ứng dụng đã cài giống Settings → Installed apps của Windows, cả app Microsoft Store.
- Cột **Dung lượng** là kích thước đo thật của thư mục cài đặt. Số có dấu "≈" là số do trình cài tự khai báo.
- Cột **Dùng lần cuối** lấy từ dấu vết Windows đã ghi lại (BAM, Prefetch, UserAssist). Đây chỉ là gợi ý: chương trình chạy nền cũng được tính là có dùng.
- Các tab: **Tất cả**, **Mới cài**, **Lâu không dùng** (mặc định là quá 90 ngày, đổi được trong Cài đặt) và **Còn sót lại**.
- Nút "…" ở mỗi dòng (hoặc chuột phải) có: **Sửa đổi**, **Gỡ cài đặt**, **Mở thư mục cài đặt**, **Mở trong Registry**, **Sao chép lệnh gỡ**, **Hỏi trợ lý AI về ứng dụng này**.
- **Gỡ cài đặt** hoạt động như sau:
  - App chạy đúng trình gỡ của ứng dụng (gói MSI thì dùng `MsiExec /X`) và theo dõi tới khi gỡ xong thật.
  - Popup gỡ liệt kê thư mục liên quan (AppData, ProgramData…) để bạn tích chọn. Các thư mục này chỉ được dọn khi ứng dụng đã gỡ xong: mặc định vào Thùng rác, hoặc xoá vĩnh viễn nếu bạn tích ô "Xoá vĩnh viễn (không qua Thùng rác)". Ô này lấy giá trị đầu từ **Cài đặt → Các trang → Dọn thư mục liên quan sau khi gỡ** và đổi được cho từng lần.
  - Thư mục mà ứng dụng khác cũng dùng không bao giờ được chọn sẵn. Thư mục cài đặt mà ứng dụng khai là thư mục chung (AppData, Program Files, Documents…) hoặc có ứng dụng khác cài bên trong (vd. thư viện game) không tích được.
- Tab **Còn sót lại** cho thấy thư mục của ứng dụng đã gỡ, dữ liệu app Store không còn app đi kèm, và gói Store không còn tài khoản nào dùng (gói tài khoản khác đang dùng thì chỉ hiện để biết). Nút **Dọn** hỏi lại trước, với cùng ô "Xoá vĩnh viễn" như popup gỡ (gói Store luôn do Windows gỡ).

<!-- ảnh: screenshots/ung-dung.png – trang Ứng dụng với cột Dung lượng / Dùng lần cuối, menu "…" đang mở -->
<!-- ảnh: screenshots/go-cai-dat.png – popup Gỡ cài đặt với danh sách thư mục liên quan -->

### Khởi động

- Một bảng cho mọi nguồn: Registry Run, RunOnce / Policy (ẩn), Thư mục Startup, Scheduled Task, Dịch vụ và App Store (MSIX). Bảng có phạm vi, nguồn, nhà phát hành, lệnh và RAM đang dùng.
- Mặc định bảng chỉ hiện Registry Run và Thư mục Startup, như Task Manager. Dùng các chip **Nguồn:** để xem thêm, **Mọi nguồn** để hiện hết, **Về mặc định** để quay lại. Có thêm tuỳ chọn "Hiện mục của Microsoft" và "Chỉ đang chạy".
- Bật / tắt từng mục bằng công tắc, hoặc chọn nhiều mục để làm cùng lúc. Cách tắt theo kiểu của Windows nên bật lại được:
  - Registry Run và thư mục Startup dùng khoá StartupApproved, giống Task Manager.
  - RunOnce / Policy được cất vào khoá sao lưu của app.
  - Scheduled Task bị vô hiệu hoá.
  - Dịch vụ được chuyển sang Thủ công.
- Ngăn chi tiết hiện RAM trực tiếp kèm biểu đồ 2 phút, vị trí thật (khoá Registry, tệp lối tắt, đường dẫn task) và lệnh đầy đủ. Có các nút **Mở vị trí**, **Xem trong Tiến trình**, **Hỏi trợ lý AI**.

<!-- ảnh: screenshots/khoi-dong.png – trang Khởi động với chip Nguồn, cột RAM và ngăn chi tiết một mục -->

### Dịch vụ

- Mọi dịch vụ Windows với trạng thái, kiểu khởi động, tài khoản, đường dẫn và RAM. Lọc được theo kiểu khởi động hoặc "Chỉ bên thứ ba".
- Chạy / dừng bằng một cú bấm. Đổi kiểu khởi động giữa **Tự động**, **Tự động (trễ)**, **Thủ công** và **Đã tắt**. "Tắt hẳn" luôn hỏi lại, và app khuyên dùng "Thủ công" nếu bạn không chắc.
- Các dịch vụ quan trọng của Windows được bảo vệ: app không cho dừng, không cho chuyển sang Thủ công hay Đã tắt.
- Nút **Mở Services** mở `services.msc` của Windows.

<!-- ảnh: screenshots/dich-vu.png – trang Dịch vụ, lọc "Chỉ bên thứ ba", menu đổi kiểu khởi động đang mở -->

### Cổng

- Liệt kê cổng TCP đang nghe và cổng UDP đang mở. Mỗi cổng có chương trình đang giữ (kèm CPU, RAM), số kết nối và mức **Truy cập**: Chỉ máy này / Một mạng / Mọi mạng.
- Cột **Được biết là** nhận ra các cổng quen thuộc: máy chủ dev, cơ sở dữ liệu, cache, container… Thẻ **Công cụ lập trình & máy chủ** cho biết cổng nào đang dùng, cổng nào trống, và cho bạn theo dõi thêm cổng của riêng mình.
- Ô **Giải phóng cổng:** gõ số cổng, app kết thúc chương trình đang giữ cổng đó.
  - App chặn những trường hợp không nên làm: cổng do Windows tự phục vụ, tiến trình chứa dịch vụ Windows, tiến trình hệ thống quan trọng.
  - App cảnh báo khi cổng được chuyển tiếp từ WSL hoặc Docker.
- Trang tự làm mới mỗi 2 giây, nhưng chỉ khi đang mở. Nút **Hỏi AI về các cổng** gửi kèm danh sách cổng cho trợ lý.

<!-- ảnh: screenshots/cong.png – trang Cổng với thẻ "Công cụ lập trình & máy chủ" và ô Giải phóng cổng -->

### Ổ cứng

- Chọn ổ, chọn thư mục hoặc dán đường dẫn để quét. Cây thư mục hiện dần trong lúc quét và sắp theo dung lượng. Có thêm cột "Trên đĩa", số tệp, % thư mục cha và ngày sửa.
- Quét gốc một ổ NTFS:
  - App đọc thẳng bảng tệp (MFT), có thanh tiến độ.
  - Tệp có nhiều tên (hard link) chỉ tính một lần, nên tổng khớp với dung lượng đã dùng của ổ.
- Ổ không phải NTFS, app không có quyền Admin, hoặc khi chỉ quét một thư mục (trừ thư mục rất lớn như `C:\Users`) thì app liệt kê từng thư mục bằng nhiều luồng.
- Thẻ **Tệp lớn nhất** kể 200 tệp chiếm nhiều chỗ nhất trên đĩa, ở bất kỳ thư mục nào trong phần đã quét. Tệp của Windows (pagefile.sys, hiberfil.sys…) có nhãn riêng và không xoá được.
- Chuột phải mở menu của Windows, có thêm **Quét thư mục này**, **Đo lại thư mục này**, **Hỏi trợ lý AI về thư mục này** và **Sao chép đường dẫn**. Cửa sổ có quyền Admin dùng menu riêng của app, vì menu của Windows chạy lệnh của các chương trình khác.
- Phím Delete xoá vào Thùng rác, Shift+Delete xoá vĩnh viễn. Cả hai đều hỏi lại trước khi xoá.
- Xoá xong, dung lượng và dung lượng trống cập nhật ngay, không cần quét lại.
- App không đi theo junction / symlink (tránh đếm trùng), không cho xoá gốc ổ hay thư mục hệ thống, và không đụng tới ổ mạng khi liệt kê ổ.

<!-- ảnh: screenshots/o-cung.png – trang Ổ cứng sau khi quét ổ C: cây thư mục, dòng trạng thái "Quét xong trong …" -->

### Dọn dẹp

- App tìm ở các chỗ cố định: Temp của người dùng và của Windows, báo cáo lỗi Windows, tệp dump, bản tải của Windows Update, Delivery Optimization, cache shader, INetCache, Thùng rác.
- App tìm thêm cache, log và báo cáo lỗi (Crashpad…) của từng ứng dụng trong AppData và trong các thư mục chấm (`.xxx`) ở thư mục người dùng. App không bao giờ tìm trong Documents, Desktop hay thư mục dự án.
- Kết quả gộp theo ứng dụng, kèm tên và icon thật của app đã cài. Các tab: **Tệp tạm**, **Hệ thống**, **Ứng dụng**, **Lập trình** (npm, pip, .bun…), **Khác**. Mỗi mục có mức **An toàn** hoặc **Cân nhắc**.
- Ngăn chi tiết của mỗi ứng dụng là một cây Cache / Log / Báo cáo lỗi chia tới từng thư mục:
  - Tích cả một loại, hoặc từng thư mục.
  - Mở một thư mục để xem các tệp lớn nhất bên trong.
  - Bấm **Dọn phần đã chọn** ở đáy.
- Những gì được giữ lại:
  - Với tuỳ chọn **Giữ tệp mới (< 24 giờ)**, app không xoá tệp sửa trong 24 giờ qua.
  - Tệp đang được dùng tự được bỏ qua.
  - Thư mục log chỉ được dọn khi bên trong toàn là tệp log.
  - Thư mục gốc được giữ, app chỉ xoá nội dung bên trong.
- Bản Windows cũ và tệp cập nhật lớn thì dọn trong Windows: bấm **Mở trang Lưu trữ** để tới đúng trang đó của Cài đặt Windows.
- **Dọn = xoá vĩnh viễn** (không qua Thùng rác) và luôn hỏi xác nhận trước. Trong lúc dọn, một dòng tiến độ hiện số tệp, dung lượng đã giải phóng và thời gian còn lại.

<!-- ảnh: screenshots/don-dep.png – trang Dọn dẹp tab Ứng dụng, ngăn chi tiết với cây Cache / Log / Báo cáo lỗi -->

### Biến môi trường

- Biến người dùng và biến hệ thống nằm chung một bảng. Các tab: **Tất cả**, **Người dùng**, **Hệ thống**, **Cần xem**. Có tuỳ chọn "Hiện giá trị mở rộng" để thay `%USERPROFILE%`… bằng đường dẫn thật.
- Path và các biến dạng danh sách được tách từng mục. Mục được đánh dấu khi không còn tồn tại, bị trùng, hoặc thừa vì đã có trong Path hệ thống.
- Sửa ngay trong ngăn chi tiết: bấm một mục để sửa, đưa lên / xuống, thêm mới hoặc **Chọn…** một thư mục, **Bỏ các mục này**. Thay đổi chỉ ghi vào Windows khi bạn bấm **Lưu**, và hoàn tác được ở **Thay đổi gần đây**.
- Biến có tên giống khoá / mật khẩu (KEY, TOKEN, PASSWORD…) bị che giá trị cho tới khi bạn bấm **Hiện**. Trợ lý AI không bao giờ thấy các giá trị này.
- App không cho xoá các biến Windows cần (Path, ComSpec, windir, TEMP…) và không cho để trống Path.
- Có nút **Hỏi AI** và **Nhờ AI dọn Path**.

<!-- ảnh: screenshots/bien-moi-truong.png – trang Biến môi trường, ngăn chi tiết đang sửa Path (có mục "không tồn tại" và "trùng") -->

### Có gì mới

- Nhật ký thay đổi của từng phiên bản, theo ngôn ngữ đang chọn.
- Khi có bản mới chưa cài, ghi chú của bản đó nằm trên cùng, kèm nút Cập nhật.
- Lần mở đầu tiên sau khi cập nhật, app hiện vài thay đổi chính.

### Cài đặt

Các nhóm cài đặt:

- **Giao diện**: chủ đề Tối / Sáng, cỡ chữ và giao diện (90–150 %), ngôn ngữ, thu gọn thanh bên, độ rộng panel trợ lý.
- **Cập nhật & hiệu năng**: chu kỳ cập nhật số liệu, app làm gì khi cửa sổ ẩn, giữ lịch sử hiệu năng bao lâu (15 phút – 6 giờ, kèm RAM ước tính), có tự đo dung lượng thật ở trang Ứng dụng hay không.
- **Các trang**: nguồn hiện mặc định ở trang Khởi động, hỏi lại trước khi kết thúc tiến trình, ngưỡng "Lâu không dùng", cách dọn thư mục liên quan sau khi gỡ (Chuyển vào Thùng rác hoặc Xoá vĩnh viễn).
- **Trợ lý AI**: nhà cung cấp, khoá, model, mức suy nghĩ, những gì trợ lý được xem.
- **Agent (MCP)**: hướng dẫn nối MCP cho từng ứng dụng AI.
- **Windows**: tuỳ chọn "Tự mở lại app sau khi khởi động lại" của Windows, thu xuống khay hệ thống khi đóng cửa sổ, mở lại app bằng quyền Admin, và chạy app cùng Windows (mở ẩn ở khay khi đăng nhập).
- **Phím tắt**: danh sách phím tắt dùng được trong app.
- **Nhật ký**: mở tệp log, đổi thư mục lưu log.
- **Thông tin**: phiên bản, tự kiểm tra bản mới, thư mục dữ liệu, cấu hình máy chi tiết (có nút "Sao chép tất cả").

**Khay hệ thống:** bấm nút đóng (X) thì app ẩn xuống khay cạnh đồng hồ và vẫn chạy nền. Bấm vào icon để mở lại cửa sổ; chuột phải vào icon → **Thoát** để tắt hẳn. Nếu muốn nút đóng thoát app như thường, tắt tuỳ chọn "Thu xuống khay hệ thống khi đóng cửa sổ" ở **Cài đặt → Windows**. Mở app lần nữa khi nó đang chạy sẽ hiện lại cửa sổ đang có, không mở thêm bản thứ hai.

**Chạy cùng Windows:** bật "Chạy app cùng Windows" ở **Cài đặt → Windows** thì mỗi lần bạn đăng nhập, app tự mở và nằm ở khay hệ thống, không hiện cửa sổ; bấm icon khay để mở. Chưa mở cửa sổ thì app chưa vẽ giao diện, chưa quét gì. Đó là mục `fomeg-windows-app` trong khoá Run của tài khoản (thấy ở trang Khởi động và Task Manager, tắt được ở cả hai nơi); tắt tuỳ chọn hoặc gỡ app là mục bị xoá. Cập nhật hay chạy bộ cài mới đè lên thì tuỳ chọn giữ nguyên.

**Quyền Admin:** app mở bằng quyền thường. Khi cần đổi dịch vụ, mục khởi động của cả máy, biến hệ thống hay quét cả ổ nhanh, bấm **Mở lại bằng quyền Admin** ở thanh trạng thái, ở dòng đếm của trang hoặc trong thông báo lỗi: Windows hỏi UAC rồi app mở lại ở đúng trang đang xem. Lúc đó tiêu đề cửa sổ ghi "Quản trị viên", và đóng cửa sổ là thoát hẳn.

## Trợ lý AI

Mở trợ lý bằng **Ctrl+J** ở bất kỳ trang nào. Bạn cũng có thể bấm nút **Hỏi AI** của từng trang. Nút này gửi kèm dữ liệu của trang (kết quả quét ổ đĩa, danh sách cổng, kết quả dọn dẹp…), và dữ liệu không đổi thì không bị gửi lại.

- **Ba nhà cung cấp**, mỗi lúc dùng một cái, mỗi cái nhớ khoá và model riêng:
  - **Anthropic (Claude)**.
  - **OpenAI**.
  - **Tùy chỉnh (OpenAI-compatible)**: mọi dịch vụ tương thích OpenAI (LM Studio, Ollama, OpenRouter, proxy…). Cần nhập Base URL, API key không bắt buộc.

  Bấm **Tải danh sách model** để chọn model, và **Kiểm tra kết nối** để thử khoá / địa chỉ.
- **Tự tra cứu máy.** Trợ lý có 22 công cụ chỉ đọc. Ví dụ: tiến trình, lịch sử hiệu năng (tới 6 giờ), khởi động, dịch vụ, cổng, ổ đĩa, quét một thư mục, ứng dụng đã cài, phần còn sót, kết quả dọn dẹp, biến môi trường, cấu hình máy. Phía trên câu trả lời hiện từng bước "Đang xem / Đã xem …". Tắt được bằng tuỳ chọn "Cho trợ lý tự tra cứu máy".
- **Gửi kèm tình trạng máy** là tuỳ chọn (mặc định tắt): nếu bật, mỗi câu hỏi gửi kèm CPU, RAM, GPU, ổ đĩa, các tiến trình nặng, số mục khởi động và dịch vụ. Khi trợ lý không được tự tra cứu máy thì kèm cả tên các mục khởi động đang bật.
- **Gửi dòng lệnh** (mặc định bật): dòng lệnh của tiến trình, mục khởi động và dịch vụ được gửi sau khi che bí mật. Tắt thì trợ lý và máy chủ MCP chỉ gửi đường dẫn tệp chạy.
- Trợ lý trả lời bằng ngôn ngữ giao diện đang chọn.
- **Giữ cuộc trò chuyện khi đóng app** (mặc định bật): mở lại panel là thấy cuộc trò chuyện đang dở và trợ lý vẫn nhớ nội dung (trợ lý được báo là số liệu máy trong các lượt cũ có thể đã cũ). Nút **Cuộc trò chuyện đã lưu** (biểu tượng đồng hồ) trên đầu panel liệt kê 20 cuộc gần nhất để mở lại hoặc xoá. Tắt ở **Cài đặt → Trợ lý AI**; tắt là xoá các cuộc đã lưu.

**Trợ lý chỉ đề xuất, bạn quyết định.** Khi trợ lý muốn làm gì đó, câu trả lời có một thẻ đề xuất kèm nút "Xem lại và …". Trợ lý đề xuất được các việc sau:

- Xoá tệp / thư mục (mặc định vào Thùng rác, xoá vĩnh viễn là tuỳ chọn riêng).
- Dọn các mục của trang Dọn dẹp.
- Tắt mục khởi động.
- Đổi dịch vụ: Thủ công, Tắt hẳn, Tự động, Tự động (trễ), Dừng, Chạy.
- Kết thúc tiến trình.
- Đóng cổng.
- Sửa biến môi trường.

Bấm nút trên thẻ sẽ mở một popup. App kiểm tra lại từng mục với tình trạng hiện tại của máy. Bạn tích những mục đồng ý (có "Chọn tất cả", Shift + bấm để chọn cả dải), rồi app mới làm. Riêng tiến trình được gộp mỗi ứng dụng một dòng, và tiến trình đã thoát hoặc PID đã đổi chủ thì được bỏ qua. Tuỳ chọn "Xác nhận trước khi làm theo đề xuất" luôn bật và không tắt được. Riêng việc gỡ ứng dụng thì trợ lý chỉ gợi ý, bạn tự bấm Gỡ cài đặt.

**Riêng tư:**

- Khoá API được mã hoá bằng DPAPI của Windows và chỉ lưu trên máy này (`%LOCALAPPDATA%\fomeg-windows-app\ai.json`). Khoá không hiện lại sau khi lưu.
- App gọi thẳng tới nhà cung cấp bạn chọn qua HTTPS, không qua máy chủ trung gian nào.
- Giá trị của biến môi trường trông như bí mật luôn bị che. Mật khẩu / token trong dòng lệnh của tiến trình được che theo các dạng thường gặp trước khi gửi (không chắc bắt được hết).
- Cuộc trò chuyện được lưu mã hoá bằng DPAPI trong `%LOCALAPPDATA%\fomeg-windows-app\chats\` (tối đa 20 cuộc). Phần suy luận nội bộ của model không được lưu; kết quả tra cứu cũ chỉ giữ cho vài lượt cuối. Tắt **Giữ cuộc trò chuyện khi đóng app** để không lưu gì và xoá các cuộc đã lưu. Gỡ cài đặt app chỉ xoá thư mục này khi bạn tích ô xoá dữ liệu.
- Liên kết trong câu trả lời hiện dạng chữ, không bấm được.

<!-- ảnh: screenshots/tro-ly-ai.png – panel Trợ lý AI đang trả lời, có các bước "Đã xem …" và một thẻ đề xuất -->
<!-- ảnh: screenshots/ai-de-xuat.png – popup xem lại đề xuất (ví dụ tắt mục khởi động) với ô tích từng mục -->

## Dùng với agent ngoài (MCP)

App kèm sẵn `fomeg-windows-app-mcp.exe`, một máy chủ MCP **chỉ đọc**. Nó dùng cùng bộ 22 công cụ với trợ lý trong app, nên các agent AI bên ngoài xem được máy này nhưng không thay đổi được gì.

- Máy chủ giao tiếp qua stdio, không mở cổng mạng và không hỏi UAC. Ứng dụng AI tự chạy nó khi cần.
- Mỗi lần mở, app giải nén (hoặc cập nhật) tệp này vào `%LOCALAPPDATA%\fomeg-windows-app\fomeg-windows-app-mcp.exe`.
- Khi app đang mở, máy chủ dùng dữ liệu sống của app (lịch sử hiệu năng, kết quả quét Ổ cứng và Dọn dẹp). Kết nối đi qua một named pipe mà chỉ tài khoản của bạn (và SYSTEM) mở được. Khi app đóng, máy chủ tự đo.
- Vào **Cài đặt → Agent (MCP)** và chọn ứng dụng bạn dùng. App hiện các bước, tệp cấu hình, và lệnh / JSON / TOML đã điền đúng đường dẫn trên máy bạn. Có hướng dẫn cho Claude Code, Claude Desktop, Codex (CLI / tiện ích IDE), Google Antigravity, Gemini CLI, Cursor, VS Code (Copilot) và Windsurf.

Ví dụ với Claude Code (PowerShell):

```powershell
claude mcp add --scope user fomeg-windows-app -- "$env:LOCALAPPDATA\fomeg-windows-app\fomeg-windows-app-mcp.exe"
```

Danh sách công cụ: `system_overview`, `hardware`, `metrics_history`, `list_processes`, `process_report`, `process_tree`, `startup_items`, `services`, `service_details`, `recent_changes`, `ports`, `drives`, `disk_usage`, `largest_files`, `scan_folder`, `folder_files`, `cleanup_report`, `installed_apps`, `app_folders`, `leftovers`, `environment_variables`, `app_info`.

<!-- ảnh: screenshots/cai-dat-mcp.png – Cài đặt → Agent (MCP), đã chọn Claude Code, thấy các bước và lệnh -->

## An toàn

Thay đổi khó đảo ngược hoặc đụng nhiều mục một lúc đều phải qua một bước xác nhận: hộp hỏi lại, hoặc popup xem lại cho bạn tích từng mục. Công tắc của từng mục khởi động và kiểu khởi động của từng dịch vụ thì đổi ngay, bấm lại là trở về như cũ. Ngoài ra app tự từ chối những việc dễ làm hỏng máy:

- **Dịch vụ:** dịch vụ quan trọng của Windows không dừng được và không chuyển được sang Thủ công / Đã tắt.
- **Tiến trình:**
  - Tiến trình hệ thống quan trọng và `svchost` chứa dịch vụ Windows cần để chạy không kết thúc được; tiến trình đang vẽ cửa sổ của app cũng được giữ lại.
  - Ngay trước khi kết thúc, app kiểm tra lại: tiến trình đã thoát hoặc PID đã thuộc chương trình khác thì được bỏ qua.
  - Khởi động lại chỉ kết thúc tiến trình cũ khi tiến trình mới đã sẵn sàng, với đúng dòng lệnh, thư mục làm việc và biến môi trường cũ. Tiến trình chạy trong sandbox bị từ chối, thay vì được chạy lại với quyền cao hơn.
  - Độ ưu tiên "Thời gian thực" luôn hỏi lại.
- **Xoá tệp:**
  - Gốc ổ, thư mục hệ thống (cả bên trong Windows, trừ các chỗ chứa tệp tạm và báo cáo lỗi), hồ sơ của mọi tài khoản và chính các thư mục Documents, Desktop, AppData… không xoá được, kể cả khi viết theo cách khác.
  - Junction / symlink không bao giờ bị đi theo.
  - Trang Dọn dẹp chỉ xoá bên trong các thư mục nó đã quét và giữ lại thư mục gốc. Trang chỉ nhận mục từ lần quét mới nhất, không nhận đường dẫn tuỳ ý.
- **Gỡ ứng dụng:**
  - Thư mục liên quan chỉ được dọn sau khi ứng dụng đã gỡ xong. Mặc định vào Thùng rác; xoá vĩnh viễn chỉ khi ô "Xoá vĩnh viễn" đang được tích lúc bạn xác nhận.
  - Ngay trước khi dọn, app đọc lại danh sách ứng dụng: thư mục mà một ứng dụng đang cài dùng (kể cả vừa được cài lại) được giữ lại.
  - Thư mục dùng chung với ứng dụng khác không được chọn sẵn. Thư mục cài đặt khai là thư mục chung (AppData, Program Files, Documents…) hoặc có ứng dụng khác cài bên trong không tích được.
  - Thư mục trong WindowsApps chỉ được báo cáo, app không xoá tay.
- **Biến môi trường:**
  - Biến Windows cần không xoá được, Path không để trống được, Path hệ thống không được mất System32.
  - Mỗi thay đổi đều có giá trị cũ được lưu lại để hoàn tác (100 thay đổi gần nhất).
- **Thư mục log:** vì app có thể chạy bằng quyền Admin, bạn không chọn được thư mục hệ thống, Program Files hay gốc ổ làm nơi lưu log.
- **Trợ lý AI và MCP** chỉ đọc. Mọi thay đổi đi qua popup xem lại ở trên.
- **Nhật ký:** mọi thay đổi app đã làm (bật / tắt, dịch vụ, dọn dẹp, gỡ cài đặt…) đều được ghi vào tệp log.
- **Cập nhật:** bản cập nhật được kiểm chữ ký trước khi cài. App cài vào Program Files (chỉ Admin sửa được) vì app có thể được mở lại bằng quyền Admin.

## Nhẹ và nhanh

Số đo trên máy thử:

| Việc | Thời gian |
| --- | --- |
| Quét mọi mục khởi động (Registry, thư mục Startup, Scheduled Task, dịch vụ, MSIX) | ~0,4 giây |
| Một lần đo số liệu (CPU từng nhân, bộ nhớ, đĩa, mạng, GPU, mọi tiến trình) | ~5 ms, mặc định mỗi giây một lần |
| Quét cả ổ C (NTFS, 1,81 triệu tệp, 450 nghìn thư mục) bằng MFT | 3,2–5,0 giây, so với 38–41 giây nếu liệt kê từng thư mục; cây dung lượng ~36 MB RAM, tổng lệch dưới 2 % so với dung lượng đã dùng |
| Dọn dẹp: tìm 187 mục (56 ứng dụng) | ~1 giây; đo xong hết, kể cả một cache 1,25 triệu tệp, ~15 giây |
| Dọn dẹp: xoá 20 000 tệp | 2,9 giây (6 luồng), so với 5,8 giây trên 1 luồng |
| Danh sách ứng dụng | ~0,4 giây lần đầu; ~0,5 ms ở các lần sau khi chưa cài / gỡ gì |
| Đọc bảng cổng | ~2 ms |
| Đọc biến môi trường | 1–6 ms |
| Liệt kê ổ đĩa | ~1 ms |

- **Không dùng thư viện UI hay biểu đồ.**
  - Bảng (danh sách ảo) và biểu đồ (canvas, chỉ vẽ lại khi có số liệu mới) đều tự viết. Icon lấy từ font Segoe Fluent Icons có sẵn của Windows.
  - Lúc mở, app chỉ nạp trang Tổng quan: mã giao diện cần nạp khoảng 263 KB thay vì 583 KB. Các trang khác nạp khi dùng lần đầu.
- **Không làm gì khi bạn không nhìn.**
  - Khi cửa sổ ẩn, thu nhỏ hoặc tạm dừng, app không vẽ lại giao diện. App chỉ lấy mẫu 5 giây một lần để giữ lịch sử, hoặc 15 giây, 1 phút, hay không lấy mẫu. Mở lại cửa sổ thì biểu đồ hiện cả phần đã đo trong lúc ẩn.
  - Trang Cổng chỉ làm mới khi đang mở.
  - Biểu đồ RAM của mục khởi động chỉ chạy khi đang hiện.
- **Không quét lại vô ích.** Dữ liệu của từng trang được giữ khi chuyển trang. Thông tin ít thay đổi (danh sách ứng dụng, nhà phát hành) được nhớ lại. App chỉ đọc lại khi một phép kiểm tra rất nhanh thấy có thay đổi, hoặc khi chính app vừa thay đổi nó.
- Trả lời dài của trợ lý AI vẽ lại tối đa khoảng 16 lần mỗi giây, nên không giật.

## Cài đặt và cập nhật

**Cần:** Windows 64-bit có WebView2. Windows 11 có sẵn; nếu máy chưa có, bộ cài sẽ tự tải về (cần mạng).

### Cài lần đầu

1. Vào trang [Releases](https://github.com/FomeG/FomegWindowsApp/releases/latest) và tải `fomeg-windows-app_<phiên bản>_x64-setup.exe`.
2. (Không bắt buộc) Kiểm tra tệp tải về. Ghi chú phát hành có dòng **SHA-256**, và bên cạnh bộ cài có tệp `.sha256`. Trong PowerShell:

   ```powershell
   Get-FileHash .\fomeg-windows-app_<phiên bản>_x64-setup.exe -Algorithm SHA256
   ```

3. Chạy bộ cài (tiếng Việt hoặc tiếng Anh, theo ngôn ngữ hiển thị của Windows). Nếu SmartScreen báo "Windows protected your PC", chọn **More info → Run anyway**. Cảnh báo này xuất hiện vì bộ cài chưa có chữ ký Authenticode.
4. App được cài cho toàn máy vào Program Files, nên Windows hỏi UAC khi cài và khi cập nhật. Mở app thì không hỏi. Bộ cài chỉ nhận thư mục nằm trong Program Files, vì ở đó chương trình khác không thay được tệp của app. Bản cũ đang nằm ở nơi khác thì chạy bộ cài mới là app được chuyển vào Program Files, dữ liệu và cài đặt giữ nguyên.

### Cập nhật

- App kiểm tra bản mới 10 giây sau khi mở, rồi cứ 6 giờ một lần, và chỉ khi cửa sổ đang hiện.
- Khi có bản mới, app hiện một popup gồm phiên bản đang dùng, phiên bản mới, những thay đổi của bản đó và các nút **Cập nhật ngay**, **Để sau**, **Bỏ qua bản này**.
- Bấm **Cập nhật ngay** thì app tải bản mới (tiến trình tải hiện ngay trong popup), kiểm chữ ký, đóng lại, cài đặt rồi tự mở lại. App không bao giờ tự cài khi bạn chưa bấm.
- Ở **Cài đặt → Thông tin** có công tắc "Tự kiểm tra bản mới" và nút "Kiểm tra ngay".
- Bản tự build từ mã nguồn không tự cập nhật.

## Ngôn ngữ

- Giao diện có tiếng Việt và English. Lần đầu mở, app dùng tiếng Việt nếu Windows có tiếng Việt hoặc máy đặt múi giờ Việt Nam, còn lại dùng English. Đổi ở **Cài đặt → Giao diện → Ngôn ngữ**, đổi xong có hiệu lực ngay, không cần mở lại app.
- Trợ lý AI trả lời bằng ngôn ngữ đã chọn.
- Vài nhãn được tạo lúc quét sẽ đổi ngôn ngữ ở lần quét sau.

## Dữ liệu app ghi ra

| Ở đâu | Là gì |
| --- | --- |
| `%LOCALAPPDATA%\fomeg-windows-app\log.txt` | Log những thay đổi app đã làm trên máy, kèm lỗi. Đổi thư mục log ở Cài đặt → Nhật ký (khi đó `log_dir.txt` ghi thư mục bạn chọn) |
| `%LOCALAPPDATA%\fomeg-windows-app\ai.json` | Cấu hình trợ lý AI; khoá API đã mã hoá bằng DPAPI |
| `%LOCALAPPDATA%\fomeg-windows-app\chats\` | Tối đa 20 cuộc trò chuyện gần nhất với trợ lý AI, mã hoá bằng DPAPI (khi bật Giữ cuộc trò chuyện khi đóng app) |
| `%LOCALAPPDATA%\fomeg-windows-app\pubcache.json` | Cache nhà phát hành, giúp mở app nhanh |
| `%LOCALAPPDATA%\fomeg-windows-app\env_history.dat` | 100 thay đổi biến môi trường gần nhất kèm giá trị cũ, để Hoàn tác; mã hoá bằng DPAPI, xoá được bằng nút "Xoá lịch sử" ở trang Biến môi trường |
| `%LOCALAPPDATA%\fomeg-windows-app\changes.json` | 100 lần gần nhất app bật / tắt mục khởi động hoặc đổi kiểu khởi động của dịch vụ (tên mục, trạng thái trước và sau), để Hoàn tác; xoá được bằng nút "Xoá lịch sử" ở trang Khởi động / Dịch vụ |
| `%LOCALAPPDATA%\fomeg-windows-app\removed_entries\` | Bản sao `.reg` của những dòng bạn đã bỏ khỏi danh sách ứng dụng (khi trình gỡ không còn); mở tệp để khôi phục |
| `%LOCALAPPDATA%\fomeg-windows-app\apps_seen.json`, `apps_removed.json` | Ứng dụng đã thấy / đã gỡ, để tìm phần còn sót |
| `%LOCALAPPDATA%\fomeg-windows-app\fomeg-windows-app-mcp.exe` | Máy chủ MCP do app tự giải nén |
| `%LOCALAPPDATA%\com.fomeg.windows-app` | Dữ liệu WebView2: chủ đề, ngôn ngữ, tuỳ chọn giao diện |
| `HKCU\Software\fomeg-windows-app\Disabled` (mục của cả máy: `HKLM\…`) | Mục RunOnce / Policy Run đã tắt được cất ở đây để bật lại được |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, giá trị `fomeg-windows-app` | Chỉ có khi bật "Chạy app cùng Windows"; bị xoá khi tắt tuỳ chọn hoặc gỡ app |

## Câu hỏi thường gặp

**Khi nào cần quyền Admin?**
App mở bằng quyền thường và như vậy là đủ để xem gần hết, đổi mục khởi động của riêng bạn, dọn tệp tạm và cache của tài khoản, sửa biến người dùng, gỡ ứng dụng (trình gỡ tự hỏi khi cần). Cần quyền Admin để đổi mục khởi động của toàn máy và tác vụ, chạy / dừng và đổi kiểu khởi động dịch vụ, sửa biến hệ thống, dọn thư mục của Windows, đọc bảng tệp MFT để quét cả ổ nhanh, đọc đủ lịch sử chạy chương trình (BAM, Prefetch), và xem hoặc kết thúc tiến trình của hệ thống. Bấm "Mở lại bằng quyền Admin" khi cần. App cài vào Program Files vì ở đó chỉ Admin sửa được tệp exe, chương trình khác không tráo được.

**Trợ lý AI có tự thay đổi máy không?**
Không. Công cụ của trợ lý (và của máy chủ MCP) chỉ đọc. Mọi đề xuất (xoá, dọn, tắt khởi động, đổi dịch vụ, kết thúc tiến trình, đóng cổng, sửa biến môi trường) đều mở popup để bạn kiểm tra và tích từng mục. Bước xác nhận này không tắt được.

**App có gửi dữ liệu của tôi đi đâu không?**
Chỉ khi bạn dùng tới, và chỉ tới hai nơi:

- **Nhà cung cấp AI bạn chọn**, khi bạn trò chuyện với trợ lý. Dữ liệu gửi đi gồm câu hỏi, dữ liệu trợ lý tra cứu được, và tình trạng máy nếu bạn bật "Gửi kèm tình trạng máy".
- **GitHub Releases**, khi app kiểm tra bản mới. Tắt được bằng "Tự kiểm tra bản mới".

Máy chủ MCP không mở cổng mạng.

**Tắt một mục khởi động rồi có bật lại được không?**
Được, bật lại ngay trong app. Registry Run và thư mục Startup được tắt theo cách của Task Manager. Mục RunOnce / Policy được cất vào `HKCU\Software\fomeg-windows-app\Disabled` (mục của cả máy thì ở `HKLM`, chỉ Admin sửa được). Dịch vụ tắt ở trang Khởi động chỉ chuyển sang Thủ công. Mọi thay đổi đều có trong tệp log.

**Tôi đang dùng bản cũ "Quản lý khởi động" (`quanlykhoidong.exe`).**
Hãy cài `setup.exe` một lần. Ở lần mở đầu tiên, app tự chuyển dữ liệu cũ sang tên mới: cấu hình AI, cache, log, mục khởi động đã tắt, tuỳ chọn giao diện.

**Gỡ app thế nào?**
Gỡ như mọi ứng dụng khác, trong Settings → Apps → Installed apps của Windows. Mục "Chạy app cùng Windows" và chương trình MCP luôn được xoá; ứng dụng AI nào đang nối tới máy chủ MCP thì bạn tự bỏ nó trong ứng dụng đó (với Claude Code: `claude mcp remove fomeg-windows-app`).

Tích ô xoá dữ liệu ứng dụng trong bộ gỡ để xoá luôn mọi thứ ở mục [Dữ liệu app ghi ra](#dữ-liệu-app-ghi-ra) của tài khoản đang gỡ, trừ thư mục log bạn tự chọn. Nếu còn mục RunOnce / Policy đang tắt, khoá `Software\fomeg-windows-app\Disabled` (HKCU và HKLM) được giữ lại (bộ gỡ có báo), vì đó là bản duy nhất của các mục này: muốn dùng tiếp thì bật lại trong app trước khi gỡ.

## Dành cho nhà phát triển

Tauri 2 + Svelte 5 + Vite (JavaScript thuần) cho giao diện, Rust cho backend (gọi thẳng Windows API). `Cargo.toml` ở gốc repo là một workspace gồm `src-tauri` (app) và `mcp` (máy chủ MCP).

**Cần cài:**

- Rust (`winget install Rustlang.Rustup`) và Visual Studio Build Tools (C++).
- Node.js LTS (`winget install OpenJS.NodeJS.LTS`).

```powershell
npm install
npm run tauri dev      # bản debug, quyền thường như bản cài; muốn thử việc cần quyền Admin thì mở terminal bằng "Run as administrator"
npm run dev            # chỉ giao diện, chạy trong trình duyệt với dữ liệu giả lập (mock)
npm run tauri build    # exe portable: target\release\fomeg-windows-app.exe (đã nhúng máy chủ MCP, không tự cập nhật)
npm run build:mcp      # riêng máy chủ MCP: target\release\fomeg-windows-app-mcp.exe
npm test               # kiểm tra nhanh: test Rust + test JS + đa ngôn ngữ, phần nào không đổi thì bỏ qua
npm run test:full      # chạy hết, kể cả các test chạm vào máy thật (machine_*)
npm run check:i18n     # thiếu khoá dịch / chữ tiếng Việt viết cứng
npm run licenses       # ghi lại THIRD-PARTY-NOTICES.txt (giấy phép của các thư viện) sau khi đổi thư viện
```

Riêng backend (trong `src-tauri`):

```powershell
cargo clippy
cargo test --lib --test ai_http -- --skip machine_
```

Không cần `--release` khi chạy test: bản đó biên dịch lâu hơn nhiều, chỉ dùng để đo thời gian và để phát hành.

Đọc thêm:

- [`CLAUDE.md`](CLAUDE.md) / [`AGENTS.md`](AGENTS.md): lệnh, quy ước và các quy tắc bắt buộc khi sửa mã.
- [`docs/architecture.md`](docs/architecture.md): kiến trúc và cách từng tính năng hoạt động.
- [`docs/design-system.md`](docs/design-system.md): quy tắc thiết kế giao diện.
- [`docs/contract-v2.md`](docs/contract-v2.md): giao tiếp giữa giao diện và Rust.
- [`docs/i18n.md`](docs/i18n.md): cách thêm chữ cho hai ngôn ngữ.
- [`docs/agent-tools-plan.md`](docs/agent-tools-plan.md): bộ công cụ của trợ lý và MCP.
- [`docs/auto-update-plan.md`](docs/auto-update-plan.md): phát hành, ký bản cập nhật, CI. Làm việc trên nhánh `dev`, mở PR vào `main`; đổi phiên bản bằng `npm run bump`.
- [`CHANGELOG.vi.md`](CHANGELOG.vi.md) / [`CHANGELOG.md`](CHANGELOG.md): nhật ký thay đổi. Thay đổi người dùng thấy được ghi ngắn gọn vào `[Unreleased]` của cả hai tệp (khoảng 25 dòng mỗi bản, lỗi nhỏ gộp theo trang).
