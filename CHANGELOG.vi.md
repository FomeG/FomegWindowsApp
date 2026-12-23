# Nhật ký thay đổi

Mọi thay đổi đáng chú ý của dự án được ghi trong tệp này.

Định dạng theo [Keep a Changelog](https://keepachangelog.com/vi/1.1.0/),
và dự án tuân theo [Semantic Versioning](https://semver.org/lang/vi/spec/v2.0.0.html).
Bản tiếng Anh: [CHANGELOG.md](CHANGELOG.md).

## [Unreleased]

### Thêm mới

- **Trang Tổng quan dạng widget, tự tuỳ chỉnh được.** Bấm "Tuỳ chỉnh" để thêm, bỏ, đổi thứ tự và đổi cỡ (Nhỏ / Vừa / Rộng) các widget: Tài nguyên máy, Dọn nhanh, Ổ đĩa, Hỏi trợ lý AI, Khởi động tốn RAM nhất, Tiến trình tốn RAM nhất, Khởi động & dịch vụ, Path, Cổng đang mở và Lối tắt (tự chọn trang, công cụ Windows, thao tác hay dùng). Có nút "Về mặc định".
- **Dọn nhanh từ Tổng quan.** Nút "Dọn nhanh…" quét rồi mở danh sách các mục an toàn kèm dung lượng; bạn tích chọn và xác nhận rồi app mới xoá.
- **Thu xuống khay hệ thống.** Đóng cửa sổ thì app ẩn xuống khay cạnh đồng hồ và vẫn chạy nền; bấm icon để mở lại, chuột phải → Thoát để tắt hẳn. Tắt được ở Cài đặt → Windows. Mở app lần nữa khi nó đang chạy sẽ hiện lại cửa sổ đang có thay vì mở thêm một bản.
- **Chạy app cùng Windows.** Bật ở Cài đặt → Windows → "Chạy app cùng Windows": mỗi lần bạn đăng nhập, app tự mở ở khay hệ thống, không hiện cửa sổ; chưa mở cửa sổ thì app chưa vẽ giao diện, chưa quét gì. Mục này nằm trong khoá Run của tài khoản nên thấy và tắt được ở trang Khởi động hay Task Manager, và bị xoá khi gỡ app.
- **Chọn độ dài lịch sử hiệu năng.** Ở Cài đặt → Cập nhật & hiệu năng → "Độ dài lịch sử hiệu năng", chọn 15 phút, 30 phút, 1 giờ (mặc định), 3 giờ hoặc 6 giờ; mỗi lựa chọn ghi kèm dung lượng RAM ước tính cho máy của bạn. Trang Hiệu năng có thêm khoảng xem 3 giờ và 6 giờ (chỉ hiện tới độ dài đã chọn), và trợ lý AI / MCP xem lại được cả khoảng đó.
- **Chọn xoá vĩnh viễn thư mục liên quan sau khi gỡ.** Cài đặt → Các trang → "Dọn thư mục liên quan sau khi gỡ" có hai cách: Chuyển vào Thùng rác (mặc định) hoặc Xoá vĩnh viễn. Khi có thư mục để dọn, popup gỡ cài đặt và nút Dọn ở tab Còn sót lại (trang Ứng dụng) có ô "Xoá vĩnh viễn (không qua Thùng rác)" lấy theo cài đặt, đổi được cho từng lần, và khi tích thì nút xác nhận ghi rõ "xoá vĩnh viễn".
- **Giữ cuộc trò chuyện với trợ lý AI khi đóng app (mặc định bật).** Mở lại app rồi mở panel trợ lý là thấy cuộc trò chuyện đang dở, và trợ lý vẫn nhớ những gì đã trao đổi. Nút "Cuộc trò chuyện đã lưu" trên đầu panel liệt kê 20 cuộc gần nhất để mở lại hoặc xoá. Cuộc trò chuyện được lưu mã hoá trên máy này (DPAPI), không lưu được thì app báo ngay; tắt ở Cài đặt → Trợ lý AI → "Giữ cuộc trò chuyện khi đóng app", tắt là xoá các cuộc đã lưu.
- **Đo lại riêng một thư mục ở trang Ổ cứng.** Bấm chuột phải vào thư mục → "Đo lại thư mục này" để cập nhật số liệu của nó mà không phải quét lại cả ổ, hoặc để đo tiếp phần còn dở sau khi bấm Dừng.
- **Chọn có gửi dòng lệnh cho trợ lý hay không.** Cài đặt → Trợ lý AI có công tắc mới "Gửi dòng lệnh": tắt thì trợ lý và máy chủ MCP chỉ gửi đường dẫn tệp chạy của tiến trình, mục khởi động và dịch vụ. Phần mô tả ở đó cũng nói rõ từng loại dữ liệu được gửi đi.
- **Chỉnh cỡ chữ.** Cài đặt → Giao diện → **Cỡ chữ và giao diện** phóng to hoặc thu nhỏ mọi thứ trong app, từ 90 % đến 150 %. App nhớ lựa chọn này cho lần mở sau.
- **Hỗ trợ chủ đề tương phản của Windows.** Hàng đang chọn, công tắc, thẻ đang mở, các thanh dung lượng và vị trí bàn phím giờ hiện rõ khi bật chủ đề tương phản. Trước đây chúng biến mất.
- **Bảng đọc được bằng trình đọc màn hình.** Bấm phím mũi tên thì hàng đang trỏ được báo cho trình đọc màn hình, và app cũng báo khi trợ lý trả lời xong. Shift+F10 mở menu chuột phải của hàng, ở các bảng có menu này.
- **Xem giấy phép của phần mềm nguồn mở có trong app.** Cài đặt → Thông tin → Phần mềm nguồn mở liệt kê mọi thư viện app dùng, kèm phiên bản, địa chỉ mã nguồn và nguyên văn giấy phép.
- **Xem lại và hoàn tác thay đổi ở Khởi động và Dịch vụ.** Khung tổng quan bên phải có mục Thay đổi gần đây: 100 lần gần nhất bạn bật / tắt hoặc đổi kiểu khởi động, kèm nút Hoàn tác. Đổi nhiều mục một lúc thì hoàn tác được cả nhóm, dịch vụ trở lại đúng kiểu cũ (kể cả Tự động (trễ)). Trợ lý AI cũng xem được danh sách này khi bạn hỏi vừa tắt gì.
- **Biết mục khởi động nào đã mất tệp chạy.** Ở trang Khởi động và Dịch vụ, mục trỏ tới tệp không còn trên máy có nhãn "Mất tệp", và trang Khởi động có thêm thẻ "Mất tệp" để lọc ra tắt một lượt. Ổ mạng và ổ đang tháo ra không bị tính.
- **Bỏ ứng dụng chết khỏi danh sách.** Trang Ứng dụng có thẻ "Mất trình gỡ" cho những ứng dụng không gỡ được nữa. Nếu trình gỡ đã bị xoá tay, nút "Bỏ khỏi danh sách" xoá dòng đó khỏi danh sách của Windows, không đụng tệp nào và lưu một bản sao .reg để khôi phục. Nếu là gói như Visual C++ thiếu bản cài lưu sẵn, app chỉ cách tải lại đúng bản đó để gỡ.
- **Xem ngay các tệp lớn nhất.** Trang Ổ cứng có thêm thẻ "Tệp lớn nhất": 200 tệp chiếm nhiều chỗ nhất trên đĩa trong phần đã quét, dù nằm sâu ở thư mục nào; mở, xoá và chuột phải như trong cây thư mục. Tệp của Windows như pagefile.sys, hiberfil.sys được ghi rõ và không xoá được. Trợ lý AI và máy chủ MCP cũng đọc được danh sách này.
- **Đường tắt tới trang Lưu trữ của Windows.** Trang Dọn dẹp có nút "Mở trang Lưu trữ" để vào thẳng Cài đặt của Windows, nơi dọn được bản cài đặt Windows trước đây và tệp cập nhật.
- **App tắt đột ngột khi vừa mở thì lần sau hỏi trước.** Thay vì quét lại và có thể tắt tiếp, app hiện một màn hình nhỏ: kiểm tra bản mới ngay, mở nhật ký, hoặc mở app bình thường.

### Thay đổi

- **App mở bằng quyền thường, không hỏi UAC mỗi lần mở.** Khi cần đổi dịch vụ, mục khởi động của cả máy, biến hệ thống hay quét cả ổ nhanh, bấm "Mở lại bằng quyền Admin" ở thanh trạng thái, ở dòng đếm của trang hoặc trong thông báo lỗi: Windows hỏi một lần rồi app mở lại ở đúng trang đang xem. Lúc có quyền Admin, tiêu đề cửa sổ ghi "Quản trị viên" và đóng cửa sổ là thoát hẳn.
- **Tổng quan không còn biểu đồ "RAM theo thời gian".** Biểu đồ này vẫn có ở trang Hiệu năng.
- **Mở app nhẹ hơn.** Lúc mở chỉ nạp trang Tổng quan; các trang khác, panel trợ lý AI và popup đề xuất nạp khi dùng lần đầu. Mã giao diện phải nạp lúc khởi động giảm từ 583 KB còn khoảng 263 KB.
- **Quét cả ổ có thanh tiến độ.** Khi quét gốc một ổ NTFS, dòng trạng thái của trang Ổ cứng hiện phần trăm đã đọc thay vì chỉ có vòng xoay.
- **Báo bản mới bằng popup.** Khi có bản mới, app hiện popup gồm phiên bản, những thay đổi của bản đó và các nút Cập nhật ngay / Để sau / Bỏ qua bản này; tiến trình tải hiện ngay trong popup, kèm nút "Huỷ tải". Popup đợi bạn ngừng gõ mới hiện.
- **Chọn nguồn mặc định của trang Khởi động dễ hơn.** Ở Cài đặt → Các trang, tích trực tiếp các nguồn muốn thấy khi mở trang (có hai nút chọn nhanh "Như Task Manager" và "Mọi nguồn") thay cho công tắc cũ; nút "Về mặc định" ở trang Khởi động đưa về đúng lựa chọn này.
- **Lịch sử hiệu năng tốn ít RAM hơn.** 15 phút gần nhất vẫn giữ từng mẫu; phần cũ hơn gộp thành một điểm mỗi 5 giây, giữ giá trị cao nhất nên các đỉnh ngắn vẫn hiện trên biểu đồ.
- **Bộ cài có tiếng Việt và chỉ cài vào Program Files.** Bản cũ nằm ở nơi khác thì chạy bộ cài mới là app được chuyển vào Program Files, giữ nguyên dữ liệu và cài đặt; Cài đặt → Thông tin có nhắc khi app đang nằm ngoài Program Files.
- **Thu nhỏ hoặc ở khay thì app gần như ngừng hẳn.** Giao diện ngừng mọi việc chạy định kỳ và trả bớt RAM cho Windows, chỉ còn lấy mẫu cho lịch sử hiệu năng theo nhịp bạn chọn trong Cài đặt.
- **App nhớ cỡ và vị trí cửa sổ.** Mở lại app là cửa sổ ở đúng chỗ cũ, kể cả khi đang phóng to; màn hình phụ đã rút thì cửa sổ được đưa về màn hình còn lại. Cửa sổ thu nhỏ được tới 960 × 520.
- **"Không hỏi lại" khi kết thúc tiến trình có giới hạn.** Lựa chọn này chỉ bỏ câu hỏi cho một hàng thường; kết thúc nhiều hàng, cả cây hoặc tiến trình của Windows thì trang Tiến trình luôn hỏi, và với `svchost` câu hỏi nêu tên các dịch vụ đang chạy bên trong.
- **Kết thúc tác vụ cho chương trình kịp hỏi lưu tệp.** Chương trình có cửa sổ được yêu cầu đóng trước; sau 5 giây chưa đóng thì app hỏi có kết thúc ngay không. Áp dụng cho Kết thúc tác vụ, Khởi động lại và đề xuất của trợ lý AI; muốn kết thúc ngay thì bấm Shift + Delete hoặc chọn "Kết thúc ngay" trong menu chuột phải.
- **Trợ lý AI và MCP trả lời nhanh và đúng lúc hơn.** Khi app đang đo, các công cụ xem tiến trình, CPU, RAM, GPU dùng luôn số vừa đo thay vì đo riêng và chờ thêm nửa giây. Số liệu cũ (app đang ẩn hoặc tạm dừng) được ghi rõ là từ bao lâu trước.
- **Trang Tổng quan và Tiến trình nhẹ máy hơn khi để mở.** Các thanh tỉ lệ nhảy thẳng tới số mới thay vì chạy từ từ: phần vẽ giảm từ khoảng 72 xuống 5 ms mỗi giây ở Tổng quan và từ 121 xuống 7 ms ở Tiến trình (đo trên bản thử trong trình duyệt). Rời trang Ổ cứng lúc đang quét thì app chỉ theo dõi tiến độ.
- **Quét thư mục Users bằng bảng tệp khi có quyền quản trị.** Quét `C:\Users`, hồ sơ của bạn hoặc một thư mục rất nhiều tệp ở trang Ổ cứng cũng đọc thẳng bảng tệp như khi quét cả ổ, có thanh tiến độ.
- **Hỏi Claude tốn ít tiền hơn.** Trợ lý bật bộ đệm cho cả cuộc trò chuyện: phần đã gửi ở câu trước và ở các bước tra cứu được tính theo giá bộ đệm, rẻ hơn nhiều so với gửi lại từ đầu. Số token dưới câu trả lời ghi tổng và phần đọc từ bộ đệm.
- **Ứng dụng AI biết các công cụ MCP chỉ đọc.** Máy chủ MCP giờ ghi rõ điều đó cho từng công cụ, nên những ứng dụng hỏi xin phép theo thông tin này có thể bớt hỏi.
- **Chữ mờ và công tắc đang tắt dễ nhìn hơn** ở cả theme tối và sáng.
- **Tìm kiếm không cần gõ dấu.** Gõ "tep tam" cũng ra "Tệp tạm", ở mọi trang có ô tìm kiếm.
- **Lần mở đầu tiên theo Windows.** Trên máy mới, app chọn tiếng Việt nếu Windows có tiếng Việt hoặc máy đặt múi giờ Việt Nam, còn lại chọn tiếng Anh, và dùng theme sáng hay tối như Windows. Máy đang dùng app thì giữ nguyên.
- **Một phần gặp lỗi không còn làm tắt cả app.** Khi việc đọc một ứng dụng, một thư mục hay một dịch vụ gặp lỗi không lường trước, chỉ việc đó báo lỗi (chi tiết nằm trong Cài đặt → Nhật ký), phần còn lại chạy tiếp. Số liệu ở Hiệu năng và Tiến trình tự đo lại sau vài giây.

### Sửa lỗi

- **Trợ lý AI trả lời dài không còn giật.** Chữ đang chạy được gom lại và vẽ tối đa khoảng 16 lần mỗi giây thay vì vẽ lại cả câu trả lời sau từng mẩu chữ.
- **Cửa sổ không còn khựng khi hỏi ổ đĩa.** Kiểm tra đường dẫn (ví dụ mục Path trỏ tới ổ mạng đã ngắt), mở nhánh trong lúc quét Ổ cứng, đóng kết quả quét và mở log không còn chạy trên luồng của cửa sổ.
- **Mở lại từ thanh tác vụ là có số mới ngay.** Trước đây các con số có thể đứng yên tới 5 giây, hoặc tới một phút tuỳ cài đặt.
- **Cửa sổ không còn mở to hơn màn hình laptop.** Trên màn hình nhỏ hoặc đặt tỉ lệ 125–150%, thanh trạng thái và thông báo từng nằm khuất dưới thanh tác vụ.
- **Thoát app không còn cắt ngang việc đang chạy.** Khi đang xoá tệp, dọn dẹp, đổi dịch vụ hay chờ trình gỡ, app hỏi trước khi thoát; "Cập nhật ngay" và "Mở lại bằng quyền Admin" đợi việc đó xong.
- **Biểu đồ Hiệu năng có cả lúc cửa sổ ẩn.** Mở lại cửa sổ sau khi ẩn xuống khay, thu nhỏ hoặc tạm dừng cập nhật, biểu đồ hiện số liệu app đã đo trong lúc đó thay vì một đường thẳng nối qua khoảng trống.
- **Chọn Không / Huỷ khi Windows hỏi xoá vĩnh viễn được báo đúng.** Khi chuyển vào Thùng rác một thư mục quá lớn (hoặc trên ổ không có Thùng rác), Windows hỏi có xoá vĩnh viễn không; chọn Không / Huỷ thì thư mục được giữ nguyên, app báo "Chưa xoá: thao tác bị huỷ hoặc bỏ qua…" thay cho "bị khoá hoặc không đủ quyền" hay một mã lỗi, và không hỏi lại cho từng thư mục (trang Ổ cứng, popup xoá của trợ lý AI, gỡ cài đặt, tab Còn sót lại).
- **Không còn tích nhầm được thư mục chung khi gỡ.** Nếu một ứng dụng khai thư mục cài đặt là thư mục chung (như AppData, Program Files trên bất kỳ ổ nào, thư mục Windows, Documents), hoặc là thư mục có ứng dụng khác cài bên trong (như thư viện game Steam), popup gỡ cài đặt hiện thư mục đó là "không dọn" và không cho tích; tab Còn sót lại cũng không liệt kê nó.
- **Hàng ở Tổng quan không còn trôi khi vừa tắt một mục.** Widget "Khởi động tốn RAM nhất" giữ nguyên chỗ của mục bạn vừa tắt, như ở trang Khởi động, nên bấm thêm lần nữa không tắt nhầm chương trình bên dưới.
- **Đóng danh sách kiểu khởi động mà không chọn thì giữ kiểu cũ.** Ở trang Dịch vụ, đi bằng phím mũi tên trong danh sách đang mở rồi bấm ra ngoài hay bấm Esc thì dịch vụ giữ nguyên kiểu đang có.
- **Cập nhật không thành thì app vẫn mở.** Khi bạn chọn Không ở câu hỏi của Windows hoặc bộ cài không chạy được, app giữ nguyên cửa sổ và báo lý do thay vì biến mất. App còn mở ở một tài khoản Windows khác thì app nói rõ trước khi tải.
- **Ô xoá dữ liệu khi gỡ app xoá đúng dữ liệu của app.** Tích ô này trong bộ gỡ thì cấu hình AI, cuộc trò chuyện, lịch sử và log của app được xoá hết thay vì còn nằm lại; chương trình MCP luôn được xoá khi gỡ. Các mục khởi động đang tắt mà app cất giữ thì không bị xoá, bộ gỡ có báo.
- **Trợ lý AI không đề xuất kết thúc nhầm chương trình.** Windows dùng lại số PID, nên popup đề xuất so cả tên lẫn lúc mở của tiến trình với lúc trợ lý viết: không còn đúng thì hàng đó không chọn được. Đề xuất viết trước lần Windows khởi động gần nhất thì không mục nào được tích sẵn.
- **Thẻ đề xuất của trợ lý AI luôn khớp với popup.** Trước đây thẻ có lúc ghi 0 mục, mở nhầm danh sách của thẻ khác hoặc có nút bấm không phản hồi. Đề xuất viết dở hoặc không đọc được thì thẻ nói rõ.
- **Trợ lý AI hiện đúng đường dẫn Windows.** `C:\Users\An\.gradle` hay `D:\Game\_CommonRedist` từng hiện thiếu dấu `\` trước dấu chấm và gạch dưới.
- **Nút "Hỏi AI" giữ lại câu bạn đang gõ dở.** Khung chat cũng cuộn tới câu vừa hỏi, và mở Cài đặt rồi quay lại thì vẫn ở đúng chỗ đang đọc.
- **Không còn dòng "{input} → {output} token" dưới câu trả lời.** Dòng này hiện khi máy chủ AI tuỳ chỉnh không báo số token.
- **Kết thúc nhóm WebView2 không còn làm trắng cửa sổ của app.** Trang Tiến trình, trang Cổng và đề xuất của trợ lý AI giữ lại các tiến trình đang vẽ cửa sổ của app, các tiến trình WebView2 khác vẫn kết thúc được.
- **`svchost` chứa dịch vụ Windows cần để chạy không kết thúc được nữa.** Trước đây một phím Delete trên nhóm này có thể làm Windows tự khởi động lại. Thông báo nêu tên dịch vụ và chỉ sang trang Dịch vụ.
- **Kết thúc cả nhóm hay cả cây nhanh hơn và báo đúng.** App kết thúc mọi tiến trình trong một lượt thay vì chờ từng cái, kể cả tiến trình con vừa sinh ra; tiến trình tự thoát theo tiến trình chính không còn bị tính là lỗi.
- **Danh sách tiến trình đang tạm dừng không còn làm kết thúc nhầm.** Kết thúc, Khởi động lại và Đặt độ ưu tiên chỉ tác động tới đúng tiến trình bạn thấy trên hàng; số PID đã sang chương trình khác thì app báo tiến trình đã thoát.
- **Giải phóng cổng báo theo đúng tình trạng của cổng.** Cổng đã trống là thành công, kể cả khi chương trình vừa tự thoát; chương trình mở lại ngay và giữ cổng tiếp thì app nói rõ.
- **Đề xuất kết thúc ứng dụng của trợ lý AI xử lý đủ mọi tiến trình.** Trước đây ứng dụng có hơn 40 tiến trình chỉ được kết thúc một phần.
- **Khởi động lại giữ đúng thư mục làm việc và biến môi trường.** Chương trình mở bằng đường dẫn tương đối như `node server.js` trước đây thoát ngay sau khi mở lại mà app vẫn báo thành công. Giờ app báo rõ khi chương trình thoát ngay kèm mã lỗi, và chờ tới 30 giây nếu bản cũ đóng chậm.
- **Cửa sổ không còn trắng khi WebView2 gặp sự cố.** Phần hiển thị của app thoát giữa chừng (thiếu bộ nhớ, bị kết thúc từ ngoài) thì trang tự tải lại; cả WebView2 thoát thì app tự mở lại sau khi làm xong việc đang chạy.
- **Cột Đĩa ở trang Tiến trình đo đúng ổ đĩa.** Trước đây số này tính cả mạng và dữ liệu đọc từ bộ nhớ đệm nên có thể chỉ nhầm chương trình; giờ thường thấp hơn trước và gần với trang Hiệu năng. Trợ lý AI và MCP dùng cùng số này.
- **Trang Khởi động thấy đúng Zalo, Discord và các app mở qua tệp trung gian.** RAM và trạng thái tính cả bản đang chạy trong thư mục phiên bản, thay vì "Không chạy". Mục chạy qua cmd, PowerShell hay rundll32 ghi "Không rõ".
- **RAM của dịch vụ dùng chung `svchost` chỉ tính một lần.** Tổng RAM khi chọn nhiều dịch vụ và danh sách "Tốn RAM nhất" không còn cộng lặp; số PID đã sang chương trình khác không còn tính cho dịch vụ.
- **Chế độ Cây ở trang Tiến trình xếp đúng tiến trình mẹ.** Khi Windows dùng lại PID, tiến trình từng nằm dưới một chương trình không liên quan, có lúc mất cả nhánh.
- **Tạm dừng cập nhật không còn làm các trang trống.** Mở trang Tiến trình, Hiệu năng hay Cổng, hoặc bấm Làm mới lúc đang tạm dừng thì app đọc số liệu một lần; cạnh đó có dòng "Đã tạm dừng cập nhật" với nút Tiếp tục.
- **Trang Cổng chỉ báo "đang trống" khi cổng thật sự mở được.** App đọc được danh sách cổng rồi mới báo, và nói rõ khi Windows giữ chỗ cổng đó (Hyper-V, WSL, Docker) hoặc có chương trình đang giữ mà chưa nghe.
- **Giải phóng được cổng của chương trình đã thoát.** Cổng còn bận vì một tiến trình con giữ thì trang Cổng nêu tên tiến trình con và kết thúc được nó sau khi bạn xác nhận.
- **Đề xuất đóng cổng của trợ lý AI có tên chương trình ngay lần đầu.** Trước đây lần mở đầu tiên thường ghi "?" và không chọn được cổng nào.
- **Bảng cổng không còn bị ép mất khi cửa sổ thấp.** Thẻ "Công cụ lập trình & máy chủ" co lại trước.
- **Bật lại dịch vụ giữ đúng kiểu "Tự động (trễ)".** Tắt rồi bật một dịch vụ ở trang Khởi động không còn đổi nó sang "Tự động". Dịch vụ của Microsoft bạn vừa tắt vẫn nằm trong danh sách ở dạng đã tắt, để bật lại ngay tại đó.
- **Đổi được kiểu khởi động của dịch vụ riêng theo tài khoản.** Với dịch vụ có tên dạng `cbdhsvc_ed6e0`, thay đổi trước đây bị Windows từ chối hoặc mất khi đăng xuất. Giờ app đổi cho mọi tài khoản, có hiệu lực từ lần đăng nhập sau, và danh sách hiện đúng tên của dịch vụ.
- **Thông báo về dịch vụ nói đúng điều đã xảy ra.** Dịch vụ dừng chậm được báo "vẫn đang dừng" và hàng tự cập nhật khi xong. Dịch vụ mà Windows không cho đặt "Tự động (trễ)", như Print Spooler, được báo rõ thay vì âm thầm thành "Tự động". Dừng cùng lúc nhiều dịch vụ phụ thuộc nhau không còn báo lỗi oan, và app đã có quyền Admin thì không còn khuyên mở lại bằng quyền Admin.
- **Danh sách khởi động và dịch vụ không còn cũ.** App đọc lại khi bạn mở Tổng quan, Khởi động, Dịch vụ hoặc hiện lại cửa sổ sau hơn 90 giây, và sau khi gỡ ứng dụng. Popup đề xuất của trợ lý AI luôn đối chiếu với trạng thái lúc đó; số liệu Dọn dẹp quá 25 phút được quét lại để bạn xem trước khi xoá.
- **Thẻ ở Tổng quan mở đúng danh sách.** "Dịch vụ đang chạy", "Dịch vụ tự động bên thứ ba" và "Mục khởi động bên thứ ba tốn RAM nhất" mở trang đã lọc sẵn, chữ tìm kiếm cũ không còn che mất mục.
- **Trang Khởi động liệt kê đủ và đúng hơn.** Có thêm mục RunOnce 32-bit; tác vụ có lịch "khi đăng nhập" đang tắt không còn được tính là chạy lúc đăng nhập.
- **Trang Biến môi trường không báo "không tồn tại" khi chưa chắc.** Mục nằm trên ổ mạng hoặc ổ rời đang rút ra được ghi đúng như vậy và không bị gom vào nút bỏ mục hỏng. Mục có %TÊN% trong biến kiểu REG_SZ được báo là không có tác dụng, kèm nút "Sửa kiểu biến". Biến vừa tạo được dùng ngay khi mở rộng %TÊN%, không cần mở lại app.
- **Bấm lại được đúng biến vừa rời đi.** Trên trang Biến môi trường, sau khi bấm thêm biến mới hoặc xoá một biến, bấm vào hàng đang sáng sẽ mở lại chi tiết thay vì không có gì xảy ra.
- **Trang Ổ cứng đo được thư mục OneDrive và các thư mục đám mây khác.** Trước đây chúng hiện 0 B như một liên kết. Tệp chỉ có trên mạng được tính bằng phần đang chiếm trên máy và không bị tải về; xoá một mục trong đó thì app nói rõ bản trên mạng cũng mất.
- **Dọn dẹp hay xoá xong thì trang Ổ cứng có số mới.** Dọn cache của trình duyệt (hàng trăm thư mục), làm trống Thùng rác hoặc chuyển mục vào Thùng rác đều được cập nhật vào kết quả quét đang mở, và mục vừa xoá không hiện lại khi quét cả ổ ngay sau đó.
- **Dừng quét không còn để vòng xoay chạy mãi.** Thư mục chưa đo xong ở trang Ổ cứng có nhãn "chưa đo hết".
- **Gõ sai đường dẫn không làm mất kết quả quét đang xem.** Trang Ổ cứng chỉ thay kết quả khi đã mở được thư mục mới; bấm "Quét lại" thì các thư mục đang mở vẫn mở.
- **Quét được ổ mạng ngay từ thẻ của nó.** Bấm vào ổ mạng ở trang Ổ cứng để quét, kể cả khi app chạy quyền Admin; ổ không trả lời thì có nút "Huỷ".
- **Thư mục chứa tệp dùng chung không còn trông như trống.** Khi quét cả ổ, thư mục như `Windows\Fonts` có nhãn "dùng chung tệp" ghi số tệp và dung lượng đã tính ở thư mục khác.
- **Không xoá nhầm mục nằm cạnh khi tên có dấu chấm hoặc khoảng trắng ở cuối.** Windows hiểu tên như vậy thành một mục khác, nên trang Ổ cứng vẫn hiện và đo mục đó nhưng không xoá, và nói rõ lý do.
- **Thư mục hệ thống ở ổ khác cũng không xoá nhầm được.** Hồ sơ tài khoản đã chuyển sang thư mục khác và bản Windows cài trên ổ khác nay được bảo vệ như trên ổ C.
- **Xoá và dọn dẹp không còn chạy chồng lên nhau.** Đang dọn mà bấm xoá (hoặc ngược lại) thì app cho biết việc kia chưa xong, thay vì làm cả hai cùng lúc và tính sai dung lượng giải phóng.
- **Hộp xác nhận kể tên những gì sẽ bị tác động.** Dọn dẹp, Còn sót lại, Dịch vụ và Khởi động liệt kê các mục đã chọn kèm dung lượng, và ghi rõ mục nào đang bị bộ lọc hoặc ô tìm ẩn. Dòng đếm của trang Dọn dẹp và tab Còn sót lại có nút "Hiện" để xem chúng.
- **Dọn được cả khi kết quả quét đã cũ.** Để trang Dọn dẹp mở quá lâu rồi bấm Dọn, app quét lại trước rồi mới hỏi, thay vì hỏi xong mới báo lỗi; các thư mục bạn đã chọn lẻ vẫn được giữ.
- **Mục dọn dẹp không còn kẹt ở "đang đo…".** Trang Dọn dẹp và popup dọn dẹp nhận số liệu ngay khi đo xong; tổng còn thiếu thì ghi dấu "≥".
- **Thư mục tạm đã chuyển đi nơi khác được dọn.** Nếu biến `TEMP` của bạn trỏ tới chỗ như `D:\Temp`, trang Dọn dẹp tính cả thư mục đó. Thư mục là liên kết thì hiện lý do không dọn được ngay từ đầu.
- **Sắp xếp theo Nhóm ở trang Dọn dẹp xếp đúng từng nhóm.** Các mục Lập trình và Khác trước đây nằm lẫn vào nhau.
- **Trang Ứng dụng chờ đúng lúc bạn gỡ xong trong Steam, Riot hay trình duyệt.** Trước đây app báo "vẫn còn trên máy" sau khoảng 5 giây rồi bỏ quên các thư mục bạn đã chọn dọn. Giờ app ghi rõ đang chờ chương trình nào, cho bạn gỡ tiếp ứng dụng khác, và khi gỡ xong (trong 30 phút) thì hỏi có dọn các thư mục đó không.
- **Gỡ được ứng dụng có lệnh gỡ viết khác thường.** Đường dẫn có khoảng trắng mà thiếu dấu ngoặc kép, hay thư mục có ".exe" trong tên, nay vẫn mở đúng trình gỡ.
- **Biết lý do Windows Installer chưa gỡ được.** Thông báo nêu đúng nguyên nhân (bạn đã huỷ, máy đang cài ứng dụng khác, thiếu bộ cài gốc…) thay vì luôn đoán "có thể bạn đã bấm Huỷ", và nhắc khi cần khởi động lại máy.
- **Gỡ app Store chắc chắn hơn.** Không còn báo đã gỡ khi app thật ra vẫn còn, và nút "Thôi chờ" giờ có tác dụng khi Windows gỡ quá lâu.
- **App web và game không còn mượn dung lượng của trình duyệt hay Steam.** Tổng dung lượng ở trang Ứng dụng chỉ tính mỗi thư mục một lần; các app web trùng tên (ví dụ cài từ nhiều hồ sơ Chrome) giờ hiện đủ.
- **"Dùng lần cuối" ghi "không rõ" khi không có gì để tra.** Những ứng dụng như vậy không còn bị xếp vào tab "Lâu không dùng"; ứng dụng chưa thấy chạy thì ghi rõ lịch sử của Windows bắt đầu từ ngày nào.
- **Dung lượng 0 B sai ở một số ứng dụng.** Trang Ứng dụng đọc được các đường dẫn viết khác thường trong registry, ghi "thư mục không còn" khi thư mục cài đã mất, và không bị treo vì ổ mạng mất kết nối.
- **Làm mới khi đang đo không còn làm mất số đã đo.** Rời trang Ứng dụng là dừng đo hẳn, và số đo cũ hơn 10 phút được đo lại khi bạn mở lại trang.
- **Tab "Còn sót lại" nhớ mục bạn đã bỏ tích sau mỗi lần quét.** Gỡ xong một ứng dụng trong lúc đang dọn cũng không còn làm mất thông báo kết quả.
- **Tab "Còn sót lại" không nhận nhầm thư mục đang được dùng.** Thư mục chứa chương trình của một dịch vụ còn cài (phần mềm bảo mật, driver…) không bị coi là phần còn sót. Thư mục có phần không đọc được thì có ghi chú và không được tích sẵn.
- **Nhắc lại các thư mục chưa dọn nếu máy khởi động lại giữa chừng.** Trình gỡ khởi động lại máy thì lần sau mở trang Ứng dụng, app nhắc và dẫn tới tab "Còn sót lại".
- **Tốc độ CPU là tốc độ thật.** Trước đây trên nhiều máy số này đứng yên ở mức cơ bản; giờ thấy được cả lúc CPU tăng tốc (máy thử: 2,99 GHz thay vì 2,00 GHz). Tốc độ cơ bản ở trang Hiệu năng và Cài đặt → Thông tin cũng đúng số nhà sản xuất khai báo.
- **Biểu đồ ngắt nét ở khoảng không đo.** Lúc máy ngủ, hoặc khi chọn không lấy mẫu lúc ẩn, biểu đồ để trống khoảng đó thay vì kẻ một đường thẳng như thể vẫn có số.
- **GPU vẫn đúng sau khi cài lại driver hoặc gắn thêm card.** Trước đây tải GPU nằm ở 0 % tới khi mở lại app; giờ app tự nhận ra trong khoảng 10 giây và giữ nguyên biểu đồ của card đó.
- **Ổ cắm vào lúc app đang mở có đủ tên và dung lượng.** Ổ USB, thẻ nhớ không cho biết loại thì ghi "–", không còn bị ghi là SSD hay HDD.
- **Trang Hiệu năng → Mạng ghi tên card thay cho một dãy 17 chữ số.** Trợ lý AI và MCP cũng nhận tên card khi xem lịch sử, và thẻ Mạng ở Tổng quan không còn cắt mất tên kết nối.
- **Bộ đếm hiệu năng của Windows bị hỏng thì app nói rõ.** GPU (kể cả của từng tiến trình) và đĩa hiện "–" kèm cách sửa thay vì 0, và app tự thử đọc lại mỗi phút.
- **Mục khởi động nằm trên máy khác không còn làm trang Khởi động đứng chờ.** Khi máy đó đang tắt, hai trang Khởi động và Dịch vụ từng phải chờ khoảng 8–21 giây mỗi lần đọc. App không đọc tệp trên mạng nữa và ghi "Tệp trên mạng" ở cột Nhà phát hành.
- **Số liệu vẫn chạy khi hộp chọn thư mục đang mở.** Trước đây biểu đồ, tiến độ quét và câu trả lời của trợ lý AI đứng lại tới khi bạn chọn xong thư mục.
- **Trợ lý AI tra cứu máy được khi dùng DeepSeek, Gemini hay OpenRouter.** Trước đây câu hỏi nào cần tra cứu cũng kết thúc bằng lỗi HTTP 400. Máy chủ vẫn không nhận tra cứu thì trợ lý trả lời với những gì đã có và nói rõ điều đó.
- **Một câu bị từ chối hoặc không có câu trả lời không còn làm hỏng cả cuộc trò chuyện.** Trước đây các câu hỏi sau cũng bị từ chối hoặc báo lỗi HTTP 400 tới khi bạn mở cuộc mới. Khi Claude từ chối, app hiện cả lý do.
- **Đổi ngôn ngữ, hoặc bật / tắt "Cho trợ lý tự tra cứu máy", giữa cuộc trò chuyện với Claude không còn gây lỗi HTTP 400 ở mọi câu sau.**
- **Máy chủ AI quá tải, giới hạn tốc độ hay rớt mạng trong chốc lát thì trợ lý tự thử lại tối đa hai lần.** Khung trò chuyện hiện "đang thử lại", và những gì đã tra cứu không bị mất. Hết tiền trong tài khoản thì báo riêng, không còn bảo thử lại sau ít phút.
- **Claude Opus 5.6, Sonnet 5.6 và Fable 5 cũng được chuyển sang model dự phòng khi từ chối nhầm.** Danh sách model của Claude không còn dừng ở 20 model đầu.
- **Câu trả lời đã đủ từ máy chủ tuỳ chỉnh không còn bị bỏ vì thiếu dấu kết thúc.** Khi máy chủ báo lỗi, lý do của nó cũng hiện ra ở nhiều kiểu máy chủ hơn.
- **Nút Dừng của trợ lý dừng ngay.** Trước đây bấm Dừng lúc máy chủ AI chưa trả lời hoặc lúc trợ lý đang quét thư mục thì trợ lý vẫn chờ, có khi tới 2 phút, và chưa gửi được câu mới. Giờ lượt hỏi kết thúc ngay.
- **Trợ lý chạy được sau proxy và trong mạng công ty.** Trợ lý dùng proxy và chứng chỉ của Windows, nên kết nối được khi mạng công ty hoặc phần mềm diệt virus kiểm tra HTTPS. Đổi cài đặt mạng không cần mở lại app.
- **Lỗi kết nối của trợ lý nói rõ nguyên nhân.** Không tìm thấy máy chủ, máy chủ chưa chạy, chứng chỉ không được tin, proxy chặn, không trả lời quá lâu hay mất kết nối giữa chừng: mỗi trường hợp một câu riêng, thay cho "Không kết nối được" chung chung.
- **Trợ lý không còn bỏ cuộc sớm với model chạy trên máy.** Model chạy bằng CPU có thể mất vài phút mới có chữ đầu tiên; trợ lý giờ chờ tới 10 phút thay vì 2 phút.
- **Biết khi Ollama chỉ đọc một phần câu hỏi.** Mặc định Ollama cắt bớt câu hỏi dài mà không báo, nên câu trả lời sai lệch. Cài đặt trợ lý giờ có gợi ý tăng độ dài ngữ cảnh, và câu trả lời bị ảnh hưởng có ghi chú bên dưới.
- **Trợ lý nhớ câu hỏi bị dừng hoặc mất kết nối, và có nút "Thử lại".** Trước đây bấm Dừng hoặc gặp lỗi mạng là trợ lý quên câu đó dù nó vẫn trên màn hình. Giờ hỏi tiếp được từ phần đã trả lời, câu hỏi chưa có chữ trả lời nào thì quay lại ô nhập, và "Thử lại" gửi lại kèm đúng dữ liệu của trang.
- **Câu trả lời bị cắt có ghi chú và nút "Viết tiếp".** Trước đây câu trả lời hết độ dài tối đa trông như đã xong. Bước tra cứu bị dừng cũng không còn quay mãi.
- **Rời cuộc trò chuyện lúc trợ lý đang trả lời thì hỏi trước.** Mở cuộc mới hoặc cuộc đã lưu không còn âm thầm bỏ câu trả lời dở.
- **Bôi đen và bấm được trong câu trả lời đang viết.** Trước đây chữ vừa bôi đen bị mất ngay vì câu trả lời được vẽ lại liên tục. Một câu trả lời bị lặp dài bất thường cũng không còn làm hỏng khung trò chuyện.
- **Trợ lý không còn xếp nhầm kho cache lớn nhất vào "mục nhỏ hơn".** Khi trang Dọn dẹp chưa đo xong, câu trả lời nêu tên các mục chưa rõ dung lượng và giờ quét. Lần quét cũ hơn 30 phút thì trợ lý quét lại.
- **Hỏi trợ lý về một cổng thì cả TCP lẫn UDP đều được kiểm tra.** Trước đây một cổng chỉ dùng UDP bị trả lời là không có chương trình nào dùng. Danh sách dịch vụ và mục khởi động dài giờ cũng được xem đủ thay vì bị cắt giữa chừng.
- **Nhiều phiên agent cùng dùng được dữ liệu của app.** Tối đa 16 phiên thay vì 4. Khi hết chỗ, agent được báo là app đang bận thay vì "app chưa mở", và khi app mở lại (cập nhật, chạy bằng quyền Admin) agent tự nối lại.
- **Cài đặt → Agent (MCP) báo đúng khi tệp máy chủ MCP bị mất.** Trước đây vẫn ghi "Có sẵn trong app". Giờ có cảnh báo và nút "Giải nén lại". Trang này cũng báo khi agent chưa đọc được số liệu đang chạy của app.
- **Theme sáng được nhớ đúng.** Trước đây mỗi lần mở app với theme sáng, Cài đặt → Giao diện vẫn đánh dấu Tối, bấm Tối không có tác dụng và biểu đồ dùng nét của theme tối.
- **Shift+bấm chọn đúng dải hàng bạn thấy.** Sau khi sắp xếp, lọc, hoặc khi trang Dọn dẹp đang đo tiếp, dải chọn trước đây có thể gồm cả hàng khác.
- **F5 và Ctrl+R làm mới mọi trang có nút làm mới.** Trước đây không có tác dụng ở Cổng, Ổ cứng, Dọn dẹp, và ở tab "Còn sót lại" thì đọc lại nhầm danh sách.
- **"Để sau" ở popup cập nhật không còn giấu luôn các bản mới hơn.** App nhắc lại sau một ngày, hoặc ngay khi có bản mới hơn. "Bỏ qua bản này" cũng chỉ bỏ qua đúng bản đó.
- **Ctrl+F và F3 không còn mở thanh tìm của trình duyệt ở các trang dạng bảng.** Thanh đó chỉ thấy các hàng đang hiện nên hay báo không tìm thấy. App cũng thôi lưu và gợi ý lại những gì đã gõ vào ô cài đặt.
- **Đóng menu chuột phải xong là dùng tiếp được bàn phím.** Trước đây ở Ứng dụng, Dọn dẹp, Biến môi trường và Cổng, phím mũi tên, Space và Enter không còn tác dụng cho tới khi bấm lại vào bảng.
- **Esc đóng ngăn chi tiết đang nằm đè lên bảng.** Nút đóng của ngăn ghi "Đóng (Esc)" nhưng phím này không có tác dụng ở Dọn dẹp, Ứng dụng và Biến môi trường. Mục đang gõ dở ở ô thêm của Biến môi trường cũng không còn mất khi đóng ngăn.
- **Enter và Delete trên tiêu đề cột không còn tác động tới hàng đang chọn.** Ở Tiến trình và Ổ cứng, Enter mở chi tiết thay vì sắp xếp, còn Delete mở câu hỏi kết thúc hoặc xoá.
- **Cỡ và thời gian viết đúng kiểu số của ngôn ngữ.** Cỡ sát mức đơn vị kế tiếp không còn hiện thành "1.024 KB", và thời gian ở nút làm mới dùng dấu phẩy khi app ở tiếng Việt.
- **Icon Bộ nhớ hiện đúng trên Windows 10.** Trước đây là một ô vuông rỗng.
- **RAM khả dụng không còn ghi là "còn trống"** ở Hiệu năng và Tiến trình, vì đó là hai con số khác nhau. Ở bản tiếng Anh, tên trang Khởi động, Ổ cứng và Dọn dẹp nay khớp với thanh bên.
- **Danh sách bị thiếu mà không nói.** Khi một phần dịch vụ, tác vụ theo lịch hay ứng dụng Microsoft Store không đọc được, trang Khởi động, Dịch vụ và Ứng dụng giờ báo là danh sách đang thiếu.
- **Nhật ký ghi đủ hơn.** Mỗi mục dọn dẹp có một dòng riêng (xoá được bao nhiêu, mục nào lỗi), và các thao tác thất bại với mục khởi động, dịch vụ, tiến trình, ứng dụng, phần còn sót và biến môi trường cũng được ghi kèm lý do. Trước đây nhiều lỗi chỉ hiện trên màn hình rồi mất.
- **Bảng không còn thanh cuộn ngang thừa.** Khi mọi cột đã vừa cửa sổ, các bảng vẫn có một thanh cuộn ngang chỉ nhích được vài điểm ảnh.
- **Trang Ổ cứng không còn hiện bảng trống khi quét lại.** Trước đây đóng kết quả lúc đang cuộn xuống dưới rồi quét tiếp thì cây thư mục có thể trống cho tới khi bạn cuộn.

### Bảo mật

- **Cửa sổ có quyền quản trị hỏi bằng hộp thoại của Windows trước việc không lấy lại được.** Xoá vĩnh viễn, đổi biến hệ thống, gỡ gói Store của mọi tài khoản và bật lại mục khởi động của cả máy từ bản sao cũ chỉ chạy sau khi bạn đồng ý ở hộp thoại ghi rõ từng mục. Mục nào bị thay bằng mục khác trong lúc hỏi thì không bị xoá.
- **Chỉ đổi mục khởi động và dịch vụ đúng như lần quét gần nhất.** Mục đã khác đi từ lúc quét thì app nhắc bấm Làm mới thay vì áp dụng theo thông tin cũ.
- **Công cụ Windows và thư mục không còn mở qua liên kết tệp của tài khoản.** Dịch vụ (services.msc), Task Scheduler, thư mục Startup (trang Dịch vụ, Khởi động, Lối tắt ở Tổng quan) và "Mở thư mục cài đặt" ở trang Ứng dụng được mở thẳng từ thư mục Windows, nên chương trình đã sửa cách mở tệp `.msc` / thư mục của tài khoản không mượn được app để chạy với quyền Admin.
- **Bật lại mục khởi động và hoàn tác biến hệ thống an toàn hơn.** Mục RunOnce / Policy của cả máy khi tắt được cất ở nơi chỉ Admin sửa được, và bật lại không ghi đè mục khác trùng tên. Hoàn tác một biến hệ thống thì app cho xem sẽ thêm lại, bỏ hay thay gì rồi mới hỏi.
- **Nhãn Microsoft không còn dựa vào lời tự khai.** Mục khởi động và dịch vụ chỉ được coi là của Microsoft khi tệp nằm trong thư mục Windows hoặc có chữ ký số hợp lệ của Microsoft; mục mượn chương trình của Windows (rundll32, cmd…) để chạy thứ khác thì luôn hiện, và cột Nhà phát hành ghi "Qua rundll32.exe" thay cho tên Microsoft. Dòng đếm của trang Khởi động ghi số mục của Microsoft đang ẩn.
- **Chương trình đặt tên giống tiến trình Windows kết thúc được.** Tên như lsass.exe chỉ được bảo vệ khi chạy từ thư mục hệ thống; chạy từ nơi khác thì ngăn chi tiết của trang Tiến trình có cảnh báo.
- **Lịch sử biến môi trường được mã hoá.** Các giá trị cũ mà app giữ để hoàn tác không còn nằm ở dạng chữ thường trên đĩa; nút "Xoá lịch sử" ở ngăn tổng quan của trang Biến môi trường xoá hết chúng.
- **Cửa sổ có quyền quản trị chạy ở chế độ riêng tư.** Nó không dùng dữ liệu trình duyệt lưu trong tài khoản của bạn. Ngôn ngữ, chủ đề, độ rộng cột và các tuỳ chọn khác vẫn được giữ; riêng câu hỏi trước khi kết thúc tiến trình luôn hiện lại. Nếu WebView2 trên máy chỉ cài cho riêng tài khoản của bạn, app nhắc điều đó trước khi mở lại bằng quyền quản trị.
- **Cửa sổ có quyền quản trị không nạp tiện ích của chương trình khác.** Chọn thư mục ở Ổ cứng, Biến môi trường và Cài đặt dùng danh sách riêng của app, gõ hoặc dán đường dẫn vào cũng được. "Thuộc tính" do Explorer của bạn mở.
- **App ghi dữ liệu của mình bằng quyền thường.** Khi chạy với quyền quản trị, app vẫn ghi cấu hình, log, lịch sử và cuộc trò chuyện bằng quyền thường của tài khoản bạn. Vì vậy thư mục log ở Cài đặt → Nhật ký phải là nơi tài khoản của bạn ghi được mà không cần quyền quản trị.
- **Có quyền quản trị thì chỉ xoá đúng thư mục thật.** Khi app chạy với quyền quản trị, một mục nằm sau liên kết thư mục hoặc ổ ánh xạ không bị xoá nữa; app nói rõ lý do và cách xoá từ cửa sổ quyền thường (trang Ổ cứng, popup xoá của trợ lý AI, gỡ cài đặt, tab Còn sót lại).
- **Trình gỡ của ứng dụng luôn mở bằng quyền thường.** Khi app đang chạy với quyền quản trị, Gỡ cài đặt và Sửa đổi ở trang Ứng dụng không trao quyền đó cho trình gỡ nữa; trình gỡ nào cần thì Windows hỏi, giống Cài đặt của Windows. Steam hay trình khởi chạy game mở lên khi gỡ cũng không còn chạy bằng quyền quản trị.
- **Bộ cài bản mới được khoá từ lúc kiểm tra tới lúc chạy.** Chương trình khác không thay được tệp bộ cài sau khi app đã kiểm chữ ký.
- **Báo rõ khi app chạy bằng tài khoản khác.** Nếu ở câu hỏi quyền của Windows bạn nhập mật khẩu của một tài khoản quản trị khác, đầu mỗi trang có dòng ghi dữ liệu đang hiện là của tài khoản nào. Khi đó Dọn dẹp và Còn sót lại không tích sẵn thư mục của tài khoản kia, và app Store cài riêng cho tài khoản đó không gỡ được từ đây.
- **Không gỡ nhầm app Store của tài khoản khác.** Tab Còn sót lại chỉ cho gỡ gói mà không còn tài khoản nào dùng; gói đang cài cho người khác thì ghi rõ tên họ và không tích được. Ô "chọn tất cả" chỉ tích thư mục, gói phải tích từng cái.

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
