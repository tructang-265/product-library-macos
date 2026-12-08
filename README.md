# Product Library

Ứng dụng desktop cho một không gian Product cá nhân, chạy trên Windows và macOS. Lõi viết bằng Rust, giao diện dùng Tauri 2
(HTML/CSS/JS thuần, không cần Node khi build bằng cargo). Quy trình thu nhận và phân loại tài liệu lấy Paperless-ngx làm tham chiếu.

Dữ liệu nằm trong:

| Hệ điều hành | Thư mục |
|---|---|
| Windows | `%APPDATA%\Product Library` |
| macOS | `~/Library/Application Support/Product Library` |

Sao lưu cả thư mục để giữ sổ yêu cầu, lịch sử BRD và tệp đính kèm. Bản Rust đọc và ghi đúng định dạng `library.json` và `Queue/`
của bản Swift 0.6, nên trên macOS có thể mở tiếp dữ liệu cũ.

## Luồng sử dụng

Màn hình Yêu cầu hiện hành hiển thị đề xuất chờ duyệt và các yêu cầu có hiệu lực.
Nút Thử dữ liệu mẫu mở tình huống hoàn tiền 7 → 14 ngày; thay đổi trong chế độ mẫu chỉ giữ trong phiên hiện tại.

1. Nhập một hoặc nhiều tệp vào Hộp thư đến. Xem trước PDF hoặc ảnh, sửa loại tài liệu, tag và ghi chú, rồi đánh dấu đã phân loại.
2. Tạo đề xuất với mã yêu cầu, nội dung mới, lý do và vị trí dẫn nguồn.
3. Duyệt đề xuất để phát hành BRD mới. Mở lại bản cũ hoặc xuất Markdown ở mục Phiên bản BRD.
4. Tài liệu nên đọc ưu tiên nguồn của các thay đổi đã duyệt. Rà soát lưu trữ liệt kê tài liệu của Project đã thêm trên sáu tháng và chưa được dùng làm nguồn.

Tìm kiếm không phân biệt dấu tiếng Việt ("doi yeu cau" khớp "đổi yêu cầu") và đọc nội dung PDF có lớp văn bản cùng các tệp UTF-8
dạng TXT, Markdown, CSV. Bản này không có OCR: ảnh và PDF scan chỉ tìm được theo tên, tag và ghi chú.

## AI qua Ollama

Các tính năng AI chạy bằng model cục bộ qua [Ollama](https://ollama.com); tài liệu không rời máy. Khi Ollama không chạy hoặc
chưa có model, app ẩn các nút AI và mọi luồng khác vẫn dùng được.

```sh
ollama pull qwen2.5:3b
```

- Gợi ý tag, loại và tóm tắt cho một tài liệu. PO bấm Nhận gợi ý thì app mới ghi.
- Hỏi thư viện: AI chọn trong danh sách tài liệu của Project; app bỏ mọi kết quả không có trong danh sách.
- Rà soát lưu trữ: AI nêu lý do trước, rồi mới đề xuất lưu trữ hay giữ.
- Grill with Docs: câu hỏi theo ngữ cảnh tài liệu, quay về câu hỏi hướng dẫn khi model lỗi.

Đổi model bằng biến `PRODUCT_LIBRARY_OLLAMA_MODEL`, đổi địa chỉ bằng `OLLAMA_HOST` (mặc định `127.0.0.1:11434`).

## Grill with Docs

Chọn tài liệu nguồn, nhập chủ đề và đi qua bốn vòng rà soát. Biên bản, quyết định và thuật ngữ được lưu trong thư viện.
Có thể tạo đề xuất BRD từ quyết định, sau đó duyệt trong mục Thay đổi yêu cầu.

## Bàn giao

Mở mục Bàn giao, nhập mục tiêu phiên sau và chọn các đề xuất hoặc tài liệu liên quan. App tạo Markdown có mốc thời gian,
trạng thái đề xuất, bản BRD hiện hành, mã tra cứu và skill gợi ý. Có thể chỉnh bản xem trước, sao chép nội dung hoặc lưu vào
thư mục tạm để chuyển đường dẫn cho agent khác. Email và token thông dụng được ẩn tự động; vẫn cần đọc lại thông tin nội bộ.

## Project và đề xuất từ MCP

Mỗi Project có BRD, dãy mã REQ và danh sách mục riêng. Nút Mục BRD đổi mục và thứ tự; mỗi lần đổi sinh một phiên bản BRD
"Đổi cấu trúc". Khi mở dữ liệu trước 0.6, app sao lưu `library.json` thành `library-v0.5-backup-<thời điểm>.json` rồi chuyển
toàn bộ vào Project "Không gian chung".

Agent ghi vào thư viện qua MCP server chạy bằng chính binary của app với cờ `--mcp`. Server có 4 tool: `ingest_document`,
`propose_change`, `search_documents`, `get_brd`. Không có tool duyệt hay phát hành BRD. Server chỉ ghi vào `Queue/pending`;
app nhập hàng chờ khi mở, khi cửa sổ được kích hoạt lại và mỗi 3 giây. CR từ MCP chờ PO chọn REQ đích (hoặc để app cấp mã mới)
và mục BRD rồi mới duyệt.

Cấu hình cho Claude Code, thay đường dẫn bằng vị trí `product-library.exe` (Windows) hoặc binary trong `.app` (macOS):

```sh
claude mcp add product-library -- "C:\path\to\product-library.exe" --mcp
```

`ingest_document` chỉ nhận tệp đính kèm nằm trong `PRODUCT_LIBRARY_ATTACHMENTS_DIR` (mặc định thư mục
`Downloads/Product Library Inbox` của người dùng). Mỗi email tạo tối đa một đề xuất cho mỗi REQ.

## Build và kiểm tra

Cần Rust stable. Trên Windows cần thêm WebView2 (có sẵn trên Windows 10/11) và Visual Studio Build Tools.

```sh
cd src-tauri
cargo test                      # chạy self-check
cargo run                       # mở app
cargo run -- --self-check       # self-check không cần UI
npx @tauri-apps/cli@2 build     # tạo bộ cài .msi và .exe (cần Node)
```

GitHub Actions (`.github/workflows/windows.yml`) chạy self-check và build bộ cài Windows trên mỗi lần push; bộ cài nằm trong
artifact `product-library-windows`.

Đặt `PRODUCT_LIBRARY_TEST_DIRECTORY` để chạy app hoặc MCP server trên thư mục dữ liệu riêng.
