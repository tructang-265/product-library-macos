# Product Library cho macOS

Ứng dụng SwiftUI cho một không gian Product cá nhân, lấy quy trình thu nhận và phân loại tài liệu của Paperless-ngx làm tham chiếu. Dữ liệu được lưu trong
`~/Library/Application Support/Product Library`. Sao lưu cả thư mục để giữ sổ yêu cầu,
lịch sử BRD và tệp đính kèm.

## Luồng sử dụng

Màn hình Yêu cầu hiện hành hiển thị đề xuất chờ duyệt và các yêu cầu có hiệu lực.
Có thể thử tình huống hoàn tiền 7 → 14 ngày bằng nút Thử dữ liệu mẫu.
Thay đổi trong chế độ mẫu chỉ giữ trong phiên hiện tại.

1. Nhập một hoặc nhiều tệp vào Hộp thư đến. Xem trước PDF hoặc ảnh, sửa loại tài liệu, tag và ghi chú, rồi đánh dấu đã phân loại.
2. Tạo đề xuất với mã yêu cầu, nội dung mới, lý do và vị trí dẫn nguồn.
3. Duyệt đề xuất để tự động phát hành BRD mới. Mở lại bản cũ hoặc xuất Markdown ở mục Phiên bản BRD.
4. Mục Tài liệu nên đọc ưu tiên nguồn của các thay đổi đã duyệt. Mục Rà soát lưu trữ hiển thị tài liệu đã thêm trên sáu tháng và chưa được dùng làm nguồn.

Tìm kiếm nội dung hỗ trợ PDF có lớp văn bản và các tệp UTF-8 dạng TXT, Markdown, CSV. OCR dùng Apple Vision cho ảnh và tối đa 20 trang scan mỗi PDF. Có thể đọc lại nội dung từ menu Thao tác khi tác vụ hết thời gian.
Gợi ý và rà soát dùng quy tắc cục bộ. Bản này có một BRD cho cả không gian.

## Grill with Docs

Chọn tài liệu nguồn, nhập chủ đề và đi qua bốn vòng rà soát. Nếu Apple Intelligence có sẵn trên macOS 26 trở lên, có thể bật câu hỏi theo ngữ cảnh từ tài liệu, thuật ngữ và câu trả lời trước. App dùng câu hỏi hướng dẫn khi model không khả dụng. Biên bản, quyết định và thuật ngữ được lưu trong thư viện. Có thể tạo đề xuất BRD từ quyết định, sau đó duyệt trong mục Thay đổi yêu cầu.

Cài skill Codex vào dự án khi cần dùng bên ngoài Mac app:

```sh
npx skills add https://github.com/mattpocock/skills --skill grill-with-docs --skill grilling --skill domain-modeling --agent codex --yes
```

## Bàn giao

Mở mục Bàn giao, nhập mục tiêu phiên sau và chọn các đề xuất hoặc tài liệu liên quan.
App tạo Markdown có mốc thời gian, trạng thái đề xuất, bản BRD hiện hành, mã tra cứu
và skill gợi ý. Có thể chỉnh bản xem trước, sao chép nội dung hoặc chỉ lưu vào thư mục
tạm của macOS để chuyển đường dẫn cho agent khác. Những mẫu như email và token thông
dụng được ẩn tự động. Kiểm tra lại thông tin nội bộ trong bản xem trước.

## Build và kiểm tra

Cần Swift toolchain và macOS 14 trở lên. Build theo kiến trúc máy hiện tại.

```sh
bash build.sh
swiftc -parse-as-library Library.swift TextIndex.swift GrillReview.swift Handoff.swift Check.swift -o library-check
./library-check
```
