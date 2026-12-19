//! `product-library --self-check` và `cargo test`: cùng một bộ kiểm tra, không cần UI.
use crate::model::*;
use crate::store::*;
use std::fs;
use uuid::Uuid;

macro_rules! require {
    ($cond:expr) => { if !$cond { return Err(format!("Self-check sai tại {}:{}: {}", file!(), line!(), stringify!($cond))); } };
}

fn expect_error<T>(code: &str, result: Res<T>) -> Res<()> {
    match result {
        Err(e) if e.contains(code) => Ok(()),
        Err(e) => Err(format!("Cần {code}, nhận {e}")),
        Ok(_) => Err(format!("Cần {code}, nhưng không lỗi")),
    }
}

pub fn run() -> Res<()> {
    core()?;
    println!("Đề xuất, duyệt, CR cũ, BRD, tìm kiếm, Grill with Docs, bàn giao passed.");
    slice1()?;
    println!("Lát 1: migration, hàng chờ MCP, chống trùng, duyệt theo Project và cấu trúc BRD passed.");
    assistant()?;
    println!("AI: lọc ứng viên, chặn chỉ số ngoài danh sách, tóm tắt tìm được, rà soát theo Project passed.");
    indexing()?;
    require!(crate::index::docx_text(r#"<w:body><w:p><w:r><w:t>Hoàn tiền</w:t></w:r><w:r><w:t xml:space="preserve"> trong 7 ngày &amp; &lt;đối soát&gt;</w:t></w:r></w:p><w:p><w:r><w:tab/><w:t>Dòng 2</w:t></w:r></w:p><w:tbl></w:tbl></w:body>"#)
        == "Hoàn tiền trong 7 ngày & <đối soát>\n\tDòng 2");
    println!("Trích văn bản TXT/PDF/Word và MCP JSON-RPC passed.");
    catalog()?;
    println!("Danh mục: luật khớp, tag lồng nhau, chuyển tag cũ, tự gán khi nhận, liên kết REQ passed.");
    auto_match()?;
    println!("Auto: học từ tài liệu đã phân loại, tag AI tạo passed.");
    classify_and_propose()?;
    println!("Phân loại cần tag; mã REQ tự cấp; đề xuất lấy nguồn từ Hộp thư đến passed.");
    mirror()?;
    println!("Thư mục trong Documents: xếp theo Project và tag, không xoá hay ghi đè tệp của người dùng passed.");
    Ok(())
}

fn classify_and_propose() -> Res<()> {
    let mut l = Library::default();
    let pid = l.active_id();
    let mut mail = Document::new("Email đổi hạn hoàn tiền", Kind::Email, "Đổi hạn hoàn tiền thành 14 ngày.");
    mail.inbox = Some(true);
    let id = mail.id;
    l.documents = vec![mail];
    l.normalize();
    let root = l.catalog().tags.iter().find(|t| t.project == pid).unwrap().id;
    expect_error("Gắn ít nhất một tag", l.mark_classified(id))?;
    l.set_tags(id, vec![root], None)?;
    expect_error("Gắn ít nhất một tag", l.mark_classified(id))?; // chỉ tag tên Project thì chưa tính
    l.set_tags(id, vec![], Some("Hoàn tiền"))?;
    l.set_tags(id, l.documents[0].tag_ids.clone().unwrap(), Some("hoàn tiền"))?; // trùng tên thì dùng lại
    require!(l.catalog().tags.iter().filter(|t| t.name.to_lowercase() == "hoàn tiền").count() == 1);
    l.mark_classified(id)?;
    require!(l.documents[0].inbox == Some(false));

    // Gắn tag hàng loạt: mọi tài liệu nhận tag; tag ngoài phạm vi bị từ chối.
    let mut many = l.clone();
    many.documents.push(Document::new("Biên bản", Kind::Email, "x"));
    many.normalize();
    let ids: Vec<_> = many.documents.iter().map(|d| d.id).collect();
    many.tag_many(&ids, None, Some("Gộp"))?;
    let gop = many.catalog().tags.iter().find(|t| t.name == "Gộp").map(|t| t.id);
    require!(many.documents.iter().filter(|d| d.tag_ids.iter().flatten().any(|t| Some(*t) == gop)).count() >= 1);
    expect_error("Tag không thuộc", many.tag_many(&ids, Some(u32::MAX), None))?;

    l.documents[0].inbox = Some(true);
    l.clone().propose("", "x", "y", Some(id), "z", "mcp")?;
    let mut decided = l.clone();
    decided.propose("", "x", "y", Some(id), "z", "ui")?;
    require!(decided.documents[0].inbox == Some(false) && l.documents[0].inbox == Some(true));
    l.documents[0].inbox = Some(false);

    // Áp nhiều thay đổi một lần: hai bản BRD, tài liệu rời hàng chờ và được theo dõi; thư trả lời đưa nó trở lại.
    let mut many = l.clone();
    many.documents[0].inbox = Some(true);
    many.documents[0].project = many.active_id();
    let item = |content: &str| crate::model::Applied { content: content.into(), quote: "trích".into(), ..Default::default() };
    let last = many.active().ok_or("thiếu Project")?.sections.last().cloned().ok_or("thiếu mục")?;
    many.apply_findings(id, &[item("Một"), crate::model::Applied { section: last.clone(), ..item("Hai") }], &[], "po")?;
    require!(many.active().is_some_and(|p| p.placement.get("REQ-002") == Some(&last)));
    require!(many.current().len() == 2 && many.brd().len() == 2);
    require!(many.documents[0].inbox == Some(false) && many.documents[0].seen.is_some());
    let stale = crate::model::Applied { code: "REQ-001".into(), previous: Some("cũ".into()), ..item("Ba") };
    require!(many.apply_findings(id, &[stale], &[], "po").is_err() && many.current()["REQ-001"] == "Một");
    let asked = vec!["Hoàn trong mấy ngày?".to_string()];
    many.apply_findings(id, &[], &asked, "po")?;
    many.apply_findings(id, &[], &asked, "po")?;
    let d = many.documents.iter().find(|d| d.id == id).ok_or("thiếu tài liệu")?;
    require!(d.questions.as_ref() == Some(&asked) && d.seen.is_some() && d.inbox == Some(false));
    many.drop_question(id, &asked[0])?;
    require!(many.documents.iter().any(|d| d.id == id && d.questions.is_none()));
    many.append_reply(id, "Đổi lại thành 5 ngày")?;
    require!(many.documents[0].inbox == Some(true) && many.documents[0].notes.ends_with("Đổi lại thành 5 ngày"));
    many.documents[0].source_key = Some("gmail:a".into());
    let grown = format!("{}\nThư nữa", many.documents[0].notes);
    require!(!many.update_thread("gmail:a", "khác hẳn, dài hơn nội dung cũ rất nhiều nhiều nhiều nhiều nhiều nhiều nhiều nhiều nhiều nhiều nhiều"));
    require!(many.update_thread("gmail:a", &grown) && !many.update_thread("gmail:a", &grown) && many.documents[0].notes == grown);

    require!(l.next_requirement_code().as_deref() == Some("REQ-001"));
    l.propose("", "14 ngày", "Email", Some(id), "Đoạn 1", "ui")?;
    l.propose("", "Hiện hạn hoàn tiền", "Email", Some(id), "Đoạn 1", "ui")?;
    require!(l.changes.iter().map(|c| c.requirement.as_str()).collect::<Vec<_>>() == vec!["REQ-001", "REQ-002"]);
    require!(l.documents[0].project == pid); // nguồn chưa có Project được gán theo đề xuất
    l.approve(l.changes[1].id, None, None, None, "Trúc")?;
    require!(l.current().contains_key("REQ-002") && l.next_requirement_code().as_deref() == Some("REQ-003"));
    expect_error("đề xuất thay đổi", l.delete_document(id).map(|_| ()))?; // còn dẫn nguồn thì giữ
    let mut note = Document::new("Ghi chú nháp", Kind::Email, "x");
    note.file = Some("Files/nhap.txt".into());
    let note_id = note.id;
    l.documents.push(note);
    // Hỏi AI cùng phạm vi với ô tìm kiếm: Tất cả Project gồm cả tài liệu chưa gán Project.
    require!(l.ask_documents(true).iter().any(|d| d.id == note_id) && !l.ask_documents(false).iter().any(|d| d.id == note_id));
    require!(l.delete_document(note_id)?.as_deref() == Some("Files/nhap.txt") && l.documents.iter().all(|d| d.id != note_id));
    Ok(())
}

fn mirror() -> Res<()> {
    let io = |e: std::io::Error| e.to_string();
    let base = std::env::temp_dir().join(format!("pl-mirror-{}", Uuid::new_v4()));
    let store = Store { folder: base.join("data") };
    let root = base.join("Documents");
    fs::create_dir_all(store.files()).map_err(io)?;
    fs::write(store.files().join("a.pdf"), "gốc").map_err(io)?;
    let mut l = Library::default();
    let pid = l.active_id();
    let mut filed = Document::new("Biên bản: NAPAS/2", Kind::Minutes, "");
    filed.file = Some("Files/a.pdf".into());
    filed.project = pid;
    let mut note = Document::new("Ghi chú", Kind::Email, "Nội dung");
    note.inbox = Some(true);
    let id = filed.id;
    l.documents = vec![filed, note];
    l.normalize();
    l.set_tags(id, vec![], Some("Hoàn tiền"))?;
    l.set_tags(id, l.documents[0].tag_ids.clone().unwrap(), Some("Đối soát"))?;
    crate::mirror::sync(&store, &l, &root)?;
    let project = root.join(&l.active().unwrap().name);
    let (a, b) = (project.join("Hoàn tiền").join("Biên bản- NAPAS-2.pdf"), project.join("Đối soát").join("Biên bản- NAPAS-2.pdf"));
    let inbox = root.join("Hộp thư đến").join("Ghi chú.md");
    require!(a.is_file() && b.is_file() && fs::read_to_string(&inbox).map_err(io)?.contains("Nội dung"));

    // Người dùng sửa một bản và thêm tệp riêng; sau đó tài liệu bị bỏ hết tag.
    fs::write(&a, "tôi đã sửa bản này").map_err(io)?;
    let mine = project.join("Đối soát").join("của tôi.txt");
    fs::write(&mine, "x").map_err(io)?;
    l.set_tags(id, vec![], None)?;
    crate::mirror::sync(&store, &l, &root)?;
    require!(a.is_file() && mine.is_file() && !b.exists());
    require!(project.join("Chưa có tag").join("Biên bản- NAPAS-2.pdf").is_file());
    require!(fs::read_to_string(store.files().join("a.pdf")).map_err(io)? == "gốc");

    // Lưu trữ thì rời cây thư mục, thư mục rỗng được dọn.
    l.documents.iter_mut().for_each(|d| d.archived = true);
    crate::mirror::sync(&store, &l, &root)?;
    require!(!inbox.exists() && !project.join("Chưa có tag").exists() && a.is_file() && mine.is_file());
    let _ = fs::remove_dir_all(&base);
    Ok(())
}

fn core() -> Res<()> {
    let reviewer = "Trúc";
    let mut data = Library::default();
    let mut minutes = Document::new("MoM hoàn tiền", Kind::Minutes, "Quyết định");
    minutes.added = -1e9;
    let mut old = Document::new("Nghiên cứu cũ", Kind::Research, "");
    old.added = -1e9;
    data.documents = vec![minutes.clone(), old.clone()];
    data.propose("req-042", "7 ngày", "Chính sách", Some(minutes.id), "Mục 1", "ui")?;
    let c0 = data.changes[0].id;
    data.approve(c0, None, None, None, reviewer)?;
    data.propose("REQ-042", "14 ngày", "Cập nhật", Some(minutes.id), "Mục 2", "ui")?;
    data.propose("REQ-042", "21 ngày", "Phương án khác", Some(minutes.id), "Mục 3", "ui")?;
    let (c1, c2) = (data.changes[1].id, data.changes[2].id);
    data.approve(c1, None, None, None, reviewer)?;
    data.approve(c1, None, None, None, reviewer)?;
    require!(data.approve(c2, None, None, None, reviewer).is_err());
    let saved: Library = serde_json::from_str(&serde_json::to_string(&data).unwrap()).map_err(|e| e.to_string())?;
    require!(saved.revisions.iter().map(|r| r.id).collect::<Vec<_>>() == vec![1, 2]);
    require!(saved.current().get("REQ-042").map(String::as_str) == Some("14 ngày"));
    require!(saved.revisions[0].markdown.contains("7 ngày"));
    require!(saved.revisions[1].markdown.contains("MoM hoàn tiền · Mục 2"));
    require!(saved.cleanup().iter().map(|d| d.id).collect::<Vec<_>>() == vec![old.id]);
    require!(saved.documents[0].inbox.is_none() && saved.documents[0].tags.is_none());

    let mut sample = Library::sample()?;
    let pending = sample.changes[1].id;
    require!(sample.latest_decision("REQ-042", None).and_then(|c| c.approved_revision) == Some(1));
    sample.approve(pending, None, None, None, reviewer)?;
    require!(sample.latest_decision("REQ-042", None).map(|c| c.id) == Some(pending));
    require!(sample.revisions.last().unwrap().markdown.contains("14 ngày"));

    let mut tagged = Document::new("Customer Feedback", Kind::Research, "");
    tagged.indexed_text = "Refund window".into();
    let labels = vec!["Checkout".to_string()];
    require!(tagged.matches("refund", Some(Kind::Research), &labels));
    require!(!tagged.matches("refund", Some(Kind::Minutes), &labels));
    require!(tagged.matches("checkout", None, &labels) && !tagged.matches("checkout", None, &[]));
    require!(tagged.matches("REFUND", None, &[]) && minutes.matches("hoan tien", None, &[]));

    let mut review = Library::default();
    review.documents = vec![minutes.clone()];
    let mut draft = GrillDraft {
        topic: "Phạm vi hoàn tiền".into(), requirement: "SAI".into(), source: minutes.id,
        rounds: GRILL_PROMPTS.iter().enumerate().map(|(i, q)| GrillRound { id: i + 1, question: q.to_string(), answer: "Đã đối chiếu".into() }).collect(),
        decision: "Áp dụng 14 ngày".into(), rationale: "Đã thống nhất".into(), term: "Ngày nhận hàng".into(), definition: "Mốc xác nhận giao hàng".into(),
    };
    require!(review.record_review(&draft, true).is_err());
    require!(review.documents.len() == 1 && review.changes.is_empty());
    draft.requirement = "REQ-042".into();
    review.record_review(&draft, true)?;
    let record = review.documents.last().unwrap().clone();
    require!(record.source_documents == Some(vec![minutes.id]) && record.notes.contains("Thuật ngữ"));
    require!(review.changes.first().map(|c| c.source) == Some(record.id) && review.revisions.is_empty());
    let first = review.changes[0].id;
    review.approve(first, None, None, None, reviewer)?;
    require!(review.revisions.last().unwrap().markdown.contains("Áp dụng 14 ngày"));
    require!(review.cleanup().is_empty());

    let at = chrono::DateTime::from_timestamp(0, 0).unwrap().with_timezone(&chrono::Local);
    let report = render_handoff(&review, "Kiểm tra BRD", "password=example-secret và pm@example.org", &[], &[first], at)?;
    require!(report.contains("BRD v1") && report.contains("CR-001") && report.contains(&record.id.to_string()));
    require!(report.contains("grill-with-docs") && report.contains("[đã ẩn]"));
    require!(!report.contains("example-secret") && !report.contains("pm@example.org") && !report.contains(&record.notes));
    require!(record.matches(&record.id.to_string(), None, &[]));
    let file = write_handoff(&report, &std::env::temp_dir())?;
    let back = fs::read_to_string(&file).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(&file);
    require!(back == report && file.extension().is_some_and(|e| e == "md"));
    Ok(())
}

fn temp_root() -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("pl-check-{}", Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();
    root
}

fn slice1() -> Res<()> {
    let root = temp_root();
    let result = slice1_in(&root);
    let _ = fs::remove_dir_all(&root);
    result
}

fn slice1_in(root: &std::path::Path) -> Res<()> {
    let store = Store { folder: root.to_path_buf() };
    // US-PRJ-01: file v0.5 (do Swift ghi) → backup, Project mặc định, điền bù người duyệt.
    // Swift ghi UUID chữ hoa; bản Rust phải đọc được.
    let [doc, c1, c2] = [0; 3].map(|_| Uuid::new_v4().to_string().to_uppercase());
    let legacy = format!(r##"{{"documents":[{{"id":"{doc}","title":"MoM","kind":"Biên bản họp","notes":"Mục 1","indexedText":"","added":0,"archived":false}}],
      "changes":[{{"id":"{c1}","number":1,"requirement":"REQ-007","proposed":"A","reason":"r","source":"{doc}","sourceNote":"Mục 1","approvedRevision":1,"rejected":false}},
                 {{"id":"{c2}","number":2,"requirement":"REQ-007","previous":"A","proposed":"B","reason":"r","source":"{doc}","sourceNote":"Mục 1","rejected":false}}],
      "requirements":{{"REQ-007":"A"}},"revisions":[{{"id":1,"date":10,"markdown":"# BRD v1"}}]}}"##);
    // Cài mới: thư mục trống mở được, không tạo file sao lưu.
    let fresh = Store { folder: root.join("fresh") };
    require!(fresh.open("Trúc")?.catalog.is_some() && fs::read_dir(&fresh.folder).map_err(|e| e.to_string())?.count() == 1);
    // Dữ liệu có tag chữ: sao lưu một lần rồi chuyển sang ID; mở lại không sao lưu thêm.
    let tagged = Store { folder: root.join("tagged") };
    fs::create_dir_all(&tagged.folder).map_err(|e| e.to_string())?;
    let mut old = Library::default();
    let mut note = Document::new("Ghi chú", Kind::Reference, "");
    note.tags = Some(vec!["Checkout".into()]);
    old.documents.push(note);
    fs::write(tagged.metadata(), serde_json::to_vec(&old).unwrap()).map_err(|e| e.to_string())?;
    let opened = tagged.open("Trúc")?;
    require!(opened.documents[0].tags.is_none() && opened.labels(&opened.documents[0]).contains(&"Checkout".to_string()));
    tagged.open("Trúc")?;
    let backups = fs::read_dir(&tagged.folder).map_err(|e| e.to_string())?.filter(|e| e.as_ref().is_ok_and(|e| e.file_name().to_string_lossy().starts_with("library-tags-backup"))).count();
    require!(backups == 1);
    fs::write(store.metadata(), &legacy).map_err(|e| e.to_string())?;
    let mut migrated = store.load_library()?;
    require!(migrated.needs_migration());
    let backup = store.backup_legacy()?;
    require!(fs::read(&backup).ok() == fs::read(store.metadata()).ok());
    migrated.migrate("Trúc");
    require!(migrated.active_id() == Some(DEFAULT_PROJECT_ID) && migrated.current().get("REQ-007").map(String::as_str) == Some("A"));
    require!(migrated.active().unwrap().next_number == 8 && migrated.brd().len() == 1);
    require!(migrated.changes[0].approved_by.as_deref() == Some("Trúc") && migrated.changes[0].origin.as_deref() == Some("migration"));
    require!(migrated.changes[0].approved_at == Some(10.0));
    require!(migrated.changes[1].approved_by.is_none() && migrated.documents[0].project == Some(DEFAULT_PROJECT_ID));
    store.save_library(&migrated)?;
    require!(!store.load_library()?.needs_migration());

    // US-ING-01: ingest, chống trùng, giới hạn đường dẫn.
    let allowed = root.join("allowed");
    fs::create_dir_all(&allowed).unwrap();
    let attachment = allowed.join("spec.txt");
    fs::write(&attachment, "Phụ lục").unwrap();
    let secret = root.join("secret.txt");
    fs::write(&secret, "bí mật").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&secret, allowed.join("link.txt")).unwrap();
    let intake = Intake { store: store.clone(), client: "check".into(), attachments: allowed.clone(), ai_note: None };
    let ingest = |key: &str, title: &str, project: &str, attachment: Option<&str>| {
        intake.ingest(project, "email", title, "y", key, None, None, None, attachment, None, None)
    };
    let mail = intake.ingest("không gian chung", "email", "Đổi hạn hoàn tiền", "Tăng lên 14 ngày", "msg-1", Some("a@example.org"),
                             Some("2026-12-01T09:00:00Z"), None, Some(attachment.to_str().unwrap()), Some("Email"), Some("https://mail.google.com/mail/u/0/#inbox/abc"))?;
    require!(!mail.duplicate);
    expect_error("http://", intake.ingest("", "email", "Link xấu", "z", "bad-link", None, None, None, None, None, Some("javascript:alert(1)")).map(|_| ()))?;
    require!(crate::model::clean_link(" https://a.vn/x ")?.as_deref() == Some("https://a.vn/x") && crate::model::clean_link("  ")?.is_none());
    require!(ingest("msg-1", "x", "Không gian chung", None)?.id == mail.id);
    #[cfg(unix)]
    expect_error("ERR-MCP-002", ingest("msg-2", "x", "Không gian chung", Some(allowed.join("link.txt").to_str().unwrap())))?;
    expect_error("ERR-MCP-002", ingest("msg-3", "x", "Không gian chung", Some(secret.to_str().unwrap())))?;
    expect_error("ERR-MCP-001", ingest("msg-4", "", "Không gian chung", None))?;
    expect_error("ERR-MCP-003", ingest("msg-5", "x", "Không có", None))?;

    // US-CR-01: propose trỏ tới tài liệu còn trong hàng chờ; một email một CR cho mỗi REQ.
    let m = mail.id.to_string();
    let p1 = intake.propose("Không gian chung", "REQ-007", "14 ngày", "Email khách", &m, "Đoạn 1")?;
    require!(intake.propose("Không gian chung", "req-007", "14 ngày (sửa chữ)", "r", &m, "Đoạn 1")?.id == p1.id);
    let n1 = intake.propose("Không gian chung", "new", "Hiện hạn hoàn tiền", "r", &m, "Đoạn 2")?;
    let n2 = intake.propose("Không gian chung", "NEW", "Gửi email nhắc hạn", "r", &m, "Đoạn 3")?;
    require!(n1.id != n2.id);
    expect_error("ERR-MCP-001", intake.propose("Không gian chung", "new", "x", "r", &m, ""))?;
    expect_error("ERR-MCP-001", intake.propose("Không gian chung", "REQ-999", "x", "r", &m, "s"))?;
    expect_error("ERR-MCP-004", intake.propose("Không gian chung", "new", "x", "r", &Uuid::new_v4().to_string(), "s"))?;
    require!(intake.brd("Không gian chung")?.contains("4 mục trong hàng chờ"));

    // US-ING-02: nhập tài liệu trước CR, chạy lại không nhân đôi, CR thiếu nguồn ở lại hàng chờ.
    let mut orphan = Change::pending(DEFAULT_PROJECT_ID, Uuid::new_v4(), "x", "r", "s");
    orphan.suggested = Some("new".into());
    orphan.source_key = Some("orphan".into());
    store.write(&QueueItem { id: Uuid::new_v4(), created_at: now(), source_key: "orphan".into(), client: "check".into(), document: None, change: Some(orphan) })?;
    let mut library = store.load_library()?;
    let (batch, broken) = store.items(&store.pending());
    require!(batch.len() == 5 && broken.is_empty());
    let result = store.apply(&batch, &mut library);
    require!(result.done.len() == 4 && result.waiting.len() == 1 && result.failed.first().is_some_and(|f| f.contains("ERR-ING-002")));
    require!(library.documents.iter().any(|d| d.id == mail.id && d.file.as_deref().is_some_and(|f| f.starts_with("Files/")) && d.sender.as_deref() == Some("a@example.org")));
    require!(library.changes.iter().filter(|c| !c.assigned()).count() == 3);
    let mut again = library.clone();
    store.apply(&batch, &mut again);
    require!(again.changes.len() == library.changes.len() && again.documents.len() == library.documents.len());
    store.save_library(&library)?;
    store.mark_processed(&result.done, &batch);
    require!(store.pending_count() == 1);
    require!(ingest("msg-1", "x", "Không gian chung", None)?.duplicate);
    fs::write(store.pending().join("broken.json"), "{hỏng").unwrap();
    require!(store.items(&store.pending()).1 == vec!["broken.json".to_string()]);

    // Hộp thư đến chung: MCP để trống Project, ghi kênh nhận; tên cũ của Project mặc định vẫn dùng được.
    let loose = intake.ingest("", "minutes", "MoM họp sprint", "z", "asir-1", None, None, None, None, Some("MoM a-Sir"), None)?;
    let doc = store.items(&store.pending()).0.into_iter().find(|i| i.id == loose.id).and_then(|i| i.document).ok_or("thiếu mục hàng chờ")?;
    require!(doc.project.is_none() && doc.channel.as_deref() == Some("MoM a-Sir"));
    require!(library.project_named("Không gian chung").is_some_and(|p| p.id == DEFAULT_PROJECT_ID && p.name == DEFAULT_PROJECT_NAME));
    require!(!library.project_documents().iter().any(|d| d.project.is_none()));

    // US-CR-02: PO chọn REQ đích, app cấp mã theo Project, chặn REQ đích vừa đổi.
    let find = |l: &Library, f: &dyn Fn(&Change) -> bool| l.changes.iter().find(|c| f(c)).unwrap().id;
    let from_mail = find(&library, &|c| c.suggested.as_deref() == Some("REQ-007"));
    let new_one = find(&library, &|c| c.proposed == "Hiện hạn hoàn tiền");
    let new_two = find(&library, &|c| c.proposed == "Gửi email nhắc hạn");
    library.approve(new_one, None, Some("Phạm vi"), None, "Trúc")?;
    require!(library.current().get("REQ-008").map(String::as_str) == Some("Hiện hạn hoàn tiền"));
    require!(library.active().unwrap().section_of("REQ-008") == "Phạm vi");
    let approved = library.changes.iter().find(|c| c.id == new_one).unwrap();
    require!(approved.approved_by.as_deref() == Some("Trúc") && approved.approved_at.is_some() && approved.requirement == "REQ-008");
    expect_error("ERR-CR-001", library.approve(from_mail, Some("REQ-007"), None, Some("nội dung cũ đã thấy"), "Trúc"))?;
    library.approve(from_mail, Some("REQ-007"), None, Some("A"), "Trúc")?;
    require!(library.current().get("REQ-007").map(String::as_str) == Some("14 ngày"));
    require!(library.brd().last().unwrap().markdown.contains("Duyệt bởi Trúc"));
    library.reject(new_two);
    require!(library.changes.iter().any(|c| c.id == new_two && c.rejected));
    let text = library.brd().last().unwrap().markdown.clone();
    require!(text.contains("## Phạm vi\n\n### REQ-008") && text.contains("Đổi hạn hoàn tiền · Đoạn 1"));

    // US-PRJ-02: mã REQ độc lập giữa Project, tên trùng bị chặn.
    expect_error("ERR-PRJ-001", library.add_project("không gian chung"))?;
    library.add_project("Ví điện tử")?;
    require!(library.current().is_empty() && library.brd().is_empty());
    let mut wallet = Document::new("Ghi nhận họp ví", Kind::Verbal, "Cần hạn mức");
    wallet.project = library.active_project;
    wallet.speaker = Some("Lan".into());
    let mut change = Change::pending(library.active_project.unwrap(), wallet.id, "Hạn mức 5 triệu", "Họp", "Phút 3");
    change.number = library.changes.len() + 1;
    change.suggested = Some("new".into());
    let wid = change.id;
    library.documents.push(wallet);
    library.changes.push(change);
    library.approve(wid, None, None, None, "Trúc")?;
    require!(library.current().get("REQ-001").map(String::as_str) == Some("Hạn mức 5 triệu"));
    require!(library.brd().iter().map(|r| r.id).collect::<Vec<_>>() == vec![1]);
    library.active_project = Some(DEFAULT_PROJECT_ID);
    require!(!library.current().contains_key("REQ-001") && library.current().get("REQ-007").map(String::as_str) == Some("14 ngày"));

    // US-BRD-02: đổi cấu trúc sinh phiên bản mới, không xoá mục còn REQ.
    let before = library.brd().len();
    library.move_requirement("REQ-008", "Ràng buộc", "Trúc")?;
    require!(library.brd().len() == before + 1 && library.brd().last().unwrap().structural == Some(true));
    require!(library.brd().last().unwrap().markdown.contains("Đổi cấu trúc • REQ-008 chuyển sang mục Ràng buộc"));
    expect_error("ERR-BRD-001", library.set_sections(&["Mục tiêu".into()], "Trúc"))?;
    let mut sections = default_sections();
    sections.push("Phụ lục".into());
    library.set_sections(&sections, "Trúc")?;
    require!(library.active().unwrap().sections.last().map(String::as_str) == Some("Phụ lục") && library.brd().len() == before + 2);

    // Tool đọc.
    store.save_library(&library)?;
    let found = intake.search("Không gian chung", "hoàn tiền")?;
    // 2 mục: CR thiếu nguồn và biên bản MoM a-Sir chưa gán Project.
    require!(found.contains(&mail.id.to_string()) && found.contains("2 mục trong hàng chờ"));
    require!(intake.search("", "hoàn tiền")?.contains(&mail.id.to_string()));
    require!(intake.brd("Ví điện tử")?.contains("REQ-001 [Mục tiêu]: Hạn mức 5 triệu"));
    Ok(())
}

