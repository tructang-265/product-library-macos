//! Danh mục có ID theo mô hình Paperless-ngx: Tag (phân cấp), Nguồn (correspondent), Loại tài liệu.
//! Mỗi mục có luật tự gán (matching) chạy khi tài liệu mới vào Hộp thư đến.
use crate::model::{Document, Kind, Library, Res, DECISION_TAG, DEFAULT_PROJECT_ID, DEFAULT_PROJECT_NAME, LEGACY_DECISION_TAG, LEGACY_DEFAULT_PROJECT_NAME};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use uuid::Uuid;

/// Thuật toán khớp, cùng tên với Paperless-ngx. Auto học từ tài liệu đã phân loại (xem `auto.rs`).
/// Mặc định None để dữ liệu cũ giữ nguyên; UI chọn sẵn Auto cho tag và nguồn mới, như Paperless.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Algorithm { #[default] None, Any, All, Exact, Regex, Fuzzy, Auto }

fn yes() -> bool { true }

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    #[serde(default)] pub algorithm: Algorithm,
    #[serde(default)] pub pattern: String,
    /// Không phân biệt hoa thường (dấu tiếng Việt vẫn phân biệt).
    #[serde(default = "yes")] pub insensitive: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Tag {
    pub id: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub parent: Option<u32>,
    /// Tag gốc của một Project; tên theo tên Project, không xoá được. Tag con của nó là feature.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub project: Option<Uuid>,
    #[serde(default)] pub rule: Rule,
    /// Một màu trong TAG_COLORS; không có thì UI chọn theo id.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub color: Option<String>,
    /// AI tạo khi phân loại; hết đánh dấu khi PO lưu tag ở Danh mục.
    #[serde(default, skip_serializing_if = "is_false")] pub ai: bool,
}

fn is_false(b: &bool) -> bool { !b }

/// Màu nền tag, chữ trắng trên các màu này đạt tương phản ≥ 4.5:1 (WCAG AA).
pub const TAG_COLORS: [&str; 8] = ["#0f7c77", "#2e6f9e", "#5b6b8c", "#7a5c99", "#9c4a3c", "#a0522d", "#6b7d2c", "#7a6a2c"];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Correspondent { pub id: u32, pub name: String, #[serde(default)] pub rule: Rule }

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct KindRule { pub kind: Kind, pub rule: Rule }

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    #[serde(default)] pub tags: Vec<Tag>,
    #[serde(default)] pub correspondents: Vec<Correspondent>,
    #[serde(default)] pub kinds: Vec<KindRule>,
    #[serde(default)] pub next_id: u32,
}

pub const MAX_DEPTH: usize = 5;
/// Paperless dùng partial_ratio với score_cutoff=90.
const FUZZY_THRESHOLD: f64 = 0.9;

impl Rule {
    pub fn validate(&self) -> Res<()> {
        if !matches!(self.algorithm, Algorithm::None | Algorithm::Auto) && self.pattern.trim().is_empty() {
            return Err("Nhập chuỗi khớp cho luật tự gán, hoặc chọn thuật toán Không.".into());
        }
        if self.algorithm == Algorithm::Regex {
            RegexBuilder::new(&self.pattern).build().map_err(|e| format!("Biểu thức chính quy không hợp lệ: {e}"))?;
        }
        Ok(())
    }

    fn word(&self, term: &str) -> Option<Regex> {
        RegexBuilder::new(&format!(r"\b{}\b", regex::escape(term))).case_insensitive(self.insensitive).build().ok()
    }

    /// Any/All tách từ theo khoảng trắng; cụm trong ngoặc kép giữ nguyên.
    fn terms(&self) -> Vec<String> {
        let mut out = vec![];
        for (i, part) in self.pattern.split('"').enumerate() {
            if i % 2 == 1 { if !part.trim().is_empty() { out.push(part.trim().to_string()); } }
            else { out.extend(part.split_whitespace().map(String::from)); }
        }
        out
    }

