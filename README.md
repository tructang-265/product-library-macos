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

**Hướng dẫn lần đầu.** Lần đầu mở app (kể cả sau khi cập nhật từ bản cũ), app chạy hướng dẫn chỉ từng nút theo thứ tự làm việc:
chọn Project, nhập tài liệu, phân loại ở Hộp thư đến, tìm và lọc, rồi các màn BRD và quản lý. ← → để chuyển bước, Esc để bỏ
qua. Xem lại bằng mục Hướng dẫn cuối thanh bên. Trạng thái đã xem lưu theo máy. Như tour của Paperless-ngx; khác ở chỗ tự chạy
lần đầu thay vì chờ người dùng bấm.

Màn hình Yêu cầu hiện hành hiển thị đề xuất chờ duyệt và các yêu cầu có hiệu lực.
Nút Thử dữ liệu mẫu mở tình huống hoàn tiền 7 → 14 ngày; thay đổi trong chế độ mẫu chỉ giữ trong phiên hiện tại.

1. Nhập một hoặc nhiều tệp vào Hộp thư đến. Luật tự gán điền tag, nguồn, loại. Xem trước PDF hoặc ảnh, gán Project, sửa
   metadata và REQ liên quan, rồi đánh dấu đã phân loại. Tag do AI hoặc luật gắn sẵn, sửa ngay trong chi tiết tài liệu;
   cần ít nhất một tag (tag tên Project không tính) mới đánh dấu được.
2. Tạo đề xuất: chọn yêu cầu cần sửa hoặc để app cấp mã mới, tìm tài liệu nguồn (kể cả trong Hộp thư đến),
   bấm chọn đoạn trích app gợi ý, rồi nhập nội dung mới và lý do.
3. Duyệt đề xuất để phát hành BRD mới. Mở lại bản cũ hoặc xuất Markdown ở mục Phiên bản BRD.

## Thư mục trong Documents

App giữ một cây thư mục tại `Documents/Product Library`, xếp theo Project và tag: `Project/Tag/Tag con/tệp`. Tài liệu chưa
phân loại nằm ở `Hộp thư đến`, ghi chú không có tệp được xuất thành `.md`, tài liệu có nhiều tag có bản sao ở mỗi thư mục.
Đồng bộ một chiều: đổi tag trong app thì thư mục đổi theo, còn kéo thả trong Finder không đổi gì trong app. App không xoá hay
ghi đè tệp bạn tự thêm hoặc đã sửa. Nút **Mở thư mục tài liệu** ở thanh bên.
4. Rà soát lưu trữ liệt kê tài liệu của Project đã thêm trên sáu tháng và chưa được dùng làm nguồn.