fn assistant() -> Res<()> {
    let limit = Document::new("Hạn mức chuyển tiền", Kind::Email, "Tăng hạn mức lên 500 triệu");
    let mut old = Document::new("Hạn mức cũ", Kind::Reference, "hạn mức 100 triệu");
    old.archived = true;
    let other = Document::new("Hoàn tiền", Kind::Minutes, "7 ngày");
    let terms = ["hạn mức", "500 triệu", " "].map(String::from);
    let pool = crate::ai::candidates(&terms, &[&other, &old, &limit], 12);
    require!(pool.iter().map(|d| d.id).collect::<Vec<_>>() == vec![limit.id]);
    require!(crate::ai::candidates(&["không có".into()], &[&limit], 12).is_empty());
    let hits = crate::ai::resolve(&[(0, "a".into()), (7, "bịa".into()), (-1, "bịa".into()), (0, "trùng".into())], &pool);
    require!(hits.len() == 1 && hits[0].id == limit.id && hits[0].reason == "a");
    // API OpenAI-compatible: schema strict ở mọi tầng object, đọc kết quả kể cả khi bị bọc ```json.
    let schema = crate::ai::strict(serde_json::json!({"type": "object", "properties": {"picks": {"type": "array",
        "items": {"type": "object", "properties": {"index": {"type": "integer"}}}}}}));
    require!(schema["additionalProperties"] == false && schema.pointer("/properties/picks/items/additionalProperties") == Some(&serde_json::json!(false)));
    require!(schema.pointer("/properties/picks/additionalProperties").is_none());
    let reply = |text: &str| serde_json::json!({"choices": [{"message": {"content": text}}]});
    require!(crate::ai::content_json(&reply("{\"a\": 1}"))?["a"] == 1);
    require!(crate::ai::content_json(&reply("```json\n{\"a\": 2}\n```"))?["a"] == 2);
    require!(crate::ai::content_json(&reply("không phải JSON")).is_err() && crate::ai::content_json(&serde_json::json!({})).is_err());
    // Gợi ý chỉ giữ mục có trong danh mục; tên lạ, REQ lạ, nguồn lạ bị bỏ.
    let choices = crate::ai::Choices { tags: vec![(1, "Ví / Hoàn tiền".into()), (2, "Napas".into())],
        correspondents: vec![(9, "Napas".into())], requirements: vec![("REQ-001".into(), "7 ngày".into())], projects: vec![] };
    let got = crate::ai::read_suggestion(&serde_json::json!({"tags": ["Ví / Hoàn tiền", "Bịa", "Ví / Hoàn tiền"], "correspondent": "Không rõ",
        "requirements": ["REQ-001", "REQ-999"], "kind": "Email", "summary": " Tóm tắt "}), &choices);
    require!(got.tag_ids == vec![1] && got.correspondent.is_none() && got.requirements == vec!["REQ-001"] && got.kind.as_deref() == Some("Email") && got.summary == "Tóm tắt");
    require!(crate::ai::read_suggestion(&serde_json::json!({"correspondent": "Napas"}), &choices).correspondent == Some(9));
    // Tài liệu chưa gán Project: AI chọn Project, tag của Project khác bị bỏ, tag chung giữ lại.
    let (wallet, card) = (Uuid::new_v4(), Uuid::new_v4());
    let open = crate::ai::Choices { tags: vec![(1, "Ví".into()), (2, "Ví / Hoàn tiền".into()), (3, "Thẻ".into()), (4, "Napas".into())],
        correspondents: vec![], requirements: vec![], projects: vec![(wallet, "Ví".into()), (card, "Thẻ".into())] };
    let got = crate::ai::read_suggestion(&serde_json::json!({"project": "Ví", "tags": ["Ví / Hoàn tiền", "Thẻ", "Napas"], "kind": "Email", "summary": ""}), &open);
    require!(got.project == Some(wallet) && got.tag_ids == vec![2, 4]);
    require!(crate::ai::read_suggestion(&serde_json::json!({"project": "Không rõ", "kind": "Email", "summary": ""}), &open).project.is_none());
    // Tag mới AI đề xuất: bỏ tên trùng tag có sẵn (theo tên cuối), trùng tên Project, chứa "/", trùng nhau; tối đa 2.
    let got = crate::ai::read_suggestion(&serde_json::json!({"new_tags": ["hoàn tiền", "Thẻ", "A/B", "  Hạn   mức ", "hạn mức", "Spec API", "Thứ ba"],
        "kind": "Email", "summary": ""}), &open);
    require!(got.new_tags == vec!["Hạn mức", "Spec API"]);
    // Tóm tắt: bỏ ý không tên và chi tiết trống, cắt còn 6 ý × 4 chi tiết; không có ý nào thì báo lỗi.
    let many: Vec<_> = (0..8).map(|i| serde_json::json!({"title": format!("Ý {i}"), "details": ["a", " ", "b", "c", "d", "e"]})).collect();
    let o = crate::ai::read_outline(&serde_json::json!({"overview": " Tổng quan ", "points": many}))?;
    require!(o.overview == "Tổng quan" && o.points.len() == 6 && o.points[0].details == vec!["a", "b", "c", "d"]);
    require!(crate::ai::read_outline(&serde_json::json!({"overview": "x", "points": [{"title": ""}]})).is_err());
    // Cài đặt AI: http chỉ cho máy này; key cũ chỉ giữ khi địa chỉ không đổi.
    let old = crate::ai::Config { url: "https://api.openai.com/v1".into(), model: "m".into(), key: "bi-mat".into(), ..Default::default() };
    require!(crate::ai::updated(&old, "https://api.openai.com/v1/", "m2", "")?.key == "bi-mat");
    require!(crate::ai::updated(&old, "https://khac.example/v1", "m", "")?.key.is_empty());
    require!(crate::ai::updated(&old, "", "m", "")?.key.is_empty());
    for url in ["http://127.0.0.1:11434/v1", "http://localhost/v1", "http://[::1]:8080/v1"] { require!(crate::ai::updated(&old, url, "", "").is_ok()); }
    for url in ["http://example.com/v1", "http://localhost.evil.example/v1", "http://localhost:80@evil.example/v1", "ftp://x"] {
        require!(crate::ai::updated(&old, url, "", "").is_err());
    }
    let mut summarized = other.clone();
    summarized.summary = Some("chính sách đổi trả".into());
    require!(summarized.matches("đổi trả", None, &[]));
    let mut scoped = Library::default();
    let mut mine = Document::new("Cũ của Project này", Kind::Reference, "");
    mine.project = scoped.active_project;
    mine.added = -1e9;
    let mut foreign = Document::new("Cũ của Project khác", Kind::Reference, "");
    foreign.project = Some(Uuid::new_v4());
    foreign.added = -1e9;
    let unassigned = Document::new("Chưa gán Project", Kind::Email, "");
    let (mine_id, foreign_id) = (mine.id, foreign.id);
    scoped.documents = vec![mine, foreign, unassigned];
    // Rà soát lưu trữ tính trên mọi Project, giao diện lọc theo phạm vi đang xem; Project chỉ gồm tài liệu đã gán.
    require!(scoped.cleanup().iter().map(|d| d.id).collect::<Vec<_>>() == vec![mine_id, foreign_id]);
    require!(scoped.project_documents().iter().map(|d| d.id).collect::<Vec<_>>() == vec![mine_id]);
    Ok(())
}