    pub fn matches(&self, text: &str) -> bool {
        let pattern = self.pattern.trim();
        if pattern.is_empty() || self.algorithm == Algorithm::Auto { return false; }
        match self.algorithm {
            Algorithm::None | Algorithm::Auto => false,
            Algorithm::Any => self.terms().iter().any(|t| self.word(t).is_some_and(|r| r.is_match(text))),
            Algorithm::All => { let t = self.terms(); !t.is_empty() && t.iter().all(|t| self.word(t).is_some_and(|r| r.is_match(text))) }
            Algorithm::Exact => self.word(pattern).is_some_and(|r| r.is_match(text)),
            Algorithm::Regex => RegexBuilder::new(pattern).case_insensitive(self.insensitive).build().is_ok_and(|r| r.is_match(text)),
            Algorithm::Fuzzy => {
                // Như Paperless: bỏ dấu câu ở cả hai phía trước khi so.
                let clean = |s: &str| -> String { let s: String = s.chars().filter(|c| c.is_alphanumeric() || c.is_whitespace()).collect();
                                                   if self.insensitive { s.to_lowercase() } else { s } };
                partial_ratio(&clean(pattern), &clean(text)) >= FUZZY_THRESHOLD
            }
        }
    }
}

/// Độ giống của `needle` với đoạn giống nhất trong `haystack` (1 - khoảng cách Levenshtein / độ dài).
// shortcut: quét tối đa 20.000 ký tự đầu, đủ cho văn bản thường; đổi sang chỉ mục n-gram nếu luật Fuzzy chạy chậm.
pub fn partial_ratio(needle: &str, haystack: &str) -> f64 {
    let n: Vec<char> = needle.chars().collect();
    let h: Vec<char> = haystack.chars().take(20_000).collect();
    if n.is_empty() { return 0.0; }
    if h.len() <= n.len() { return 1.0 - levenshtein(&n, &h) as f64 / n.len() as f64; }
    (0..=h.len() - n.len()).map(|i| levenshtein(&n, &h[i..i + n.len()]))
        .min().map(|d| 1.0 - d as f64 / n.len() as f64).unwrap_or(0.0)
}

fn levenshtein(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cur = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != cb)).min(row[j] + 1).min(cur + 1);
            prev = cur;
        }
    }
    row[b.len()]
}

impl Catalog {
    pub fn tag(&self, id: u32) -> Option<&Tag> { self.tags.iter().find(|t| t.id == id) }

    pub fn ancestors(&self, id: u32) -> Vec<u32> {
        let mut out = vec![];
        let mut cur = self.tag(id).and_then(|t| t.parent);
        while let Some(p) = cur {
            if out.contains(&p) || out.len() > MAX_DEPTH { break; }
            out.push(p);
            cur = self.tag(p).and_then(|t| t.parent);
        }
        out
    }

    pub fn descendants(&self, id: u32) -> Vec<u32> {
        self.tags.iter().filter(|t| self.ancestors(t.id).contains(&id)).map(|t| t.id).collect()
    }

    /// Project của tag: tag gốc Project hoặc một tổ tiên của nó. None là tag dùng chung.
    pub fn project_of(&self, id: u32) -> Option<Uuid> {
        std::iter::once(id).chain(self.ancestors(id)).find_map(|t| self.tag(t)?.project)
    }

    /// Đường dẫn hiển thị, ví dụ `Ví điện tử / Hoàn tiền`.
    pub fn path(&self, id: u32) -> String {
        let mut names: Vec<String> = self.ancestors(id).iter().rev().filter_map(|a| self.tag(*a)).map(|t| t.name.clone()).collect();
        names.extend(self.tag(id).map(|t| t.name.clone()));
        names.join(" / ")
    }

