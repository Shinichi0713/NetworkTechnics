use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TokenizerMode {
    Word,
    Char,
}

impl Default for TokenizerMode {
    fn default() -> Self { TokenizerMode::Word }
}

pub fn tokenize(text: &str, mode: TokenizerMode) -> Vec<String> {
    match mode {
        TokenizerMode::Word => text.split_whitespace().map(|s| s.to_string()).collect(),
        TokenizerMode::Char => text.chars().map(|c| c.to_string()).collect(),
    }
}

fn lcs_length(a: &[String], b: &[String]) -> usize {
    let m = a.len();
    let n = b.len();
    if m == 0 || n == 0 { return 0; }
    let mut prev = vec![0; n + 1];
    let mut curr = vec![0; n + 1];
    for i in 1..=m {
        for j in 1..=n {
            if a[i - 1] == b[j - 1] {
                curr[j] = prev[j - 1] + 1;
            } else {
                curr[j] = prev[j].max(curr[j - 1]);
            }
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[n]
}

fn count_ngrams(ngrams: &[Vec<String>]) -> HashMap<Vec<String>, usize> {
    let mut map = HashMap::new();
    for g in ngrams {
        *map.entry(g.clone()).or_insert(0) += 1;
    }
    map
}

fn ngrams(tokens: &[String], n: usize) -> Vec<Vec<String>> {
    if n == 0 || tokens.len() < n { return vec![]; }
    tokens.windows(n).map(|w| w.to_vec()).collect()
}

fn geometric_mean(values: &[f64]) -> f64 {
    if values.iter().any(|&v| v == 0.0) { return 0.0; }
    let prod: f64 = values.iter().product();
    prod.powf(1.0 / values.len() as f64)
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Metrics {
    pub id: usize,
    pub exact_match: bool,
    pub bleu1: f64,
    pub bleu2: f64,
    pub bleu4: f64,
    pub rouge1_f: f64,
    pub rouge2_f: f64,
    pub rouge_l_f: f64,
    pub rouge_l_r: f64,
    pub rouge_l_p: f64,
    pub ref_len: usize,
    pub hyp_len: usize,
    #[serde(skip)]
    pub hypothesis: String,
    #[serde(skip)]
    pub reference: String,
}

impl Metrics {
    pub fn csv_header() -> &'static str {
        "id,exact_match,bleu1,bleu2,bleu4,rouge1_f,rouge2_f,rouge_l_f,rouge_l_r,rouge_l_p,ref_len,hyp_len,hypothesis,reference"
    }
    pub fn to_csv_row(&self) -> String {
        format!(
            "{},{},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{},{},\"{}\",\"{}\"",
            self.id,
            self.exact_match as u8,
            self.bleu1, self.bleu2, self.bleu4,
            self.rouge1_f, self.rouge2_f,
            self.rouge_l_f, self.rouge_l_r, self.rouge_l_p,
            self.ref_len, self.hyp_len,
            self.hypothesis.replace("\"", "\"\""),
            self.reference.replace("\"", "\"\"")
        )
    }
}

fn compute_bleu(hyp: &[String], refs: &[Vec<String>], max_n: usize) -> Vec<f64> {
    let mut scores = vec![0.0; max_n];
    if hyp.is_empty() { return scores; }

    let ref_len = refs.iter().map(|r| r.len()).min().unwrap_or(0);
    let hyp_len = hyp.len();
    let bp = if hyp_len > ref_len {
        1.0
    } else {
        f64::exp(1.0 - ref_len as f64 / hyp_len as f64)
    };

    for n in 1..=max_n {
        if hyp.len() < n { scores[n - 1] = 0.0; continue; }
        let hyp_ngrams = count_ngrams(&ngrams(hyp, n));
        if hyp_ngrams.is_empty() { scores[n - 1] = 0.0; continue; }

        let max_correct: usize = refs.iter().map(|ref_toks| {
            let ref_ngrams = count_ngrams(&ngrams(ref_toks, n));
            hyp_ngrams.iter().map(|(g, &hc)| {
                let rc = ref_ngrams.get(g).copied().unwrap_or(0);
                hc.min(rc)
            }).sum()
        }).max().unwrap_or(0);

        let precision = max_correct as f64 / hyp_ngrams.values().sum::<usize>() as f64;
        scores[n - 1] = bp * precision;
    }
    scores
}

fn compute_rouge_n(hyp: &[String], ref_toks: &[String], n: usize) -> (f64, f64, f64) {
    let hyp_n = ngrams(hyp, n);
    let ref_n = ngrams(ref_toks, n);
    if hyp_n.is_empty() || ref_n.is_empty() { return (0.0, 0.0, 0.0); }
    let hyp_counts = count_ngrams(&hyp_n);
    let ref_counts = count_ngrams(&ref_n);
    let overlap: usize = hyp_counts.iter()
        .map(|(g, &hc)| hc.min(ref_counts.get(g).copied().unwrap_or(0)))
        .sum();
    let r = overlap as f64 / ref_n.len() as f64;
    let p = overlap as f64 / hyp_n.len() as f64;
    let f = if r + p == 0.0 { 0.0 } else { 2.0 * r * p / (r + p) };
    (r, p, f)
}

fn compute_rouge_l(hyp: &[String], ref_toks: &[String]) -> (f64, f64, f64) {
    let lcs = lcs_length(hyp, ref_toks);
    if lcs == 0 { return (0.0, 0.0, 0.0); }
    let r = lcs as f64 / ref_toks.len() as f64;
    let p = lcs as f64 / hyp.len() as f64;
    let f = if r + p == 0.0 { 0.0 } else { 2.0 * r * p / (r + p) };
    (r, p, f)
}

pub fn evaluate_sample(
    id: usize,
    hypothesis: &str,
    references: &[String],
    mode: TokenizerMode,
) -> Metrics {
    let hyp = tokenize(hypothesis, mode);
    let refs: Vec<Vec<String>> = references.iter().map(|r| tokenize(r, mode)).collect();

    let exact_match = refs.iter().any(|r| r == &hyp);
    let bleu_scores = compute_bleu(&hyp, &refs, 4);
    let bleu1 = bleu_scores[0];
    let bleu2 = geometric_mean(&bleu_scores[..2]);
    let bleu4 = geometric_mean(&bleu_scores[..4]);

    let mut best_r1 = (0.0, 0.0, 0.0);
    let mut best_r2 = (0.0, 0.0, 0.0);
    let mut best_rl = (0.0, 0.0, 0.0);

    for ref_toks in &refs {
        let r1 = compute_rouge_n(&hyp, ref_toks, 1);
        if r1.2 > best_r1.2 { best_r1 = r1; }
        let r2 = compute_rouge_n(&hyp, ref_toks, 2);
        if r2.2 > best_r2.2 { best_r2 = r2; }
        let rl = compute_rouge_l(&hyp, ref_toks);
        if rl.2 > best_rl.2 { best_rl = rl; }
    }

    Metrics {
        id,
        exact_match,
        bleu1,
        bleu2,
        bleu4,
        rouge1_f: best_r1.2,
        rouge2_f: best_r2.2,
        rouge_l_f: best_rl.2,
        rouge_l_r: best_rl.0,
        rouge_l_p: best_rl.1,
        ref_len: refs.iter().map(|r| r.len()).min().unwrap_or(0),
        hyp_len: hyp.len(),
        hypothesis: hypothesis.to_string(),
        reference: references.join(" | "),
    }
}

pub fn compute_averages(metrics: &[Metrics]) -> Metrics {
    let n = metrics.len() as f64;
    if n == 0.0 { return Metrics::default(); }
    Metrics {
        id: 0,
        exact_match: metrics.iter().filter(|m| m.exact_match).count() as f64 / n > 0.5,
        bleu1: metrics.iter().map(|m| m.bleu1).sum::<f64>() / n,
        bleu2: metrics.iter().map(|m| m.bleu2).sum::<f64>() / n,
        bleu4: metrics.iter().map(|m| m.bleu4).sum::<f64>() / n,
        rouge1_f: metrics.iter().map(|m| m.rouge1_f).sum::<f64>() / n,
        rouge2_f: metrics.iter().map(|m| m.rouge2_f).sum::<f64>() / n,
        rouge_l_f: metrics.iter().map(|m| m.rouge_l_f).sum::<f64>() / n,
        rouge_l_r: metrics.iter().map(|m| m.rouge_l_r).sum::<f64>() / n,
        rouge_l_p: metrics.iter().map(|m| m.rouge_l_p).sum::<f64>() / n,
        ref_len: (metrics.iter().map(|m| m.ref_len).sum::<usize>() as f64 / n) as usize,
        hyp_len: (metrics.iter().map(|m| m.hyp_len).sum::<usize>() as f64 / n) as usize,
        hypothesis: "".to_string(),
        reference: "".to_string(),
    }
}