fn catalog() -> Res<()> {
    use crate::catalog::{Algorithm as A, Catalog, Rule};
    let rule = |algorithm, pattern: &str| Rule { algorithm, pattern: pattern.into(), insensitive: true };
    let text = "Biên bản họp với Napas về hoàn tiền 14 ngày";
    require!(rule(A::Any, "visa \"hoàn tiền\"").matches(text) && !rule(A::Any, "visa \"hoàn trả\"").matches(text));
    require!(rule(A::All, "napas hoàn").matches(text) && !rule(A::All, "napas visa").matches(text));
    require!(rule(A::Exact, "hoàn tiền 14").matches(text) && !rule(A::Exact, "hoàn tiền 7").matches(text));
    require!(rule(A::Regex, r"\d+ ngày").matches(text) && !rule(A::None, "napas").matches(text));
    require!(rule(A::Fuzzy, "bien bản họp với Napaz!").matches(text) && !rule(A::Fuzzy, "Napaz").matches(text));
    require!(!Rule { insensitive: false, ..rule(A::Exact, "napas") }.matches(text));
    require!(rule(A::Regex, "(").validate().is_err() && rule(A::Any, " ").validate().is_err());

    let mut c = Catalog::default();
    let mut parent = None;
    for name in ["A", "B", "C", "D", "E"] { parent = Some(c.save_tag(None, name, parent, Rule::default())?); }
    require!(c.save_tag(None, "F", parent, Rule::default()).is_err());
    let a = c.tags[0].id;
    require!(c.save_tag(Some(a), "A", parent, Rule::default()).is_err());
    require!(c.close(&[parent.unwrap(), 999]).len() == 5 && c.path(parent.unwrap()) == "A / B / C / D / E");
    require!(c.save_tag(None, "a", None, Rule::default()).is_err());

    let mut l = Library::default();
    let pid = l.active_project.unwrap();
    let mut old = Document::new("Ghi chú cũ", Kind::Reference, "");
    old.tags = Some(vec!["Checkout".into(), "Thuật ngữ".into(), crate::model::LEGACY_DECISION_TAG.into()]);
    l.documents.push(old);
    require!(l.normalize() && !l.normalize());
    // Tag biên bản của màn Grill with Docs cũ mang tên màn mới.
    require!(l.has_tag_named(&l.documents[0], crate::model::DECISION_TAG) && !l.has_tag_named(&l.documents[0], crate::model::LEGACY_DECISION_TAG));
    // Nhận gợi ý AI: tài liệu chưa gán nhận Project được gợi ý; tài liệu đã gán giữ Project cũ; Project lạ bị bỏ.
    let mut loose = Document::new("Email chưa gán", Kind::Email, "");
    loose.project = None;
    let (loose_id, old_id) = (loose.id, l.documents[0].id);
    l.documents.push(loose);
    let tip = |project| crate::ai::Suggestion { tag_ids: vec![], tags: vec![], correspondent: None, correspondent_name: None,
        kind: Some("Email".into()), requirements: vec![], summary: "Tóm tắt".into(), project, project_name: None, new_tags: vec![] };
    crate::app::accept(&mut l, loose_id, tip(Some(pid)))?;
    l.add_project("Thẻ")?;
    let other = l.active_project.unwrap();
    l.active_project = Some(pid);
    l.documents[0].project = Some(pid);
    crate::app::accept(&mut l, old_id, tip(Some(other)))?;
    let project_of = |l: &Library, id| l.documents.iter().find(|d| d.id == id).and_then(|d| d.project);
    require!(project_of(&l, loose_id) == Some(pid) && project_of(&l, old_id) == Some(pid));
    l.documents[0].project = None;
    l.projects.as_mut().unwrap().retain(|p| p.id == pid);
    let mut stray = Document::new("Lạc", Kind::Email, "");
    stray.project = None;
    let stray_id = stray.id;
    l.documents.push(stray);
    crate::app::accept(&mut l, stray_id, tip(Some(Uuid::new_v4())))?;
    require!(project_of(&l, stray_id).is_none());
    l.documents.retain(|d| d.id == old_id);
    let catalog = l.catalog();
    let root = catalog.tags.iter().find(|t| t.project == Some(pid)).map(|t| t.id).ok_or("thiếu tag gốc Project")?;
    require!(l.documents[0].tags.is_none() && l.has_tag_named(&l.documents[0], "Thuật ngữ") && l.labels(&l.documents[0]).contains(&"Checkout".into()));

    let mut c = l.catalog();
    let feature = c.save_tag(None, "Hoàn tiền", Some(root), rule(A::Any, "hoàn"))?;
    let foreign = c.save_tag(None, "Ngoài", None, Rule::default())?;
    c.tags.iter_mut().find(|t| t.id == foreign).unwrap().project = Some(Uuid::new_v4());
    let napas = c.save_correspondent(None, "Napas", rule(A::Exact, "napas"))?;
    c.set_kind_rule(Kind::Minutes, rule(A::Any, "\"biên bản\""))?;
    require!(c.save_tag(Some(root), "Đổi tên", None, Rule::default()).is_err());
    l.catalog = Some(c);
    let mut inbox = Document::new(text, Kind::Reference, "");
    inbox.inbox = Some(true);
    inbox.project = Some(pid);
    inbox.tag_ids = Some(vec![foreign]);
    let mut filed = inbox.clone();
    filed.id = Uuid::new_v4();
    filed.inbox = Some(false);
    let (iid, fid) = (inbox.id, filed.id);
    l.documents.extend([inbox, filed]);
    l.normalize();
    l.auto_assign(iid);
    l.auto_assign(fid);
    let d = l.documents.iter().find(|d| d.id == iid).unwrap();
    require!(d.tag_ids == Some(vec![root, feature]) && d.correspondent == Some(napas) && d.kind == Kind::Minutes);
    let f = l.documents.iter().find(|d| d.id == fid).unwrap();
    require!(f.tag_ids.is_none() && f.correspondent.is_none() && f.kind == Kind::Reference);
    require!(l.delete_tag(root).is_err());
    l.delete_tag(feature)?;
    l.delete_correspondent(napas);
    let d = l.documents.iter().find(|d| d.id == iid).unwrap();
    require!(d.tag_ids == Some(vec![root]) && d.correspondent.is_none());

    l.propose("REQ-001", "14 ngày", "Napas", Some(fid), "Mục 1", "ui")?;
    l.approve(l.changes[0].id, None, None, None, "Trúc")?;
    require!(l.documents_for(pid, "REQ-001").iter().map(|d| d.id).collect::<Vec<_>>() == vec![fid]);
    l.documents.iter_mut().find(|d| d.id == iid).unwrap().requirements = Some(vec!["REQ-001".into()]);
    require!(l.documents_for(pid, "REQ-001").len() == 2);
    Ok(())
}