    /// Tag dùng được cho tài liệu thuộc `project`: tag chung và tag trong cây của Project đó.
    pub fn in_scope(&self, project: Option<Uuid>) -> Vec<&Tag> {
        self.tags.iter().filter(|t| { let p = self.project_of(t.id); p.is_none() || p == project }).collect()
    }

    /// Gắn tag con thì gắn luôn tag cha (Paperless nested tags); bỏ ID không tồn tại.
    pub fn close(&self, ids: &[u32]) -> Vec<u32> {
        let mut set: BTreeSet<u32> = BTreeSet::new();
        for id in ids.iter().filter(|i| self.tag(**i).is_some()) {
            set.insert(*id);
            set.extend(self.ancestors(*id));
        }
        set.into_iter().collect()
    }

    fn next(&mut self) -> u32 {
        self.next_id = self.next_id.max(self.tags.iter().map(|t| t.id).chain(self.correspondents.iter().map(|c| c.id)).max().unwrap_or(0)) + 1;
        self.next_id
    }

    /// Tìm theo tên (không phân biệt hoa thường) trong cùng tag cha; tạo mới nếu chưa có.
    pub fn ensure_tag(&mut self, name: &str, parent: Option<u32>) -> u32 {
        let name = name.trim();
        if let Some(t) = self.tags.iter().find(|t| t.parent == parent && t.name.to_lowercase() == name.to_lowercase()) { return t.id; }
        let id = self.next();
        self.tags.push(Tag { id, name: name.into(), parent, project: None, rule: Rule::default(), color: None, ai: false });
        id
    }

    pub fn save_tag(&mut self, id: Option<u32>, name: &str, parent: Option<u32>, rule: Rule) -> Res<u32> {
        let name = name.trim();
        if name.is_empty() { return Err("Nhập tên tag.".into()); }
        rule.validate()?;
        if let Some(p) = parent {
            if self.tag(p).is_none() { return Err("Tag cha không tồn tại.".into()); }
            if id.is_some_and(|i| i == p || self.ancestors(p).contains(&i)) { return Err("Tag cha không được là chính nó hoặc tag con của nó.".into()); }
            let below = id.map(|i| self.descendants(i).iter().map(|d| self.ancestors(*d).iter().take_while(|a| **a != i).count() + 1).max().unwrap_or(0)).unwrap_or(0);
            if self.ancestors(p).len() + 2 + below > MAX_DEPTH { return Err(format!("Cây tag tối đa {MAX_DEPTH} tầng.")); }
        }
        if self.tags.iter().any(|t| Some(t.id) != id && t.parent == parent && t.name.to_lowercase() == name.to_lowercase()) {
            return Err(format!("Đã có tag {name} ở cùng cấp."));
        }
        match id {
            Some(i) => {
                let t = self.tags.iter_mut().find(|t| t.id == i).ok_or("Không tìm thấy tag.")?;
                if t.project.is_some() && (t.name != name || parent.is_some()) {
                    return Err("Tag gốc của Project giữ tên và vị trí theo Project; chỉ sửa được luật tự gán.".into());
                }
                t.name = name.into(); t.parent = parent; t.rule = rule; t.ai = false;
                Ok(i)
            }
            None => {
                let i = self.next();
                self.tags.push(Tag { id: i, name: name.into(), parent, project: None, rule, color: None, ai: false });
                Ok(i)
            }
        }
    }

    pub fn save_correspondent(&mut self, id: Option<u32>, name: &str, rule: Rule) -> Res<u32> {
        let name = name.trim();
        if name.is_empty() { return Err("Nhập tên nguồn.".into()); }
        rule.validate()?;
        if self.correspondents.iter().any(|c| Some(c.id) != id && c.name.to_lowercase() == name.to_lowercase()) {
            return Err(format!("Đã có nguồn {name}."));
        }
        match id {
            Some(i) => {
                let c = self.correspondents.iter_mut().find(|c| c.id == i).ok_or("Không tìm thấy nguồn.")?;
                c.name = name.into(); c.rule = rule;
                Ok(i)
            }
            None => { let i = self.next(); self.correspondents.push(Correspondent { id: i, name: name.into(), rule }); Ok(i) }
        }
    }

