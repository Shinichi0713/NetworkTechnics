use std::collections::HashMap;
use std::io::{self, Read};
use std::fmt;

/// 簡易トークナイザ（空白分割。日本語の場合は --char モード推奨）
#[derive(Clone, Copy, Debug)]
pub enum TokenizerMode {
    Word,   // 空白区切り
    Char,   // 文字（コードポイント）単位
}

pub fn tokenize(text: &str, mode: TokenizerMode) -> Vec<String> {
    match mode {
        TokenizerMode::Word => text.split_whitespace().map(|s| s.to_string()).collect(),
        TokenizerMode::Char => text.chars().map(|c| c.to_string()).collect(),
    }
}

/// n-gram を生成
pub fn ngrams(tokens: &[String], n: usize) -> Vec<Vec<String>> {
    if n == 0 || tokens.len() < n {
        return vec![];
    }
    tokens.windows(n).map(|w| w.to_vec()).collect()
}

/// n-gram の重複カウント
fn count_ngrams(ngrams: &[Vec<String>]) -> HashMap<Vec<String>, usize> {
    let mut map = HashMap::new();
    for g in ngrams {
        *map.entry(g.clone()).or_insert(0) += 1;
    }
    map
}

/// 最長共通部分列（LCS）の長さ
pub fn lcs_length<T: Eq>(a: &[T], b: &[T]) -> usize {
    let m = a.len();
    let n = b.len();
    if m == 0 || n == 0 {
        return 0;
    }
    // 1行分のDPでメモリ節約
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

/// 評価指標の結果
#[derive(Debug, Default, Clone)]
pub struct Metrics {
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
}

impl Metrics {
    pub fn csv_header() -> &'static str {
        "exact_match,bleu1,bleu2,bleu4,rouge1_f,rouge2_f,rouge_l_f,rouge_l_r,rouge_l_p,ref_len,hyp_len"
    }
}

impl fmt::Display for Metrics {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{},{}",
            self.exact_match as u8,
            self.bleu1, self.bleu2, self.bleu4,
            self.rouge1_f, self.rouge2_f,
            self.rouge_l_f, self.rouge_l_r, self.rouge_l_p,
            self.ref_len, self.hyp_len
        )
    }
}

/// 幾何平均（0が含まれる場合は0）
fn geometric_mean(values: &[f64]) -> f64 {
    if values.iter().any(|&v| v == 0.0) {
        return 0.0;
    }
    let prod: f64 = values.iter().product();
    prod.powf(1.0 / values.len() as f64)
}