**Tìm kiếm.** Dùng [Tantivy](https://github.com/quickwit-oss/tantivy), thư viện Paperless-ngx dùng: khớp đủ mọi từ, không theo
thứ tự, không phân biệt dấu tiếng Việt ("doi yeu cau" khớp "đổi yêu cầu"). Từ cuối khớp theo tiền tố, nên vừa gõ vừa ra kết quả;
hộp gợi ý dưới ô tìm hoàn tất từ cuối (lấy từ từ điển thuật ngữ của chỉ mục) và đưa 5 tài liệu khớp nhất. Tìm trong tên, ghi chú,
nội dung đã đọc (PDF có lớp văn bản, TXT, Markdown, CSV, chữ OCR), tóm tắt, tag, nguồn, REQ. Khác Paperless: chưa có cú pháp
AND/OR/NOT và tìm theo trường; chỉ mục nằm trong RAM, dựng lại khi dữ liệu đổi (đủ nhanh với vài nghìn tài liệu).

**Thư viện dạng lưới.** Mỗi tài liệu là một thẻ có ảnh trang đầu (PDF, ảnh) hoặc đoạn đầu nội dung, tag có màu (chọn trong Danh
mục, 8 màu đều đạt tương phản WCAG AA với chữ trắng). Chuyển sang dạng danh sách bằng nút Lưới/Danh sách. Bấm thẻ để mở chi tiết ở
ngăn bên phải, Esc để đóng. Bộ lọc đang bật hiện thành nhãn có nút ×; **Lưu bộ lọc** đưa tổ hợp từ khoá + tag + nguồn + loại lên
thanh bên, như saved views của Paperless.

**OCR.** Ảnh (PNG, JPEG, TIFF, WebP, BMP) và PDF scan được OCR khi nhập bằng [Tesseract](https://github.com/tesseract-ocr/tesseract)
5.5.5. Tesseract và dữ liệu tiếng Việt (`tessdata_best`) được build sẵn trong file chạy (qua crate `tesseract-rs`), nên OCR chạy
offline và không cần cài thêm. Chữ OCR được đưa vào tìm kiếm và luật tự gán. Giới hạn:

- PDF scan: OCR 30 trang đầu. Trang được dựng thành ảnh khoảng 300 DPI bằng [hayro](https://github.com/LaurenzV/hayro) (Rust,
  Apache-2.0/MIT), nên đọc được mọi kiểu nén ảnh của máy scan: JPEG, Flate, CCITT G3/G4, JBIG2, JPEG 2000.
- Tesseract đọc kém chữ viết tay và bản chụp mờ. Trang có độ tin cậy dưới 60/100 được đánh dấu để AI đọc lại (mục AI).

## Nhập tài liệu

Bấm **Nhập tệp** hoặc kéo tệp thả vào cửa sổ. App đọc chữ trong PDF, Word (`.docx`), TXT, Markdown, CSV; OCR ảnh và PDF scan.
Định dạng khác chỉ được lưu tệp gốc. Tệp Word `.doc` đời cũ chưa đọc được. Tài liệu vào Hộp thư đến, được gắn tag, và tag hiện
ở đầu mỗi thẻ (bấm tag để lọc).

## Danh mục và tự gán

Mô phỏng cách Paperless-ngx phân loại tài liệu. Mục Danh mục quản lý ba loại, mỗi mục có ID:

- Tag lồng nhau tối đa 5 tầng. Gắn tag con thì app gắn luôn tag cha; trong form, bỏ tag cha thì bỏ luôn tag con.
  Mỗi Project có một tag gốc cùng tên; tag con của nó dùng làm feature. Tag không thuộc Project nào dùng chung.
- Nguồn (correspondent): đối tác, phòng ban, người gửi. Mỗi tài liệu có tối đa một nguồn.
- Loại tài liệu: giữ 6 loại cố định của app, chỉ thêm luật tự gán.

Luật tự gán dùng các thuật toán của Paperless: bất kỳ từ nào, tất cả các từ (cụm trong ngoặc kép tính là một từ), đúng cụm,
biểu thức chính quy, gần đúng (partial ratio ≥ 90). Luật chạy khi tài liệu mới vào Hộp thư đến (tạo ghi chú, nhập tệp, MCP)
và chạy lại sau khi đọc xong nội dung tệp, chỉ khi tài liệu còn trong Hộp thư đến. PO vẫn rà và đánh dấu đã phân loại.

Thuật toán Tự động (Auto của Paperless) học từ các tài liệu đã đánh dấu phân loại, không dùng tài liệu còn ở Hộp thư đến, và chạy
hoàn toàn trên máy. Tag và nguồn mới mặc định dùng Tự động, như Paperless; mục đã có giữ luật cũ. Một tag, nguồn hay loại cần ít
nhất 3 tài liệu đã phân loại mang nó mới được học. Luật chữ chạy trước; Tự động thêm tag, và chỉ điền nguồn, loại khi luật chữ chưa
điền. Khác Paperless: dùng hồi quy logistic trên từ đơn và cụm hai từ (Paperless dùng mạng nơ-ron MLP của scikit-learn), và học lại
ngay khi dữ liệu học đổi (Paperless học lại mỗi giờ).

Tag AI tạo: khi tự phân loại hoặc khi bấm Gợi ý, AI được đề xuất tối đa 2 tag mới nếu danh mục chưa có tag tả đúng nội dung (tag tên
Project không tính). App tạo tag dưới tag gốc của Project (tag chung nếu tài liệu chưa có Project), luật Tự động, gắn nhãn "AI tạo"
ở Danh mục. Bấm Giữ hoặc Sửa để bỏ nhãn, Xoá nếu không dùng. Tên trùng tag đã có trong Project thì dùng lại tag đó. Paperless không
tự tạo tag.

Tài liệu có thể đánh dấu là căn cứ cho một hoặc nhiều mã REQ của Project; app chỉ lưu mã, không chép nội dung REQ. Màn Yêu cầu
hiện hành hiện các tài liệu này dưới REQ tương ứng, cùng tài liệu nguồn của CR đã duyệt.

Khi mở dữ liệu có tag dạng chữ, app sao lưu `library.json` thành `library-tags-backup-<thời điểm>.json` rồi chuyển mỗi tag
thành một mục trong danh mục.

Khác Paperless: không có workflow và custom field; Hộp thư đến là trạng thái của tài liệu, không phải một tag; loại tài liệu
cố định; AI được tạo tag mới.

## AI

App gọi AI qua API chuẩn OpenAI-compatible (`/chat/completions`), nên dùng được Ollama chạy trên máy hoặc dịch vụ cloud có
API key. Khi AI chưa sẵn sàng, app ẩn các nút AI và mọi luồng khác vẫn dùng được.

- Tự phân loại khi nhập (bật mặc định, tắt ở mục Danh mục): sau luật tự gán, AI chọn tag, nguồn, loại, mã REQ, tóm tắt, và
  gợi ý Project cho tài liệu chưa gán. AI chọn trong danh mục, danh sách REQ và danh sách Project đã có; app bỏ mọi giá trị
  ngoài danh sách, trừ tối đa 2 tag mới (xem Tag AI tạo ở mục Danh mục và tự gán). Mỗi tài liệu chạy một lần; tài liệu vẫn ở Hộp thư đến để PO kiểm rồi đánh dấu đã phân loại. Với API key cloud,
  nội dung mọi tài liệu mới được gửi lên máy chủ của hãng; tắt công tắc nếu tài liệu nhạy cảm, hoặc dùng Ollama.
- Gợi ý theo yêu cầu: nút Gợi ý trong chi tiết tài liệu chạy lại phân loại; PO bấm Nhận gợi ý thì app mới ghi.
- Tóm tắt thành sơ đồ: nút trong chi tiết tài liệu, chỉ chạy khi bấm. AI đọc 8.000 ký tự đầu, trả đoạn tổng quan và sơ đồ cây
  (tối đa 6 ý chính, mỗi ý 4 chi tiết). App lưu kết quả cùng tài liệu.
- Hỏi thư viện: AI chọn trong danh sách tài liệu của Project; app bỏ mọi kết quả không có trong danh sách.
- Rà soát lưu trữ: AI nêu lý do trước, rồi mới đề xuất lưu trữ hay giữ.
- OCR bằng AI: khi gợi ý phân loại, tư vấn, Chốt quyết định hoặc hỏi thư viện cần nội dung một ảnh / PDF scan mà Tesseract không đọc được
  hoặc đọc với độ tin cậy thấp, app gửi tối đa 5 trang ảnh cho AI chép lại chữ, lưu vào nội dung tìm kiếm rồi chạy lại luật
  tự gán. Hỏi thư viện đọc trước tối đa 5 tài liệu như vậy mỗi lần. Model phải đọc được ảnh (ví dụ `llava`, `qwen2.5vl` trên Ollama);
  AI lỗi thì app ghi lỗi vào trạng thái OCR và không gửi lại tài liệu đó.
- Chốt quyết định: câu hỏi theo ngữ cảnh tài liệu, quay về câu hỏi hướng dẫn khi model lỗi.

Cấu hình trong app ở mục **Cài đặt AI**: chọn Ollama, OpenAI, Gemini, Claude hoặc địa chỉ khác, dán API key, bấm
**Lưu và thử kết nối**. App lưu vào `ai.json` trong thư mục dữ liệu (không nằm trong `library.json`, trên macOS chỉ tài khoản hiện
tại đọc được; key chưa được mã hoá). Key của địa chỉ nào chỉ gửi tới địa chỉ đó.

**AI dự phòng.** Lưu một AI khác thì AI đang dùng thành dự phòng. Khi AI đang chọn báo hết hạn mức (429, 402, hoặc chạm trần chi tiêu),
app tự gửi yêu cầu sang các AI dự phòng theo thứ tự; nội dung tài liệu khi đó đi tới hãng dự phòng. Sai key hoặc mất mạng thì báo lỗi,
không chuyển. Bỏ một AI khỏi dự phòng bằng nút **Bỏ** ở màn Cài đặt AI.

Khi chưa lưu trong app, vẫn cấu hình được bằng biến môi trường:

| Biến | Ý nghĩa | Mặc định |
|---|---|---|
| `PRODUCT_LIBRARY_AI_URL` | Địa chỉ API | `http://127.0.0.1:11434/v1` (Ollama) |
| `PRODUCT_LIBRARY_AI_MODEL` | Tên model | `qwen2.5:3b` |
| `PRODUCT_LIBRARY_AI_KEY` | API key; để trống khi dùng Ollama | không có |

Địa chỉ API của từng hãng:

| Hãng | `PRODUCT_LIBRARY_AI_URL` | Lấy API key |
|---|---|---|
| OpenAI | `https://api.openai.com/v1` | platform.openai.com |
| Gemini | `https://generativelanguage.googleapis.com/v1beta/openai` | aistudio.google.com |
| Claude | `https://api.anthropic.com/v1` | platform.claude.com (Anthropic ghi lớp tương thích này dành cho thử nghiệm) |

Khi dùng API key, tiêu đề, đoạn trích nội dung tài liệu và ảnh trang cần OCR bằng AI được gửi lên máy chủ của hãng đó.
Với Ollama, tài liệu không rời máy:

```sh
ollama pull qwen2.5:3b
```

Trên Windows, đặt biến bằng `setx PRODUCT_LIBRARY_AI_KEY "<key>"` rồi mở lại app. Bản cũ dùng `PRODUCT_LIBRARY_OLLAMA_MODEL`
và `OLLAMA_HOST` vẫn chạy.

## Chốt quyết định

Bản 0.8.0 trở về trước gọi là Grill with Docs. Dùng để chốt một chủ đề hoặc một REQ dựa trên một tài liệu nguồn, qua bốn vòng hỏi:
phạm vi và thuật ngữ; luồng chính và trường hợp biên; mâu thuẫn với yêu cầu hiện hành hoặc quyết định trước; quyết định cuối
và lý do. Bật AI thì câu hỏi mỗi vòng được viết theo nội dung tài liệu, có trích đoạn làm bằng chứng. Cuối phiên ghi quyết định,
lý do và thuật ngữ; app lưu thành biên bản gắn tag "Chốt quyết định" (tag "Grill with Docs" cũ được đổi tên) và có thể tạo đề
xuất BRD để duyệt ở mục Thay đổi yêu cầu.

## Bàn giao

Mở mục Bàn giao, nhập mục tiêu phiên sau và chọn các đề xuất hoặc tài liệu liên quan. App tạo Markdown có mốc thời gian,
trạng thái đề xuất, bản BRD hiện hành, mã tra cứu và skill gợi ý. Có thể chỉnh bản xem trước, sao chép nội dung hoặc lưu vào
thư mục tạm để chuyển đường dẫn cho agent khác. Email và token thông dụng được ẩn tự động; vẫn cần đọc lại thông tin nội bộ.

## Project và đề xuất từ MCP

Mỗi Project có BRD, dãy mã REQ và danh sách mục riêng. Nút Mục BRD đổi mục và thứ tự; mỗi lần đổi sinh một phiên bản BRD
"Đổi cấu trúc". Khi mở dữ liệu trước 0.6, app sao lưu `library.json` thành `library-v0.5-backup-<thời điểm>.json` rồi chuyển
toàn bộ vào Project "Dự án chung" (bản 0.6–0.8 gọi là "Không gian chung"; app tự đổi tên, MCP vẫn nhận tên cũ).

**Tất cả Project và Hộp thư đến chung.** Ô Project có lựa chọn **Tất cả Project**: Thư viện và Rà soát lưu trữ hiện tài liệu của
mọi Project, bộ lọc tag có tag của mọi Project, thẻ ghi tên Project. Các màn BRD (Yêu cầu hiện hành, Thay đổi yêu cầu, Chốt quyết định,
Bàn giao, Phiên bản BRD) cần chọn một Project cụ thể. Hộp thư đến luôn hiện tài liệu chờ phân loại của mọi
Project và mọi kênh nhận; gán hoặc đổi Project trong Sửa thông tin (đổi Project thì bỏ tag và REQ của Project cũ). Tài liệu
chưa gán Project chỉ hiện ở Hộp thư đến và Tất cả Project. Mỗi tài liệu ghi kênh nhận: Tệp, Ghi chú, hoặc kênh agent gửi qua MCP.

Agent ghi vào thư viện qua MCP server chạy bằng chính binary của app với cờ `--mcp`. Server có 4 tool: `ingest_document`,
`propose_change`, `search_documents`, `get_brd`. `ingest_document` cho phép để trống `project` (tài liệu vào Hộp thư đến chung)
và nhận `channel`, ví dụ `Email` hoặc `MoM a-Sir`, để agent đọc email hay biên bản họp từ MCP khác rồi chuyển vào app.
`search_documents` để trống `project` thì tìm trong mọi Project. Không có tool duyệt hay phát hành BRD. Server chỉ ghi vào `Queue/pending`;
app nhập hàng chờ khi mở, khi cửa sổ được kích hoạt lại và mỗi 3 giây. CR từ MCP chờ PO chọn REQ đích (hoặc để app cấp mã mới)
và mục BRD rồi mới duyệt.

Cấu hình cho Claude Code, thay đường dẫn bằng vị trí `product-library.exe` (Windows) hoặc binary trong `.app` (macOS):

```sh
claude mcp add product-library -- "C:\path\to\product-library.exe" --mcp
```

`ingest_document` chỉ nhận tệp đính kèm nằm trong `PRODUCT_LIBRARY_ATTACHMENTS_DIR` (mặc định thư mục
`Downloads/Product Library Inbox` của người dùng). Mỗi email tạo tối đa một đề xuất cho mỗi REQ.

## Email, ghi nhận lời nói và liên kết trong Hộp thư đến

App không tự đăng nhập Gmail. Claude có kết nối Gmail đọc thư rồi đẩy vào app qua MCP; app chỉ nhận, không đọc hộp thư của bạn.

1. Cài MCP `product-library` như ở mục trên.
2. Trong phiên Claude có kết nối Gmail, yêu cầu ví dụ: "Đọc các thư gắn nhãn Yêu cầu, với mỗi thư gọi `ingest_document`: `kind` là `email`,
   `channel` là `Email`, `sourceKey` là id thư Gmail, `sender`, `receivedAt`, `title` là tiêu đề thư, `content` là nội dung thư,
   `link` là đường dẫn thư trên web."
3. Thư vào Hộp thư đến với kênh Email. Cùng `sourceKey` thì app bỏ qua, nên chạy lại không tạo thư trùng. Luật tự gán và AI điền sẵn
   tag, bạn gán Project rồi đánh dấu đã phân loại.

Ghi nhận lời nói và bài nghiên cứu: chọn loại **Ghi nhận lời nói**, **Bài phân tích** hoặc **Nghiên cứu thị trường** khi Tạo ghi chú, gõ hoặc dán nội dung
(đọc chính tả của hệ điều hành dùng được trong ô ghi chú).

Nút **Ghi âm** ở Thư viện và Hộp thư đến ghi bằng micro (tối đa 30 phút), dừng thì lưu thành tệp ghi âm vào Hộp thư đến và chép lời như dưới đây.
Lần đầu macOS hỏi quyền micro; nếu lỡ chọn Không cho phép, bật lại ở Cài đặt hệ thống, Quyền riêng tư và bảo mật, Micro.

Tệp ghi âm (mp3, m4a, wav, ogg, webm, flac, mp4) nhập như tệp thường: tài liệu vào Hộp thư đến với loại Ghi nhận lời nói, kênh Ghi âm,
rồi app chép lời ở nền và tìm kiếm được trên nội dung đó. Chép lời gọi endpoint `/audio/transcriptions` theo chuẩn của Whisper:
OpenAI (model `whisper-1`), Groq (`whisper-large-v3`) hoặc một máy chủ Whisper chạy trên máy bạn (ví dụ whisper.cpp server,
faster-whisper-server; đặt địa chỉ ở Cài đặt AI, loại "Khác"). Đặt `PRODUCT_LIBRARY_TRANSCRIBE_MODEL` để dùng tên model khác.
App thử AI đang chọn rồi các AI dự phòng; Ollama, Claude và Gemini không có endpoint này nên bị bỏ qua. Mỗi tệp tối đa 25 MB.
Dùng OpenAI hoặc Groq thì tệp ghi âm được gửi lên máy chủ của hãng; muốn không rời máy thì chạy máy chủ Whisper cục bộ.

Mọi tài liệu có ô **Liên kết** trong Sửa thông tin, dành cho bài viết, thư trên web hoặc bản ghi âm lưu ở nơi khác. Chỉ nhận `http://` và
`https://`. Nút **Mở liên kết** ở chi tiết tài liệu mở bằng trình duyệt mặc định. App lưu địa chỉ, không tải nội dung trang.

## Tự cập nhật

Mỗi lần mở, app đọc `latest.json` ở Releases của chính repo này (`tructang-265/product-library-macos`, public), chạy nền nên dùng được ngay
(chờ tối đa 30 giây). Có bản mới lúc bạn chưa thao tác gì thì app che màn hình, tải bộ cài, kiểm chữ ký, cài rồi tự mở lại.
Nếu bạn đã bắt đầu làm việc, cuối thanh bên hiện nút **Cài bản X và mở lại** để không mất chữ đang gõ. Không kiểm tra được thì thanh bên
báo lý do (rê chuột vào dòng báo) và app thử lại sau 1 phút; nút **Kiểm tra cập nhật** thử lại bất cứ lúc nào.
Bản chạy bằng `cargo run` (debug) không tự cập nhật.

Áp dụng cho Windows và macOS (Apple Silicon, Intel). Bản macOS chỉ ký ad-hoc, chưa có chứng thư Apple: lần cài tay đầu tiên,
macOS chặn app tải từ trình duyệt, cần bấm chuột phải vào app → Open (hoặc chạy `xattr -cr "/Applications/Product Library.app"`).
Các lần tự cập nhật sau không bị chặn. Máy đang dùng bản 0.7.0 trở về trước phải cài tay bản 0.8.0 một lần.

### Phát hành bản mới

1. Đổi `version` trong `src-tauri/tauri.conf.json` (và `src-tauri/Cargo.toml`), commit vào `main`.
2. Tạo và push tag cùng số: `git tag v0.8.1 && git push origin v0.8.1`.
3. Workflow `Release` build Windows, macOS Apple Silicon và macOS Intel, ký bản cập nhật, đăng lên Releases của repo dạng nháp,
   rồi chỉ phát hành khi cả 3 bản build xong.

### Cài đặt một lần

- Khoá ký bản cập nhật nằm ở `~/.tauri/product-library-updater.key` trên máy tạo khoá; khoá công khai đã ghi trong
  `tauri.conf.json`. Mất khoá riêng thì app đã cài không nhận được bản mới nữa, nên cần sao lưu khoá ở nơi an toàn.
- Secret của repo: `TAURI_SIGNING_PRIVATE_KEY` (nội dung file khoá riêng). Workflow đăng release bằng `GITHUB_TOKEN` có sẵn,
  không cần token riêng. Repo phải giữ public: chuyển sang private thì app không tải được `latest.json` và ngừng tự cập nhật.

## Build và kiểm tra

Cần Rust stable và CMake (build Tesseract và Leptonica từ mã nguồn; lần build đầu tải mã nguồn và dữ liệu tiếng Việt từ GitHub,
mất vài phút). Trên Windows cần thêm WebView2 (có sẵn trên Windows 10/11) và Visual Studio Build Tools. Ngôn ngữ OCR nhúng
vào file chạy đặt ở `src-tauri/.cargo/config.toml`.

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