    pub fn set_kind_rule(&mut self, kind: Kind, rule: Rule) -> Res<()> {
        rule.validate()?;
        self.kinds.retain(|k| k.kind != kind);
        if rule.algorithm != Algorithm::None { self.kinds.push(KindRule { kind, rule }); }
        Ok(())
    }
}

fn matchable(d: &Document) -> String { format!("{}\n{}\n{}", d.title, d.notes, d.indexed_text) }

impl Library {
    pub fn catalog(&self) -> Catalog { self.catalog.clone().unwrap_or_default() }

    /// Chạy sau mọi thay đổi: chuyển tag chữ cũ sang ID, tạo tag gốc cho Project, giữ tag cha, bỏ liên kết hỏng.
    /// Trả true khi dữ liệu cũ vừa được chuyển đổi (để gọi nơi sao lưu trước khi lưu).
    pub fn normalize(&mut self) -> bool {
        let converting = self.catalog.is_none();
        if let Some(p) = self.projects.iter_mut().flatten().find(|p| p.id == DEFAULT_PROJECT_ID && p.name == LEGACY_DEFAULT_PROJECT_NAME) {
            p.name = DEFAULT_PROJECT_NAME.into();
        }
        let mut catalog = self.catalog.take().unwrap_or_default();
        for p in self.projects.clone().unwrap_or_default() {
            match catalog.tags.iter_mut().find(|t| t.project == Some(p.id)) {
                Some(t) => t.name = p.name.clone(),
                None => {
                    let id = catalog.next();
                    catalog.tags.push(Tag { id, name: p.name.clone(), parent: None, project: Some(p.id), rule: Rule::default(), color: None, ai: false });
                }
            }
        }
        for d in &mut self.documents {
            if let Some(names) = d.tags.take() {
                let mut ids = d.tag_ids.clone().unwrap_or_default();
                ids.extend(names.iter().filter(|n| !n.trim().is_empty()).map(|n| catalog.ensure_tag(n, None)));
                d.tag_ids = Some(ids);
            }
            if let Some(ids) = &d.tag_ids {
                // Tag thuộc Project khác bị bỏ: tài liệu chỉ mang tag chung và tag của Project mình.
                let ids: Vec<u32> = ids.iter().copied().filter(|t| { let p = catalog.project_of(*t); p.is_none() || p == d.project }).collect();
                d.tag_ids = Some(catalog.close(&ids)).filter(|v| !v.is_empty());
            }
            if d.correspondent.is_some_and(|c| !catalog.correspondents.iter().any(|x| x.id == c)) { d.correspondent = None; }
        }
        // Tag biên bản của màn Grill with Docs cũ đổi theo tên màn mới, trừ khi đã có tag tên mới.
        let root = |t: &Tag, n: &str| t.name == n && t.parent.is_none() && t.project.is_none();
        if !catalog.tags.iter().any(|t| root(t, DECISION_TAG)) {
            if let Some(t) = catalog.tags.iter_mut().find(|t| root(t, LEGACY_DECISION_TAG)) { t.name = DECISION_TAG.into(); }
        }
        self.catalog = Some(catalog);
        converting
    }

