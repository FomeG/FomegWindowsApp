// vi – khu vực shell. Khoá dạng 'shell.xxx'.
export default {
  'shell.ui_error': "Có lỗi trong giao diện",

  // chung
  'shell.cancel': 'Huỷ',
  'shell.close': 'Đóng',
  'shell.refresh': 'Làm mới',
  'shell.filter': 'Lọc',
  'shell.chart': 'Biểu đồ',

  // App
  'shell.banner.mock': 'Chế độ xem thử trong trình duyệt – dữ liệu giả lập, không thay đổi gì trên máy.',

  'shell.banner.other_user': 'App đang chạy bằng tài khoản {running}, không phải tài khoản đang đăng nhập Windows ({signed_in}). Mục khởi động, biến môi trường, ứng dụng và thư mục riêng của người dùng trong app đều là của {running}.',

  'shell.quit.title': 'App đang làm dở việc',
  'shell.quit.msg': 'Đang chạy: {jobs}.',
  'shell.quit.cut': 'Thoát bây giờ là dừng giữa chừng.',
  'shell.quit.uninstall': 'Trình gỡ vẫn chạy tiếp, nhưng app sẽ không dọn các thư mục bạn đã chọn.',
  'shell.quit.ok': 'Thoát luôn',

  // Sidebar
  'shell.nav.label': 'Điều hướng',
  'shell.brand.sub': 'GIÁM SÁT HỆ THỐNG',
  'shell.nav.expand': 'Mở rộng thanh bên',
  'shell.nav.collapse': 'Thu gọn thanh bên',
  'shell.nav.group.monitor': 'GIÁM SÁT',
  'shell.nav.group.system': 'HỆ THỐNG',
  'shell.nav.dashboard': 'Tổng quan',
  'shell.nav.processes': 'Tiến trình',
  'shell.nav.performance': 'Hiệu năng',
  'shell.nav.apps': 'Ứng dụng',
  'shell.nav.startup': 'Khởi động',
  'shell.nav.services': 'Dịch vụ',
  'shell.nav.ports': 'Cổng',
  'shell.nav.disk': 'Ổ cứng',
  'shell.nav.cleanup': 'Dọn dẹp',
  'shell.nav.badge.startup': '{n} mục đang bật',
  'shell.nav.badge.services': '{n} dịch vụ đang chạy',
  'shell.nav.ai': 'Trợ lý AI',
  'shell.nav.ai_tip': 'Trợ lý AI (Ctrl+J)',
  'shell.nav.settings': 'Cài đặt',
  'shell.nav.whatsnew': 'Có gì mới',
  'shell.tray.hint_title': 'App vẫn chạy ở khay hệ thống',
  'shell.tray.hint': 'Đóng cửa sổ chỉ ẩn app xuống khay cạnh đồng hồ. Muốn nút đóng thoát hẳn: Cài đặt → Windows.',
  'shell.nav.whatsnew_tip': 'Nhật ký thay đổi của từng phiên bản',

  // StatusBar
  // quyền Admin (admin.svelte.js)
  'shell.safe.title': 'Lần trước app đóng đột ngột khi vừa mở',
  'shell.safe.text': 'Để không bị lại ngay, app chưa đọc gì trên máy. Nếu lỗi đã được sửa trong bản mới, bạn cập nhật được từ đây.',
  'shell.safe.checking': 'Đang kiểm tra bản mới…',
  'shell.safe.latest': 'Bạn đang dùng bản mới nhất ({v}).',
  'shell.safe.found': 'Đã có bản {v}.',
  'shell.safe.failed': 'Không kiểm tra được bản mới: {error}',
  'shell.safe.open': 'Mở app bình thường',
  'shell.safe.see': 'Xem bản {v}',
  'shell.safe.check': 'Kiểm tra bản mới',
  'shell.safe.log': 'Mở nhật ký',
  'shell.safe.log_failed': 'Không mở được nhật ký',
  'shell.safe.hint': 'Màn hình này cũng hiện khi máy tắt hoặc app bị kết thúc trong 20 giây đầu sau khi mở. Khi đó cứ mở bình thường.',
  'shell.admin.relaunch': 'Mở lại bằng quyền Admin',
  'shell.admin.failed': 'Chưa mở lại được bằng quyền Admin',
  'shell.admin.normal': 'Quyền thường',
  'shell.admin.normal_tip': 'App đang chạy bằng quyền thường. Muốn đổi dịch vụ, mục khởi động của cả máy hay biến hệ thống thì bấm vào đây để mở lại bằng quyền Admin.',
  'shell.admin.on': 'Quản trị viên',
  'shell.admin.on_tip': 'App đang có quyền Admin. Đóng cửa sổ là thoát hẳn; lần sau app mở lại bằng quyền thường.',
  'shell.admin.always_tip': 'Máy này không dùng UAC nên app luôn có quyền Admin.',
  'shell.admin.ask_title': 'Mở lại bằng quyền Admin?',
  'shell.admin.ask': 'App sẽ đóng rồi mở lại ở đúng trang này, và Windows hỏi bạn có cho phép không. Kết quả quét, phần đang sửa dở và cuộc trò chuyện chưa lưu sẽ mất.',
  'shell.admin.ask_folder': 'App không nằm trong Program Files nên chương trình khác có thể đã thay tệp của app. Chỉ tiếp tục nếu bạn tin thư mục đang chứa app.',
  'shell.admin.ask_webview': 'WebView2 (phần Windows dùng để vẽ cửa sổ của app) trên máy này chỉ cài cho riêng tài khoản của bạn nên chương trình khác có thể đã thay tệp của nó. Cài Microsoft Edge WebView2 cho mọi tài khoản thì không còn câu nhắc này.',
  'shell.admin.no_ask': 'Không hỏi lại',
  'shell.pick.title': 'Chọn thư mục',
  'shell.pick.path': 'Đường dẫn thư mục, ví dụ D:\\Phim',
  'shell.pick.up': 'Về thư mục chứa',
  'shell.pick.list': 'Thư mục con',
  'shell.pick.empty': 'Không có thư mục con nào',
  'shell.pick.ok': 'Chọn thư mục này',

  'shell.status.label': 'Thanh trạng thái',
  'shell.status.mem': 'Bộ nhớ',
  'shell.status.procs': '{n} tiến trình',
  'shell.status.paused': 'Đã tạm dừng cập nhật',
  'shell.status.resume': 'Tiếp tục',
  'shell.status.waiting': 'Đang chờ dữ liệu…',
  'shell.status.just_now': 'Vừa cập nhật',
  'shell.status.ago': 'Cập nhật {s} giây trước',

  // IntervalSelect
  'shell.interval.label': 'Chu kỳ cập nhật',
  'shell.interval.paused': 'Tạm dừng',
  'shell.interval.secs': '{s} giây',
  'shell.interval.every': 'Mỗi {s} giây',

  // OptionRow
  'shell.opt.soon': 'Sắp có',
  'shell.opt.on': 'Bật',
  'shell.opt.off': 'Tắt',
  'shell.opt.locked': 'Không đổi được',

  // Toggle
  'shell.toggle.pending': 'Đang xử lý…',
  'shell.toggle.on': 'Đang bật – bấm để tắt',
  'shell.toggle.off': 'Đã tắt – bấm để bật',

  // ConfirmModal
  'shell.confirm.title': 'Xác nhận',
  'shell.confirm.ok': 'Đồng ý',
  'shell.confirm.hidden_other': 'Trong đó {n} mục đang bị bộ lọc hoặc ô tìm ẩn.',
  'shell.confirm.hidden_tag': 'đang ẩn',
  'shell.confirm.more_other': 'và {n} mục khác',
  'shell.hidden.n_other': '{n} đang ẩn',
  'shell.hidden.chosen_other': '{n} mục đã chọn đang bị ẩn',
  'shell.hidden.show': 'Hiện',
  'shell.hidden.tip': 'Bộ lọc hoặc ô tìm đang ẩn các mục này, nhưng chúng vẫn được chọn.',

  // BulkBar + summarize()
  'shell.bulk.bar': 'Thao tác với mục đã chọn',
  'shell.bulk.selected': 'Đã chọn',
  'shell.bulk.clear': 'Bỏ chọn',
  'shell.bulk.title': '{verb}: {parts}',
  'shell.bulk.ok': '{n} {unit} thành công',
  'shell.bulk.errors': '{count} lỗi',
  'shell.bulk.none': 'không có thay đổi',

  // Toasts
  'shell.toast.details': 'Chi tiết ({n})',
  'shell.toast.close': 'Đóng thông báo',

  // DataTable
  'shell.table.label': 'Danh sách',
  'shell.table.empty': 'Không có mục nào khớp bộ lọc.',
  'shell.table.check_all': 'Chọn tất cả mục đang hiện',
  'shell.table.sort_by': 'Sắp xếp theo {col}',
  'shell.table.resize_col': 'Kéo để đổi độ rộng cột {col}',
  'shell.table.resize_tip': 'Kéo để đổi độ rộng (bấm đúp để đặt lại)',
  'shell.table.select_row': 'Chọn {name}',

  // SearchBox
  'shell.search.placeholder': 'Tìm…',
  'shell.search.clear': 'Xoá tìm kiếm',
  'shell.search.clear_tip': 'Xoá (Esc)',

  // SplitView / InspectorShell
  'shell.split.resize': 'Kéo để đổi độ rộng ngăn chi tiết',
  'shell.split.resize_tip': 'Kéo để đổi độ rộng',
  'shell.insp.hide': 'Ẩn ngăn chi tiết',
  'shell.insp.close_tip': 'Đóng (Esc)',

  // RamCell
  'shell.ram.shared_tip': 'Tiến trình dùng chung cho {n} dịch vụ – RAM là của cả tiến trình',
  'shell.ram.shared': 'chung {n} DV',
};
