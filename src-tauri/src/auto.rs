//! Thuật toán Auto như Paperless-ngx: học từ tài liệu đã phân loại (không ở Hộp thư đến) để gán tag, nguồn, loại
//! có luật Auto. Khác Paperless: hồi quy logistic một-nhãn-một-mô-hình thay cho MLP của scikit-learn,
//! học lại khi dữ liệu học đổi thay cho mỗi giờ.
use crate::catalog::{Algorithm, Catalog};
use crate::model::{Document, Kind, Library};
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::Mutex;

/// Một nhãn cần ít nhất ngần này tài liệu mang nó mới được học.
pub const MIN_EXAMPLES: usize = 3;
const EPOCHS: usize = 40;
const RATE: f32 = 0.5;
const L2: f32 = 1e-4;
/// Chỉ đọc phần đầu tài liệu dài, đủ để nhận chủ đề.
const TEXT_LIMIT: usize = 8_000;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Label { Tag(u32), Correspondent(u32), Kind(Kind) }

pub struct Model { vocab: HashMap<String, usize>, weights: Vec<(Label, Vec<f32>, f32)> }

/// Từ đơn và cụm hai từ, chữ thường, như CountVectorizer(ngram_range=(1, 2)) của Paperless.
fn features(d: &Document) -> BTreeSet<String> {
    let text: String = format!("{}\n{}\n{}", d.title, d.notes, d.indexed_text).chars().take(TEXT_LIMIT).collect::<String>().to_lowercase();
    let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() >= 2).collect();
    let mut out: BTreeSet<String> = words.iter().map(|w| w.to_string()).collect();
    out.extend(words.windows(2).map(|p| format!("{} {}", p[0], p[1])));
    out
}

fn vector(vocab: &HashMap<String, usize>, d: &Document) -> Vec<usize> {
    features(d).iter().filter_map(|f| vocab.get(f).copied()).collect()
}

fn score(w: &[f32], b: f32, x: &[usize]) -> f32 {
    let norm = (x.len().max(1) as f32).sqrt();
    let z = b + x.iter().map(|i| w[*i]).sum::<f32>() / norm;
    1.0 / (1.0 + (-z).exp())
}

/// Nhãn có luật Auto và tài liệu học (đã rời Hộp thư đến) mang nhãn đó.
fn labels(c: &Catalog, d: &Document) -> Vec<Label> {
    let mut out: Vec<Label> = d.tag_ids.iter().flatten().filter(|t| c.tag(**t).is_some_and(|t| t.rule.algorithm == Algorithm::Auto)).map(|t| Label::Tag(*t)).collect();
    out.extend(d.correspondent.filter(|id| c.correspondents.iter().any(|x| x.id == *id && x.rule.algorithm == Algorithm::Auto)).map(Label::Correspondent));
    if c.kinds.iter().any(|k| k.kind == d.kind && k.rule.algorithm == Algorithm::Auto) { out.push(Label::Kind(d.kind)); }
    out
}

fn training(l: &Library) -> Vec<&Document> { l.documents.iter().filter(|d| d.inbox != Some(true)).collect() }

/// Dấu vân tay của dữ liệu học: đổi khi tài liệu học, nhãn của chúng hoặc tập nhãn Auto đổi.
fn fingerprint(l: &Library) -> u64 {
    let mut h = DefaultHasher::new();
    let c = l.catalog();
    for d in training(l) { (d.id, &d.title, &d.notes, d.indexed_text.len(), labels(&c, d)).hash(&mut h); }
    c.tags.iter().filter(|t| t.rule.algorithm == Algorithm::Auto).for_each(|t| t.id.hash(&mut h));
    c.correspondents.iter().filter(|x| x.rule.algorithm == Algorithm::Auto).for_each(|x| x.id.hash(&mut h));
    c.kinds.iter().filter(|k| k.rule.algorithm == Algorithm::Auto).for_each(|k| k.kind.hash(&mut h));
    h.finish()
}

pub fn train(l: &Library) -> Model {
    let docs = training(l);
    // Bỏ đặc trưng chỉ xuất hiện ở một tài liệu: không khái quát được. Paperless dùng min_df=0.01.
    let mut df: HashMap<String, usize> = HashMap::new();
    let feats: Vec<BTreeSet<String>> = docs.iter().map(|d| features(d)).collect();
    for f in &feats { for x in f { *df.entry(x.clone()).or_default() += 1; } }
    let min_df = 2usize.max((docs.len() as f32 * 0.01).ceil() as usize);
    let mut vocab: HashMap<String, usize> = HashMap::new();
    for (f, n) in df { if n >= min_df { let i = vocab.len(); vocab.insert(f, i); } }
    let xs: Vec<Vec<usize>> = feats.iter().map(|f| f.iter().filter_map(|x| vocab.get(x).copied()).collect()).collect();
    let c = l.catalog();
    let ys: Vec<Vec<Label>> = docs.iter().map(|d| labels(&c, d)).collect();
    let mut wanted: Vec<Label> = ys.iter().flatten().copied().collect::<std::collections::HashSet<_>>().into_iter().collect();
    wanted.retain(|lb| { let n = ys.iter().filter(|y| y.contains(lb)).count(); n >= MIN_EXAMPLES && n < docs.len() });
    let weights = wanted.into_iter().map(|lb| {
        let (mut w, mut b) = (vec![0f32; vocab.len()], 0f32);
        for _ in 0..EPOCHS {
            for (x, y) in xs.iter().zip(&ys) {
                let g = score(&w, b, x) - if y.contains(&lb) { 1.0 } else { 0.0 };
                let norm = (x.len().max(1) as f32).sqrt();
                for i in x { w[*i] -= RATE * (g / norm + L2 * w[*i]); }
                b -= RATE * g;
            }
        }
        (lb, w, b)
    }).collect();
    Model { vocab, weights }
}

impl Model {
    /// Nhãn có xác suất ≥ 0,5, xếp giảm dần.
    pub fn predict(&self, d: &Document) -> Vec<(Label, f32)> {
        let x = vector(&self.vocab, d);
        let mut out: Vec<(Label, f32)> = self.weights.iter().map(|(lb, w, b)| (*lb, score(w, *b, &x))).filter(|(_, p)| *p >= 0.5).collect();
        out.sort_by(|a, b| b.1.total_cmp(&a.1));
        out
    }
}

// shortcut: mô hình giữ trong bộ nhớ, học lại ngay trong lượt gán khi dữ liệu học đổi; vài trăm tài liệu học mất dưới một giây.
// Chuyển sang học ở luồng nền nếu thư viện lên hàng nghìn tài liệu.
static CACHE: Mutex<Option<(u64, std::sync::Arc<Model>)>> = Mutex::new(None);

pub fn model(l: &Library) -> std::sync::Arc<Model> {
    let key = fingerprint(l);
    let mut cache = CACHE.lock().unwrap();
    if let Some((k, m)) = cache.as_ref() { if *k == key { return m.clone(); } }
    let m = std::sync::Arc::new(train(l));
    *cache = Some((key, m.clone()));
    m
}