    /// Luật tự gán cho tài liệu còn chờ phân loại: thêm tag khớp, điền nguồn và loại nếu khớp.
    /// Luật chữ chạy trước; Auto thêm tag và chỉ điền nguồn, loại khi luật chữ chưa điền.
    pub fn auto_assign(&mut self, id: Uuid) {
        use crate::auto::Label;
        let catalog = self.catalog();
        let auto = catalog.tags.iter().map(|t| t.rule.algorithm).chain(catalog.correspondents.iter().map(|c| c.rule.algorithm))
            .chain(catalog.kinds.iter().map(|k| k.rule.algorithm)).any(|a| a == Algorithm::Auto);
        let guess = match self.documents.iter().find(|d| d.id == id && d.inbox == Some(true)) {
            Some(d) if auto => crate::auto::model(self).predict(d),
            _ => vec![],
        };
        let Some(d) = self.documents.iter_mut().find(|d| d.id == id && d.inbox == Some(true)) else { return };
        let text = matchable(d);
        let scope: Vec<u32> = catalog.in_scope(d.project).iter().map(|t| t.id).collect();
        let mut ids = d.tag_ids.clone().unwrap_or_default();
        ids.extend(catalog.in_scope(d.project).iter().filter(|t| t.rule.matches(&text)).map(|t| t.id));
        ids.extend(guess.iter().filter_map(|(l, _)| match l { Label::Tag(t) if scope.contains(t) => Some(*t), _ => None }));
        d.tag_ids = Some(catalog.close(&ids)).filter(|v| !v.is_empty());
        if d.correspondent.is_none() {
            d.correspondent = catalog.correspondents.iter().find(|c| c.rule.matches(&text)).map(|c| c.id)
                .or_else(|| guess.iter().find_map(|(l, _)| match l { Label::Correspondent(c) => Some(*c), _ => None }));
        }
        match catalog.kinds.iter().find(|k| k.rule.matches(&text)) {
            Some(k) => d.kind = k.kind,
            None => if let Some(k) = guess.iter().find_map(|(l, _)| match l { Label::Kind(k) => Some(*k), _ => None }) { d.kind = k; },
        }
    }

    /// Đặt lại tag của một tài liệu (người dùng sửa tag AI đã gắn). `new` là tên tag gõ mới: trùng tên thì dùng lại,
    /// chưa có thì tạo trong cây tag của Project, luật Auto để học dần.
    pub fn set_tags(&mut self, id: Uuid, mut tags: Vec<u32>, new: Option<&str>) -> Res<()> {
        let project = self.documents.iter().find(|d| d.id == id).ok_or("Không tìm thấy tài liệu.")?.project;
        let mut c = self.catalog();
        if let Some(name) = new.map(str::trim).filter(|n| !n.is_empty()) {
            let found = c.in_scope(project).iter().find(|t| t.name.to_lowercase() == name.to_lowercase()).map(|t| t.id);
            let tag = match found {
                Some(t) => t,
                None => {
                    let root = c.tags.iter().find(|t| project.is_some() && t.project == project).map(|t| t.id);
                    c.save_tag(None, name, root, Rule { algorithm: Algorithm::Auto, ..Rule::default() })?
                }
            };
            tags.push(tag);
        }
        let ids = c.close(&tags);
        self.catalog = Some(c);
        let d = self.documents.iter_mut().find(|d| d.id == id).ok_or("Không tìm thấy tài liệu.")?;
        d.tag_ids = Some(ids).filter(|v| !v.is_empty());
        Ok(())
    }

    /// Thêm một tag (có sẵn hoặc mới) cho nhiều tài liệu. Một tài liệu không hợp lệ thì trả lỗi, `update` bỏ cả lượt.
    pub fn tag_many(&mut self, ids: &[Uuid], tag: Option<u32>, new: Option<&str>) -> Res<()> {
        for &id in ids {
            let d = self.documents.iter().find(|d| d.id == id).ok_or("Không tìm thấy tài liệu.")?;
            let (project, mut tags) = (d.project, d.tag_ids.clone().unwrap_or_default());
            if let Some(t) = tag {
                if !self.catalog().in_scope(project).iter().any(|x| x.id == t) { return Err("Tag không thuộc Project của tài liệu.".into()); }
                tags.push(t);
            }
            self.set_tags(id, tags, new)?;
        }
        Ok(())
    }

