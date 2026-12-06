import AppKit
import PDFKit
import SwiftUI
import Vision

struct TextIndex: Sendable {
    var text: String
    var status: String

    static let imageExtensions: Set<String> = ["png", "jpg", "jpeg", "heic", "tif", "tiff", "webp", "bmp"]

    nonisolated static func read(_ url: URL) -> Self {
        do {
            let ext = url.pathExtension.lowercased()
            if ["txt", "md", "csv"].contains(ext) {
                return Self(text: try String(contentsOf: url, encoding: .utf8), status: "Đã đọc văn bản")
            }
            if Self.imageExtensions.contains(ext) {
                let content = try recognize(VNImageRequestHandler(url: url))
                return Self(text: content, status: content.isEmpty ? "OCR không tìm thấy văn bản" : "Đã OCR ảnh")
            }
            if ext == "pdf" {
                guard let pdf = PDFDocument(url: url), !pdf.isLocked else {
                    return Self(text: "", status: "Không đọc được PDF hoặc tệp có mật khẩu")
                }
                var pages: [String] = []
                var scanned = 0
                var skipped = 0
                for i in 0..<pdf.pageCount {
                    try Task.checkCancellation()
                    guard let page = pdf.page(at: i) else { continue }
                    if let embedded = page.string, !embedded.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                        pages.append(embedded)
                    } else if scanned < 20 {
                        scanned += 1
                        let image = page.thumbnail(of: NSSize(width: 1600, height: 2100), for: .mediaBox)
                        if let cgImage = image.cgImage(forProposedRect: nil, context: nil, hints: nil),
                           let result = try? recognize(VNImageRequestHandler(cgImage: cgImage)) {
                            pages.append(result)
                        } else {
                            skipped += 1
                        }
                    } else {
                        skipped += 1
                    }
                }
                let content = pages.joined(separator: "\n\n").trimmingCharacters(in: .whitespacesAndNewlines)
                let status = skipped > 0 ? "\(skipped) trang chưa OCR · tối đa 20 trang scan mỗi PDF"
                    : content.isEmpty ? "Không tìm thấy văn bản" : scanned > 0 ? "Đã đọc PDF và OCR trang scan" : "Đã đọc văn bản PDF"
                return Self(text: content, status: status)
            }
            return Self(text: "", status: "Định dạng này chỉ lưu tệp gốc")
        } catch {
            return Self(text: "", status: "Không trích xuất được văn bản · \(error.localizedDescription)")
        }
    }

    nonisolated private static func recognize(_ handler: VNImageRequestHandler) throws -> String {
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.automaticallyDetectsLanguage = true
        let languages = (try? request.supportedRecognitionLanguages()) ?? []
        request.recognitionLanguages = ["vi-VN", "en-US"].filter(languages.contains)
        try handler.perform([request])
        return (request.results ?? []).compactMap { $0.topCandidates(1).first?.string }.joined(separator: "\n")
    }
}

struct FilePreview: View {
    let url: URL

    var body: some View {
        let ext = url.pathExtension.lowercased()
        if ext == "pdf" {
            EmbeddedPDF(url: url).frame(height: 470)
        } else if TextIndex.imageExtensions.contains(ext), let image = NSImage(contentsOf: url) {
            Image(nsImage: image).resizable().scaledToFit().frame(maxHeight: 470)
        }
    }
}

private struct EmbeddedPDF: NSViewRepresentable {
    let url: URL

    func makeNSView(context: Context) -> PDFView {
        let view = PDFView()
        view.autoScales = true
        view.displayMode = .singlePageContinuous
        return view
    }

    func updateNSView(_ view: PDFView, context: Context) {
        if view.document?.documentURL != url { view.document = PDFDocument(url: url) }
    }
}