/// PDF tối thiểu một trang chữ Helvetica, để kiểm trích văn bản không cần công cụ ngoài.
fn auto_match() -> Res<()> {
    use crate::catalog::{Algorithm, Rule};
    let auto = Rule { algorithm: Algorithm::Auto, ..Rule::default() };
    require!(auto.validate().is_ok() && !auto.matches("hoàn tiền"));
    let mut l = Library::default();
    let pid = l.active_project.unwrap();
    l.normalize();
    let mut c = l.catalog();
    let root = c.tags.iter().find(|t| t.project == Some(pid)).unwrap().id;
    let refund = c.save_tag(None, "Hoàn tiền", Some(root), auto.clone())?;
    let napas = c.save_correspondent(None, "Napas", auto.clone())?;
    c.set_kind_rule(Kind::Analysis, auto.clone())?;
    l.catalog = Some(c);
    let refunds = ["Hoàn tiền giao dịch lỗi qua Napas trong 7 ngày", "Quy trình hoàn tiền khi khách bị trừ tiền hai lần",
                   "Hoàn tiền cho giao dịch QR thất bại, đối soát với Napas", "Thời hạn hoàn tiền và tra soát giao dịch lỗi"];
    let others = ["Thiết kế màn hình đăng nhập bằng sinh trắc học", "Hạn mức chuyển tiền theo hạng khách hàng",
                  "Biên bản họp sprint về onboarding eKYC", "Nghiên cứu ví điện tử đối thủ năm 2026"];
    for (i, t) in refunds.iter().enumerate() {
        let mut d = Document::new(&format!("Tài liệu {i}"), Kind::Analysis, t);
        (d.project, d.inbox, d.tag_ids, d.correspondent) = (Some(pid), Some(false), Some(vec![root, refund]), Some(napas));
        l.documents.push(d);
    }
    for (i, t) in others.iter().enumerate() {
        let mut d = Document::new(&format!("Khác {i}"), Kind::Minutes, t);
        (d.project, d.inbox) = (Some(pid), Some(false));
        l.documents.push(d);
    }
    // Tài liệu còn ở Hộp thư đến không dùng để học, dù mang tag.
    let mut noise = Document::new("Nhiễu", Kind::Minutes, "đăng nhập sinh trắc học");
    (noise.project, noise.inbox, noise.tag_ids) = (Some(pid), Some(true), Some(vec![root, refund]));
    l.documents.push(noise);
    let fresh = |l: &mut Library, text: &str| -> Res<Document> {
        let mut d = Document::new("Mới", Kind::Minutes, text);
        (d.project, d.inbox) = (Some(pid), Some(true));
        let id = d.id;
        l.documents.push(d);
        l.auto_assign(id);
        Ok(l.documents.iter().find(|d| d.id == id).cloned().ok_or("mất tài liệu")?)
    };
    let hit = fresh(&mut l, "Khách yêu cầu hoàn tiền giao dịch lỗi, cần tra soát với Napas")?;
    require!(hit.tag_ids.iter().flatten().any(|t| *t == refund) && hit.correspondent == Some(napas) && hit.kind == Kind::Analysis);
    let miss = fresh(&mut l, "Thiết kế màn hình đăng nhập mới bằng sinh trắc học")?;
    require!(!miss.tag_ids.iter().flatten().any(|t| *t == refund) && miss.correspondent.is_none() && miss.kind == Kind::Minutes);
    // Dưới 3 tài liệu mang nhãn thì không học nhãn đó.
    let mut few = l.catalog();
    let rare = few.save_tag(None, "Hiếm", Some(root), auto.clone())?;
    l.catalog = Some(few);
    l.documents[0].tag_ids.as_mut().unwrap().push(rare);
    l.documents[1].tag_ids.as_mut().unwrap().push(rare);
    let again = fresh(&mut l, "Hoàn tiền giao dịch lỗi qua Napas trong 7 ngày")?;
    require!(again.tag_ids.iter().flatten().any(|t| *t == refund) && !again.tag_ids.iter().flatten().any(|t| *t == rare));

    // Tag AI tạo: con của tag gốc Project, luật Auto, đánh dấu AI; tên đã có thì dùng lại; lưu ở Danh mục thì hết đánh dấu.
    let id = again.id;
    let tip = crate::ai::Suggestion { tag_ids: vec![], tags: vec![], correspondent: None, correspondent_name: None, kind: None, requirements: vec![],
        summary: String::new(), project: None, project_name: None, new_tags: vec!["Tra soát".into(), "hoàn tiền".into()] };
    crate::app::accept(&mut l, id, tip)?;
    l.documents.iter_mut().find(|d| d.id == id).unwrap().kind = Kind::Minutes;
    let other_kind = crate::ai::Suggestion { tag_ids: vec![], tags: vec![], correspondent: None, correspondent_name: None, kind: Some(Kind::Email.label().into()),
        requirements: vec![], summary: String::new(), project: None, project_name: None, new_tags: vec![] };
    crate::app::accept_auto(&mut l, id, other_kind)?;
    require!(l.documents.iter().find(|d| d.id == id).unwrap().kind == Kind::Minutes);
    l.normalize();
    let c = l.catalog();
    let made = c.tags.iter().find(|t| t.name == "Tra soát").ok_or("thiếu tag AI tạo")?;
    require!(made.ai && made.parent == Some(root) && made.rule.algorithm == Algorithm::Auto && c.tags.iter().filter(|t| t.name.to_lowercase() == "hoàn tiền").count() == 1);
    let tags = &l.documents.iter().find(|d| d.id == id).unwrap().tag_ids;
    require!(tags.iter().flatten().any(|t| *t == made.id) && tags.iter().flatten().any(|t| *t == refund));
    let mut c = l.catalog();
    c.save_tag(Some(made.id), "Tra soát", Some(root), auto)?;
    require!(!c.tag(made.id).unwrap().ai);
    Ok(())
}

