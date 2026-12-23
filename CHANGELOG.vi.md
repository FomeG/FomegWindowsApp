# Nhật ký thay đổi

Mọi thay đổi đáng chú ý của dự án được ghi trong tệp này.

Định dạng theo [Keep a Changelog](https://keepachangelog.com/vi/1.1.0/),
và dự án tuân theo [Semantic Versioning](https://semver.org/lang/vi/spec/v2.0.0.html).
Bản tiếng Anh: [CHANGELOG.md](CHANGELOG.md).

## [Unreleased]

App mở bằng quyền thường, nằm được ở khay hệ thống, có trang Tổng quan tự sắp xếp và sửa nhiều lỗi ở mọi trang.

### Thêm mới

- **Thu xuống khay hệ thống, chạy cùng Windows.** Đóng cửa sổ thì app ẩn xuống khay cạnh đồng hồ; chuột phải vào icon → Thoát để tắt hẳn. Đổi cả hai ở Cài đặt → Windows.
- **Trang Tổng quan tự sắp xếp.** Bấm "Tuỳ chỉnh" để thêm, bỏ, đổi chỗ và đổi cỡ các widget. "Dọn nhanh…" quét và dọn các mục an toàn ngay tại đó.
- **Hoàn tác ở Khởi động và Dịch vụ.** "Thay đổi gần đây" giữ 100 lần bật / tắt hoặc đổi kiểu gần nhất, hoàn tác từng lần hoặc cả nhóm.
- **Giữ cuộc trò chuyện với trợ lý AI khi đóng app.** 20 cuộc gần nhất được lưu mã hoá trên máy này. Tắt được ở Cài đặt → Trợ lý AI.
- **Xem các tệp lớn nhất.** Thẻ "Tệp lớn nhất" ở trang Ổ cứng liệt kê 200 tệp nặng nhất trong phần đã quét. Chuột phải vào một thư mục để đo lại riêng nó.
- **Lọc ra mục đã hỏng.** Trang Khởi động có thẻ "Mất tệp", trang Ứng dụng có thẻ "Mất trình gỡ" để tắt hoặc bỏ chúng khỏi danh sách.
- **Cỡ chữ và trợ năng.** Phóng to tới 150 % ở Cài đặt → Giao diện; app dùng được với chủ đề tương phản và trình đọc màn hình.
- **Thêm lựa chọn trong Cài đặt.** Giữ lịch sử hiệu năng tới 6 giờ, xoá thẳng hay chuyển vào Thùng rác các thư mục còn lại sau khi gỡ, và có gửi dòng lệnh cho trợ lý AI hay không.

### Thay đổi

- **App mở bằng quyền thường, không hỏi UAC mỗi lần mở.** Khi cần quyền cao hơn, bấm "Mở lại bằng quyền Admin" ở thanh trạng thái. Lúc đó tiêu đề ghi "Quản trị viên" và đóng cửa sổ là thoát hẳn.
- **Bộ cài có tiếng Việt và chỉ cài vào Program Files.** Bản cũ nằm nơi khác được chuyển vào đó khi bạn chạy bộ cài mới, dữ liệu giữ nguyên.
- **Kết thúc tác vụ cho chương trình kịp hỏi lưu tệp.** App yêu cầu chương trình đóng trước. Muốn kết thúc ngay thì bấm Shift + Delete.
- **Báo bản mới bằng popup.** Popup có những thay đổi của bản đó, tiến trình tải và nút "Huỷ tải".
- **Nhẹ máy hơn.** App nạp ít hơn lúc mở, và gần như ngừng hẳn khi thu nhỏ hoặc nằm ở khay.
- **Tìm kiếm không cần gõ dấu.** Gõ "tep tam" cũng ra "Tệp tạm". App cũng nhớ cỡ và vị trí cửa sổ.

### Sửa lỗi

- **Một phần gặp lỗi không còn làm tắt cả app.** Cửa sổ bị trắng thì tự tải lại, và thoát hay cập nhật không còn cắt ngang việc đang chạy.
- **Khởi động và Dịch vụ đúng thực tế hơn.** App nhận ra Zalo, Discord đang chạy, giữ đúng kiểu "Tự động (trễ)" khi bật lại dịch vụ, và không còn đứng chờ tệp nằm trên máy khác.
- **Tiến trình và Cổng không còn kết thúc nhầm.** App chỉ tác động tới đúng tiến trình bạn thấy và giữ lại `svchost` mà Windows cần để chạy. Khởi động lại chương trình giữ đúng thư mục làm việc.
- **Số liệu Hiệu năng chính xác hơn.** Tốc độ CPU là tốc độ thật, cột Đĩa chỉ tính ổ đĩa, GPU và ổ cắm thêm được nhận ra mà không cần mở lại app.
- **Ổ cứng và Dọn dẹp.** Đo được OneDrive và thư mục đám mây khác, số liệu mới ngay sau khi xoá, và hộp xác nhận kể tên những gì sẽ bị xoá.
- **Gỡ ứng dụng đáng tin hơn.** App chờ đúng lúc bạn gỡ xong trong Steam hay Riot, báo đúng lý do khi chưa gỡ được, và không nhận nhầm thư mục đang dùng là còn sót lại.
- **Trợ lý AI ổn định hơn.** Tra cứu máy được với DeepSeek, Gemini và OpenRouter, chạy được sau proxy, nút Dừng dừng ngay; câu bị ngắt có nút "Thử lại" hoặc "Viết tiếp".
- **Bàn phím và chuột trong bảng.** Shift+bấm chọn đúng dải hàng, F5 làm mới mọi trang, Esc đóng ngăn chi tiết. Theme sáng cũng được nhớ đúng.

### Bảo mật

- **Cửa sổ có quyền quản trị an toàn hơn.** Hộp thoại của Windows hỏi trước khi xoá vĩnh viễn hoặc đổi biến hệ thống, và cửa sổ này không nạp tiện ích của chương trình khác.
- **Trình gỡ và dữ liệu của app dùng quyền thường.** Trình gỡ nào cần quyền quản trị thì Windows hỏi riêng. Thư mục log phải là nơi tài khoản của bạn ghi được.
- **Nhãn Microsoft dựa vào vị trí tệp và chữ ký số.** Mục mượn rundll32, cmd… để chạy thứ khác luôn hiện trong danh sách.
- **Báo rõ khi app chạy bằng tài khoản khác.** App Store của người khác không bị gỡ nhầm. Lịch sử biến môi trường giờ cũng được mã hoá.

## [0.3.3] - 2026-12-23

Bản sửa lỗi: giữ đúng dữ liệu của bạn khi lưu, hỏi lại trước những việc dễ bấm nhầm và che thông tin riêng kỹ hơn.

### Thay đổi

- **Hỏi lại trước những việc dễ bấm nhầm.** "Khởi động lại" ở trang Tiến trình luôn hỏi trước và chỉ dùng được khi nhóm có một bản đang chạy; đổi kiểu, chạy hoặc dừng từ 2 dịch vụ, tắt từ 2 mục khởi động và xoá khoá API đã lưu cũng hỏi trước, kèm tên từng mục. Tắt / mở từng mục khởi động vẫn đổi ngay như cũ.
- **Khoá API gắn với máy chủ của nó.** Ở Cài đặt → Trợ lý AI, đổi Base URL sang máy chủ khác thì app hỏi trước; không chọn "Vẫn dùng khoá đã lưu với địa chỉ mới" thì khoá cũ bị xoá. Địa chỉ http:// chỉ dùng được cho máy này và mạng nội bộ, còn lại phải là https://.

### Sửa lỗi

- **Lưu biến môi trường không ghi đè thay đổi của chương trình khác.** Một bộ cài thêm mục vào Path trong lúc bạn đang sửa thì app giữ mục đó, áp phần bạn sửa lên danh sách mới rồi để bạn xem lại trước khi lưu. Hoàn tác một lần thay đổi cũ chỉ bỏ đúng lần đó, và bản đang sửa không mất khi bạn chuyển sang biến hay trang khác.
- **Không đọc được dữ liệu thì app dừng lại và nói rõ.** Biến môi trường, trạng thái dịch vụ, Thùng rác, thư mục cần xoá hay tệp cài đặt của app không đọc được thì app báo lỗi, thay vì coi như trống rồi ghi đè hoặc báo đã xong.
- **Hàng không còn trôi khi vừa tắt một mục.** Trang Khởi động giữ nguyên chỗ của mục bạn vừa tắt, nên bấm thêm lần nữa không tắt nhầm chương trình bên dưới.
- **Phím bấm nhầm không còn thay đổi máy.** Dùng phím mũi tên hay gõ chữ trên ô kiểu khởi động của dịch vụ chỉ mở danh sách. Popup đề xuất của trợ lý AI không đặt sẵn con trỏ ở nút xác nhận.
- **Đề xuất dọn dẹp của trợ lý AI không tích sẵn mục cần cân nhắc.** Các mục như Thùng rác có lời nhắc kèm lý do để bạn tự quyết.
- **Tải bản mới không còn treo khi mất mạng.** Quá 60 giây không nhận được dữ liệu thì app báo lỗi để bạn thử lại.

### Bảo mật

- **Che mật khẩu và khoá kỹ hơn trước khi gửi cho trợ lý AI.** Biến môi trường và dòng lệnh được xét cả tên lẫn nội dung (địa chỉ có mật khẩu, chuỗi kết nối, các loại token thường gặp); nút "Hỏi AI" ở trang Tiến trình, Khởi động và Dịch vụ cũng che như vậy. Trợ lý chỉ thấy giá trị của những biến biết chắc là vô hại.
- **Trợ lý AI và MCP không tự mở đường dẫn mạng.** Các công cụ đo thư mục chỉ nhận thư mục trên ổ của máy này.
- **App chỉ dùng thành phần có sẵn của Windows.** Thư viện hệ thống và trình gỡ MSI luôn được mở từ thư mục Windows, và cửa sổ của app dùng thiết lập WebView2 riêng của app.
- **App bỏ qua các biến môi trường có thể đổi cách nó chạy.** Các biến `WEBVIEW2_*`, `COR_*`, `CORECLR_*` và `DOTNET_STARTUP_HOOKS` của tài khoản không còn ảnh hưởng tới app.

## [0.3.2] - 2026-12-22

Bản sửa lỗi: app không còn tự đóng trên một số máy, và cẩn thận hơn trước khi xoá.

### Thay đổi

- **Menu chuột phải của trang Ổ cứng dùng menu của app.** Khi app chạy bằng quyền quản trị, chuột phải mở menu của app (mở, quét, hỏi AI, sao chép đường dẫn, xoá, Thuộc tính) thay cho menu của Windows, vì mục do phần mềm khác thêm vào menu Windows cũng sẽ chạy bằng quyền quản trị.

### Sửa lỗi

- **App không còn tự đóng khi đường dẫn có dấu tiếng Việt.** Trước đây một mục khởi động nằm trong thư mục có dấu (ví dụ D:\Phần mềm), hoặc một tên rất dài trong registry, có thể làm app đóng ngay lúc mở. Nếu bản cũ đóng trước khi kịp cập nhật, hãy tải bộ cài 0.3.2 và cài đè.
- **App gặp lỗi thì báo và ghi lại.** Thay vì cửa sổ biến mất, app hiện thông báo kèm nơi lưu tệp log có chi tiết lỗi.
- **App tự mở lại sau khi cập nhật.** Trước đây cập nhật xong app đóng hẳn và phải tự mở lại bằng tay. Áp dụng từ lần cập nhật lên 0.3.2.
- **Còn sót lại không chọn nhầm thư mục của app đang cài.** Trang Ứng dụng chỉ tích sẵn thư mục trùng hẳn tên với app đã gỡ và không app nào khác dùng; app cài lại, app trùng tên, app Store và trang web cài thành app được phân biệt đúng. Ngay trước khi dọn, app đọc lại danh sách ứng dụng và giữ lại thư mục đang được dùng.
- **Thư mục hệ thống được chặn xoá ở mọi nơi.** Trang Ổ cứng, đề xuất của trợ lý AI và Còn sót lại dùng chung một danh sách chặn, nhận ra cả đường dẫn viết theo cách khác (tên rút gọn, liên kết). Thư mục cài của chương trình và thư mục cá nhân có lời nhắc và không được tích sẵn trong đề xuất của AI.
- **Bỏ mục trùng trong Path giữ lại một bản.** Nhận đề xuất "bỏ mục trùng" của trợ lý AI trước đây xoá mọi bản của thư mục đó khỏi Path. Path hệ thống cũng không lưu được nếu sẽ mất System32.
- **Popup đề xuất hiện kết quả kiểm tra lại.** Mỗi dòng cho biết giá trị hiện tại, thư mục còn hay mất; dòng ghi đè cả Path hoặc một giá trị bí mật không được tích sẵn.
- **Dọn dẹp không đụng plugin, môi trường Python và lịch sử chat.** Plugin đã cài của Claude Code và Codex, môi trường ảo của Poetry và thư mục "logs" của các app chat không còn bị coi là cache hay log. "Giữ tệp mới" giờ giữ cả tệp vừa giải nén mang ngày cũ.

### Bảo mật

- **Cập nhật thư viện đọc dữ liệu JSON.** Sửa một lỗi có thể làm app đóng khi nhận dữ liệu lạ.

## [0.3.1] - 2026-11-27

Thêm trang Biến môi trường và Có gì mới, dọn dẹp theo từng ứng dụng và quét cả ổ nhanh hơn khoảng 10 lần.

### Thêm mới

- **Trang "Có gì mới".** Nút ở cuối thanh bên (thay cho "Mở log") mở nhật ký thay đổi của từng phiên bản theo ngôn ngữ đang chọn; khi có bản mới chưa cài, ghi chú của bản đó hiện trên cùng kèm nút Cập nhật.
- **Thông báo sau khi cập nhật.** Lần mở đầu tiên sau khi lên bản mới, app hiện vài thay đổi chính và chỉ chỗ xem đầy đủ.
- **Trang "Biến môi trường".** Ở Hệ thống → Biến môi trường: xem biến người dùng và hệ thống trong một bảng, Path được tách từng mục và đánh dấu mục không còn tồn tại hoặc bị trùng. Sửa, thêm, xoá ngay trong ngăn chi tiết (chọn thư mục, lên / xuống, "Bỏ các mục này"), mọi thay đổi hoàn tác được ở "Thay đổi gần đây". Giá trị của biến bí mật (KEY, TOKEN…) được che.
- **Trợ lý AI cho biến môi trường.** Nút "Hỏi AI" và "Nhờ AI dọn Path": trợ lý đọc biến (giá trị bí mật luôn bị che), chỉ ra mục Path hỏng / trùng và đề xuất sửa; bạn xem lại, tích rồi mới áp dụng.
- **Chọn đúng phần cần dọn.** Ở Dọn dẹp, ngăn chi tiết của mỗi ứng dụng có cây Cache / Log / Báo cáo lỗi → từng thư mục: tích cả loại hoặc từng thư mục, bấm để xem tệp lớn nhất bên trong, chuột phải để mở thư mục hoặc hỏi AI, rồi bấm "Dọn phần đã chọn" ở đáy.
- **Tab "Nhật ký" trong Cài đặt.** Mở tệp log hoặc thư mục chứa log, và chọn thư mục lưu log khác (log cũ được chuyển sang); không cho chọn thư mục hệ thống.

### Thay đổi

- **Mở log chuyển vào Cài đặt → Nhật ký.**
- **Ghi chú trên thanh cập nhật gọn hơn.** "Có gì mới" chỉ hiện phần đúng ngôn ngữ đang dùng.
- **Dọn dẹp theo từng ứng dụng, kèm icon thật.** Trang Dọn dẹp tìm thêm log, báo cáo lỗi (Crashpad…) và cache Service Worker của Discord, Brave, Chrome, Edge, VS Code…, gộp theo ứng dụng với tên và icon của app đã cài; cột "Nhóm" cho biết gồm Cache · Log · Báo cáo lỗi. Thư mục log chỉ được dọn khi bên trong toàn là tệp log. Lần quét đầu xong trong khoảng 1 giây.
- **Dọn dẹp chia tab rõ hơn.** Tệp tạm, Hệ thống, Ứng dụng (chỉ ứng dụng nhận ra được), Lập trình (npm, pip, .bun…) và Khác (thư mục không rõ của app nào); tab không có mục thì ẩn.
- **Quét cả ổ nhanh hơn khoảng 10 lần.** Trang Ổ cứng đọc thẳng bảng tệp của ổ NTFS: ổ C 1,8 triệu tệp xong trong 3–5 giây thay vì khoảng 40 giây. Quét một thư mục, hoặc ổ không phải NTFS, vẫn dùng cách cũ.
- **Dung lượng ổ cứng chính xác hơn.** Tệp có nhiều tên (hard link, ví dụ giữa WinSxS và System32) chỉ được tính một lần, và System Volume Information giờ đã đọc được, nên tổng khớp với dung lượng đã dùng của ổ.

### Sửa lỗi

- **Nút Cập nhật hỏi xác nhận trước.** Nút Cập nhật ở Cài đặt → Thông tin hỏi xác nhận trước khi cài, giống thanh cập nhật.
- **Bớt chạy ngầm.** Trang Cổng ngừng làm mới khi rời trang hoặc khi tạm dừng cập nhật, và biểu đồ RAM của mục khởi động và dịch vụ không ghi thêm khi tạm dừng.
- **Kết thúc tiến trình kiểm tra lại ngay trước khi làm.** Ở trang Tiến trình, Cổng và đề xuất của trợ lý AI, tiến trình đã thoát hoặc PID đã được chương trình khác nhận sau khi bạn xác nhận sẽ được bỏ qua và báo lại, thay vì tác động nhầm.
- **Gỡ cài đặt không chờ mãi.** Nếu trình gỡ cài đặt của ứng dụng không chạy được, app báo lỗi thay vì treo.
- **Dọn dẹp đo đúng và cập nhật ổ C: ngay.** Dung lượng mục, khung chi tiết và tổng "đã chọn" khớp nhau; phần sẽ được giữ lại (tệp đổi trong 24 giờ qua, tệp đang được dùng lúc dọn) hiện rõ thay vì 0 B. Sau khi dọn, dung lượng trống của ổ C: đổi ngay, không cần quét lại.
- **Ổ cứng cập nhật ngay sau khi xoá.** Dung lượng và dung lượng trống đổi liền mà không quét lại ổ; thư mục chỉ bị xoá một phần được đo lại riêng. Xoá từ menu chuột phải của Windows cũng cập nhật trang Ổ cứng, và dọn dẹp giữ đúng số liệu của các thư mục đã dọn.
- **Khởi động lại tiến trình hoạt động lại.** Nút Khởi động lại dùng được với app thường và Explorer khi app chạy với quyền quản trị; tiến trình cũ chỉ bị kết thúc khi tiến trình mới đã sẵn sàng. Tiến trình chạy trong sandbox bị từ chối thay vì được chạy lại với quyền cao hơn.

## [0.3.0] - 2026-11-25

Bản đầu tiên có bộ cài và tự cập nhật, giao diện hai thứ tiếng.

### Thêm mới

- **Bộ cài và tự cập nhật.** Cài vào Program Files; app tự kiểm tra bản mới (lúc mở và mỗi 6 giờ) và cập nhật trong một cú bấm, không bao giờ tự cài khi bạn chưa đồng ý.
- **Tiếng Việt và tiếng Anh.** Đổi ngay trong Cài đặt → Giao diện → Ngôn ngữ, không cần mở lại app; trợ lý AI cũng trả lời theo ngôn ngữ đã chọn.
- **Trang Cài đặt mới.** Chia theo nhóm, kèm hướng dẫn kết nối MCP cho từng ứng dụng AI (Claude, Codex, Cursor, VS Code…) và thông tin chi tiết của máy.

### Sửa lỗi

- **Dọn dẹp bỏ sót thư mục Temp.** Không còn báo nhầm "đi qua liên kết" khi đường dẫn Temp có dạng tên ngắn (`RUNNER~1`).

[unreleased]: https://github.com/FomeG/FomegWindowsApp/compare/v0.3.3...HEAD
[0.3.3]: https://github.com/FomeG/FomegWindowsApp/compare/v0.3.2...v0.3.3
[0.3.2]: https://github.com/FomeG/FomegWindowsApp/compare/v0.3.1...v0.3.2
[0.3.1]: https://github.com/FomeG/FomegWindowsApp/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/FomeG/FomegWindowsApp/releases/tag/v0.3.0