    /// Tag cho tệp nhập từ thư mục: `names` đi từ thư mục được chọn tới thư mục chứa tệp. Trùng tên thì dùng lại.
    /// Sâu quá MAX_DEPTH tầng thì tệp mang tag của tầng sâu nhất còn được phép.
    pub fn folder_tags(&mut self, project: Option<Uuid>, names: &[String]) -> Vec<u32> {
        let mut c = self.catalog();
        let mut parent = c.tags.iter().find(|t| project.is_some() && t.project == project).map(|t| t.id);
        for name in names.iter().take(MAX_DEPTH - usize::from(parent.is_some())) {
            let name = name.trim();
            parent = Some(c.ensure_tag(if name.is_empty() { "Không tên" } else { name }, parent));
        }
        let ids = parent.map(|p| c.close(&[p])).unwrap_or_default();
        self.catalog = Some(c);
        ids
    }

    /// Rời Hộp thư đến. Cần ít nhất một tag phân loại; tag gốc Project không nói gì về nội dung nên không tính.
    pub fn mark_classified(&mut self, id: Uuid) -> Res<()> {
        let c = self.catalog();
        let d = self.documents.iter_mut().find(|d| d.id == id).ok_or("Không tìm thấy tài liệu.")?;
        if !d.tag_ids.iter().flatten().any(|t| c.tag(*t).is_some_and(|t| t.project.is_none())) {
            return Err("Gắn ít nhất một tag trước khi đánh dấu đã phân loại.".into());
        }
        d.inbox = Some(false);
        Ok(())
    }

    pub fn delete_tag(&mut self, id: u32) -> Res<()> {
        let catalog = self.catalog.as_mut().ok_or("Không tìm thấy tag.")?;
        let tag = catalog.tag(id).ok_or("Không tìm thấy tag.")?;
        if tag.project.is_some() { return Err("Không xoá được tag gốc của Project.".into()); }
        if catalog.tags.iter().any(|t| t.parent == Some(id)) { return Err("Xoá hoặc chuyển các tag con trước.".into()); }
        catalog.tags.retain(|t| t.id != id);
        for d in &mut self.documents { if let Some(t) = &mut d.tag_ids { t.retain(|x| *x != id); } }
        Ok(())
    }

    pub fn delete_correspondent(&mut self, id: u32) {
        if let Some(c) = &mut self.catalog { c.correspondents.retain(|x| x.id != id); }
        for d in &mut self.documents { if d.correspondent == Some(id) { d.correspondent = None; } }
    }

    /// Tên tag, tên nguồn và mã REQ của tài liệu: dùng cho tìm kiếm và cho AI.
    pub fn labels(&self, d: &Document) -> Vec<String> {
        let c = self.catalog();
        let mut out: Vec<String> = d.tag_ids.iter().flatten().filter_map(|t| c.tag(*t)).map(|t| t.name.clone()).collect();
        out.extend(d.correspondent.and_then(|id| c.correspondents.iter().find(|x| x.id == id)).map(|x| x.name.clone()));
        out.extend(d.requirements.iter().flatten().cloned());
        out
    }

    pub fn has_tag_named(&self, d: &Document, name: &str) -> bool {
        let c = self.catalog();
        d.tag_ids.iter().flatten().any(|t| c.tag(*t).is_some_and(|t| t.name == name))
    }

    /// Tài liệu liên kết với REQ: gắn trực tiếp hoặc là nguồn của CR đã duyệt cho REQ đó.
    pub fn documents_for(&self, project: Uuid, code: &str) -> Vec<&Document> {
        let sources: Vec<Uuid> = self.changes.iter().filter(|c| c.project == Some(project) && c.requirement == code && c.approved()).map(|c| c.source).collect();
        self.documents.iter().filter(|d| (d.project == Some(project) && d.requirements.iter().flatten().any(|r| r == code)) || sources.contains(&d.id)).collect()
    }
}