fn tiny_pdf(text: &str) -> Vec<u8> {
    let stream = format!("BT /F1 24 Tf 40 110 Td ({text}) Tj ET");
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 250] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_string(),
        format!("<< /Length {} >>\nstream\n{stream}\nendstream", stream.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![];
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for o in offsets { out.extend(format!("{o:010} 00000 n \n").as_bytes()); }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).as_bytes());
    out
}

fn indexing() -> Res<()> {
    let root = temp_root();
    let txt = root.join("sample.txt");
    fs::write(&txt, "Refund policy").unwrap();
    require!(crate::index::read(&txt).0 == "Refund policy");
    let pdf = root.join("sample.pdf");
    fs::write(&pdf, tiny_pdf("Refund policy")).unwrap();
    let (text, status) = crate::index::read(&pdf);
    let _ = fs::remove_dir_all(&root);
    require!(contains_folded(&text, "Refund policy") || { eprintln!("PDF: {status} · {text}"); false });

    let mut client = String::new();
    let init = crate::mcp::handle(&serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"check"}}}), &mut client).unwrap();
    require!(client == "check" && init["result"]["protocolVersion"] == "2025-06-18");
    require!(crate::mcp::handle(&serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"}), &mut client).is_none());
    let list = crate::mcp::handle(&serde_json::json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}), &mut client).unwrap();
    require!(list["result"]["tools"].as_array().map(|t| t.len()) == Some(4));
    Ok(())
}

#[cfg(test)]
#[test]
fn self_check() { run().unwrap(); }