/// BLEU の簡易実装（複数参照文対応、 closest reference length）
fn compute_bleu(hyp: &[String], refs: &[Vec<String>], max_n: usize) -> Vec<f64> {
    let mut scores = vec![0.0; max_n];
    if hyp.is_empty() {
        return scores;
    }

    // closest reference length（簡易版）
    let ref_len = refs.iter().map(|r| r.len()).min().unwrap_or(0);
    let hyp_len = hyp.len();
    let bp = if hyp_len > ref_len {
        1.0
    } else {
        f64::exp(1.0 - ref_len as f64 / hyp_len as f64)
    };

    for n in 1..=max_n {
        if hyp.len() < n {
            scores[n - 1] = 0.0;
            continue;
        }
        let hyp_ngrams = count_ngrams(&ngrams(hyp, n));
        if hyp_ngrams.is_empty() {
            scores[n - 1] = 0.0;
            continue;
        }

        // 複数参照文に対して、クリップされた一致数の最大を使用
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

/// ROUGE-N F値を計算
fn compute_rouge_n(hyp: &[String], ref_toks: &[String], n: usize) -> (f64, f64, f64) {
    let hyp_n = ngrams(hyp, n);
    let ref_n = ngrams(ref_toks, n);
    if hyp_n.is_empty() || ref_n.is_empty() {
        return (0.0, 0.0, 0.0);
    }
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

/// ROUGE-L を計算（リコール重視 beta=inf の場合は recall = rouge_l_r）
fn compute_rouge_l(hyp: &[String], ref_toks: &[String]) -> (f64, f64, f64) {
    let lcs = lcs_length(hyp, ref_toks);
    if lcs == 0 {
        return (0.0, 0.0, 0.0);
    }
    let r = lcs as f64 / ref_toks.len() as f64;
    let p = lcs as f64 / hyp.len() as f64;
    let f = if r + p == 0.0 { 0.0 } else { 2.0 * r * p / (r + p) };
    (r, p, f)
}

/// 1サンプル評価（複数参照文に対して最良のスコアを採用）
pub fn evaluate_sample(
    hypothesis: &str,
    references: &[String],
    mode: TokenizerMode,
) -> Metrics {
    let hyp = tokenize(hypothesis, mode);
    let refs: Vec<Vec<String>> = references.iter().map(|r| tokenize(r, mode)).collect();

    let exact_match = refs.iter().any(|r| r == &hyp);

    // BLEU（1,2,4-gram）
    let bleu_scores = compute_bleu(&hyp, &refs, 4);
    let bleu1 = bleu_scores[0];
    let bleu2 = geometric_mean(&bleu_scores[..2]);
    let bleu4 = geometric_mean(&bleu_scores[..4]);

    // ROUGE（複数参照文のうち最良のF値を採用）
    let mut best_rouge1 = (0.0, 0.0, 0.0);
    let mut best_rouge2 = (0.0, 0.0, 0.0);
    let mut best_rouge_l = (0.0, 0.0, 0.0);

    for ref_toks in &refs {
        let r1 = compute_rouge_n(&hyp, ref_toks, 1);
        if r1.2 > best_rouge1.2 { best_rouge1 = r1; }

        let r2 = compute_rouge_n(&hyp, ref_toks, 2);
        if r2.2 > best_rouge2.2 { best_rouge2 = r2; }

        let rl = compute_rouge_l(&hyp, ref_toks);
        if rl.2 > best_rouge_l.2 { best_rouge_l = rl; }
    }

    Metrics {
        exact_match,
        bleu1,
        bleu2,
        bleu4,
        rouge1_f: best_rouge1.2,
        rouge2_f: best_rouge2.2,
        rouge_l_f: best_rouge_l.2,
        rouge_l_r: best_rouge_l.0,
        rouge_l_p: best_rouge_l.1,
        ref_len: refs.iter().map(|r| r.len()).min().unwrap_or(0),
        hyp_len: hyp.len(),
    }
}

/// データセット全体の集計
pub struct EvaluationResult {
    pub metrics: Vec<Metrics>,
    pub avg: Metrics,
}

pub fn evaluate_dataset(
    hypotheses: &[String],
    references_list: &[Vec<String>],
    mode: TokenizerMode,
) -> EvaluationResult {
    assert_eq!(hypotheses.len(), references_list.len());
    let metrics: Vec<Metrics> = hypotheses.iter().zip(references_list.iter())
        .map(|(hyp, refs)| evaluate_sample(hyp, refs, mode))
        .collect();

    let n = metrics.len() as f64;
    let avg = Metrics {
        exact_match: metrics.iter().filter(|m| m.exact_match).count() as f64 / n > 0.5, // 平均としては意味なし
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
    };

    EvaluationResult { metrics, avg }
}

fn main() {
    // 使用例：コマンドライン引数または標準入力から評価
    let args: Vec<String> = std::env::args().collect();
    let char_mode = args.iter().any(|a| a == "--char");
    let mode = if char_mode { TokenizerMode::Char } else { TokenizerMode::Word };

    // デモ評価
    let hypotheses = vec![
        "The cat sat on the mat".to_string(),
        "It is sunny today".to_string(),
        "I love machine learning".to_string(),
    ];

    let references_list: Vec<Vec<String>> = vec![
        vec!["The cat sat on the mat".to_string()],
        vec!["It is sunny today".to_string(), "Today it is sunny".to_string()],
        vec!["I love deep learning".to_string()],
    ];

    println!("{}", Metrics::csv_header());
    for (hyp, refs) in hypotheses.iter().zip(references_list.iter()) {
        let m = evaluate_sample(hyp, refs, mode);
        println!("{}", m);
    }

    println!("\n=== Average ===");
    let result = evaluate_dataset(&hypotheses, &references_list, mode);
    println!("{}", Metrics::csv_header());
    println!("{}", result.avg);

    // 日本語デモ（--char 推奨）
    if char_mode {
        println!("\n=== Japanese Demo ===");
        let hyp_jp = "猫がソファの上で眠っている".to_string();
        let refs_jp = vec![
            "猫がソファの上で眠っている".to_string(),
            "猫はソファの上で眠っている".to_string(),
        ];
        let m = evaluate_sample(&hyp_jp, &refs_jp, TokenizerMode::Char);
        println!("{}", Metrics::csv_header());
        println!("{}", m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lcs() {
        let a = tokenize("ABCD", TokenizerMode::Char);
        let b = tokenize("AEBD", TokenizerMode::Char);
        assert_eq!(lcs_length(&a, &b), 3); // A, B, D

        let c = tokenize("猫がソファの上で眠っている", TokenizerMode::Char);
        let d = tokenize("猫はソファの上で眠っている", TokenizerMode::Char);
        assert_eq!(lcs_length(&c, &d), 12); // ほぼ一致
    }

    #[test]
    fn test_rouge_l() {
        let hyp = tokenize("猫がソファの上で眠っている", TokenizerMode::Char);
        let refs = tokenize("猫はソファの上で眠っている", TokenizerMode::Char);
        let (r, p, f) = compute_rouge_l(&hyp, &refs);
        assert!(f > 0.9); // ほぼ一致
    }

    #[test]
    fn test_bleu_perfect() {
        let hyp = tokenize("The cat sat", TokenizerMode::Word);
        let refs = vec![tokenize("The cat sat", TokenizerMode::Word)];
        let scores = compute_bleu(&hyp, &refs, 4);
        assert!(scores[0] > 0.99);
    }

    #[test]
    fn test_exact_match() {
        let m = evaluate_sample("hello", &["hello".to_string()], TokenizerMode::Word);
        assert!(m.exact_match);
        assert!(m.bleu1 > 0.99);
    }
}