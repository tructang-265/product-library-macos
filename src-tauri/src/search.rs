//! Tìm toàn văn bằng Tantivy (thư viện Paperless-ngx dùng): khớp đủ mọi từ, không theo thứ tự, không phân biệt dấu.
//! Từ cuối khớp theo tiền tố, lấy từ từ điển thuật ngữ (FST) của chỉ mục; cũng là nguồn gợi ý từ khi đang gõ.
use crate::model::{fold, Document, Library};
use serde::Serialize;
use std::collections::BTreeSet;
use std::hash::{Hash, Hasher};
use tantivy::collector::{Count, TopDocs};
use tantivy::query::{BooleanQuery, BoostQuery, Occur, Query, TermQuery};
use tantivy::schema::{Field, IndexRecordOption, Schema, Value, STORED, STRING, TEXT};
use tantivy::{doc, Index, IndexReader, TantivyDocument, Term};

pub struct Search { reader: IndexReader, id: Field, title: Field, body: Field, pub stamp: u64 }

#[derive(Serialize, Debug)]
pub struct Hits { pub ids: Vec<String>, pub words: Vec<Word> }

#[derive(Serialize, Debug)]
pub struct Word { pub text: String, pub count: usize }

/// Số thuật ngữ tối đa khi mở rộng tiền tố, và số gợi ý từ trả về.
const PREFIX_TERMS: usize = 50;
const WORDS: usize = 5;

/// Dấu vân tay của dữ liệu cần tìm; đổi thì dựng lại chỉ mục.
pub fn stamp(l: &Library) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(&(&l.documents, &l.catalog)).unwrap_or_default().hash(&mut h);
    h.finish()
}

fn words(text: &str) -> Vec<String> {
    fold(text).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}

fn body(l: &Library, d: &Document) -> String {
    let mut parts = vec![d.notes.clone(), d.kind.label().to_string(), d.indexed_text.clone(), d.id.to_string()];
    parts.extend([&d.sender, &d.speaker, &d.summary].into_iter().flatten().cloned());
    parts.extend(l.labels(d));
    parts.join("\n")
}

impl Search {
    /// shortcut: chỉ mục nằm trong RAM, dựng lại cả bộ khi dữ liệu đổi; đủ nhanh với vài nghìn tài liệu, nhiều hơn thì ghi chỉ mục ra đĩa và cập nhật từng tài liệu.
    pub fn build(l: &Library) -> tantivy::Result<Search> {
        let mut schema = Schema::builder();
        let id = schema.add_text_field("id", STRING | STORED);
        let title = schema.add_text_field("title", TEXT);
        let body_field = schema.add_text_field("body", TEXT);
        let index = Index::create_in_ram(schema.build());
        let mut writer = index.writer_with_num_threads(1, 15_000_000)?;
        for d in &l.documents {
            // Gấp dấu trước khi đưa vào tokenizer, cùng quy tắc với `fold` (cả đ → d).
            writer.add_document(doc!(id => d.id.to_string(), title => fold(&d.title), body_field => fold(&body(l, d))))?;
        }
        writer.commit()?;
        Ok(Search { reader: index.reader()?, id, title, body: body_field, stamp: stamp(l) })
    }

    fn term(&self, word: &str) -> Box<dyn Query> {
        let q = |f| Box::new(TermQuery::new(Term::from_field_text(f, word), IndexRecordOption::WithFreqs)) as Box<dyn Query>;
        Box::new(BooleanQuery::new(vec![(Occur::Should, Box::new(BoostQuery::new(q(self.title), 2.0)) as Box<dyn Query>), (Occur::Should, q(self.body))]))
    }

    /// Các thuật ngữ trong chỉ mục bắt đầu bằng `prefix`, theo thứ tự từ điển.
    fn expand(&self, prefix: &str) -> tantivy::Result<Vec<String>> {
        let mut out = BTreeSet::new();
        for segment in self.reader.searcher().segment_readers() {
            for field in [self.title, self.body] {
                let inverted = segment.inverted_index(field)?;
                let mut stream = inverted.terms().range().ge(prefix.as_bytes()).into_stream()?;
                while stream.advance() && stream.key().starts_with(prefix.as_bytes()) {
                    out.insert(String::from_utf8_lossy(stream.key()).into_owned());
                }
            }
        }
        Ok(out.into_iter().take(PREFIX_TERMS).collect())
    }

    pub fn find(&self, query: &str) -> tantivy::Result<Hits> {
        let mut tokens = words(query);
        let Some(last) = tokens.pop() else { return Ok(Hits { ids: vec![], words: vec![] }) };
        let candidates = self.expand(&last)?;
        let searcher = self.reader.searcher();
        let with = |extra: Box<dyn Query>| {
            let mut clauses: Vec<(Occur, Box<dyn Query>)> = tokens.iter().map(|w| (Occur::Must, self.term(w))).collect();
            clauses.push((Occur::Must, extra));
            BooleanQuery::new(clauses)
        };
        let any = with(Box::new(BooleanQuery::new(candidates.iter().map(|c| (Occur::Should, self.term(c))).collect())));
        let ids = searcher.search(&any, &TopDocs::with_limit(10_000).order_by_score())?.into_iter()
            .filter_map(|(_, addr)| searcher.doc::<TantivyDocument>(addr).ok()?.get_first(self.id)?.as_str().map(String::from))
            .collect();
        let mut suggestions = vec![];
        for c in &candidates {
            let count = searcher.search(&with(self.term(c)), &Count)?;
            if count > 0 { suggestions.push(Word { text: [tokens.join(" "), c.clone()].join(" ").trim().to_string(), count }); }
        }
        suggestions.sort_by(|a, b| b.count.cmp(&a.count).then(a.text.len().cmp(&b.text.len())));
        suggestions.truncate(WORDS);
        Ok(Hits { ids, words: suggestions })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Kind;

    #[test]
    fn tim_du_moi_tu_khong_dau_va_goi_y_tu_cuoi() {
        let mut l = Library::default();
        for (title, text) in [("MoM với NAPAS về hoàn tiền", "Hạn hoàn tiền 14 ngày"), ("Email reject test", "đối soát napas"), ("Cashloan", "hoàn tất hồ sơ")] {
            let mut d = Document::new(title, Kind::Reference, "");
            d.indexed_text = text.into();
            l.documents.push(d);
        }
        let s = Search::build(&l).unwrap();
        let title = |h: &Hits| h.ids.iter().map(|id| l.documents.iter().find(|d| d.id.to_string() == *id).unwrap().title.clone()).collect::<Vec<_>>();
        let h = s.find("napas hoan ti").unwrap();
        assert_eq!(title(&h), ["MoM với NAPAS về hoàn tiền"]);
        assert_eq!(h.words.first().map(|w| w.text.as_str()), Some("napas hoan tien"));
        // Không theo thứ tự, gõ dấu hay không đều được, đ → d.
        assert_eq!(title(&s.find("Tiền HOÀN").unwrap()), ["MoM với NAPAS về hoàn tiền"]);
        assert_eq!(title(&s.find("doi soat").unwrap()), ["Email reject test"]);
        // Tiền tố "hoan t" phủ cả "tien" và "tat".
        assert_eq!(s.find("hoan t").unwrap().ids.len(), 2);
        assert!(s.find("napas zzz").unwrap().ids.is_empty());
        assert!(s.find("  ").unwrap().ids.is_empty());
    }
}
