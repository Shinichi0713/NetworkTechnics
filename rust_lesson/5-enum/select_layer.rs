use std::cmp;

/// 均等レイヤスキップパターンを生成（論文式(2)）
/// L: 総レイヤ数, c: 実行するレイヤ数
/// 返り値: 長さLのVec。1=実行, 0=スキップ。1層目は常に実行。
pub fn uniform_pattern(L: usize, c: usize) -> Vec<u8> {
    assert!(c >= 1 && c <= L, "c must be in [1, L]");
    let mut pattern = vec![0u8; L];
    let mut executed = 0;
    for l in 0..L {
        if l == 0 {
            pattern[l] = 1;
            executed = 1;
        } else {
            // sum <= l * c / L なら実行
            let threshold = (l as f64) * (c as f64) / (L as f64);
            if (executed as f64) <= threshold + 1e-9 {
                pattern[l] = 1;
                executed += 1;
            }
        }
    }
    assert_eq!(executed, c, "Pattern should execute exactly c layers");
    pattern
}

/// 最大公約数
fn gcd(a: usize, b: usize) -> usize {
    if b == 0 { a } else { gcd(b, a % b) }
}

fn gcd_vec(values: &[usize]) -> usize {
    values.iter().copied().reduce(|a, b| gcd(a, b)).unwrap_or(1)
}

/// 多選択ナップサックオラクル（各系列にちょうど1モデル選択）
/// R: n x k 行列（n=系列数, k=コスト種類数）
/// costs: 長さkのコスト配列
/// betas: 調査する平均コスト列
/// 返り値: 各betaに対する選択インデックス列（長さn）
pub fn solve_oracle(
    R: &[Vec<f64>],
    costs: &[usize],
    betas: &[f64],
) -> Vec<Vec<usize>> {
    let n = R.len();
    let k = costs.len();
    assert!(n > 0 && k > 0);
    assert!(R.iter().all(|row| row.len() == k));

    let g = gcd_vec(costs);
    let u: Vec<usize> = costs.iter().map(|&c| c / g).collect();
    let u_max = *u.iter().max().unwrap();
    let Wmax = n * u_max;

    // DP: prev[w] = コストw以下での最大合計ROUGE-L
    let mut prev: Vec<f64> = vec![0.0; Wmax + 1];
    // choices[i][w] = 系列iでコストw時に選んだモデルインデックス
    let mut choices: Vec<Vec<usize>> = vec![vec![0; Wmax + 1]; n];

    for i in 0..n {
        let mut new_dp: Vec<f64> = vec![f64::NEG_INFINITY; Wmax + 1];
        let mut ch: Vec<usize> = vec![0; Wmax + 1];

        for j in 0..k {
            let uj = u[j];
            for w in uj..=Wmax {
                let cand = prev[w - uj] + R[i][j];
                if cand > new_dp[w] {
                    new_dp[w] = cand;
                    ch[w] = j;
                }
            }
        }
        prev = new_dp;
        choices[i] = ch;
    }

    let mut results = Vec::new();
    for &beta in betas {
        let W = cmp::min(
            (beta * n as f64 / g as f64).floor() as usize,
            Wmax,
        );
        if prev[W].is_infinite() && prev[W].is_sign_negative() {
            results.push(vec![]);
            continue;
        }

        let mut a = vec![0usize; n];
        let mut w = W;
        for i in (0..n).rev() {
            let j = choices[i][w];
            a[i] = j;
            w = w.saturating_sub(u[j]);
        }
        results.push(a);
    }
    results
}

/// Greedy Oracle: 各系列で予算beta以下のモデルのうち最良を選択
pub fn greedy_oracle(R: &[Vec<f64>], costs: &[usize], beta: usize) -> Vec<usize> {
    let n = R.len();
    let k = costs.len();
    let mut sel = vec![0usize; n];

    for i in 0..n {
        let mut best_r = -1.0;
        let mut best_j = 0;
        for j in 0..k {
            if costs[j] <= beta && R[i][j] > best_r {
                best_r = R[i][j];
                best_j = j;
            }
        }
        sel[i] = best_j;
    }
    sel
}

/// 選択結果から統計量を計算
pub fn analyze_selection(
    R: &[Vec<f64>],
    costs: &[usize],
    selection: &[usize],
) -> (f64, f64) {
    let n = R.len();
    let total_cost: usize = selection.iter().map(|&j| costs[j]).sum();
    let total_score: f64 = (0..n).map(|i| R[i][selection[i]]).sum();
    let avg_cost = total_cost as f64 / n as f64;
    let avg_score = total_score / n as f64;
    (avg_cost, avg_score)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_uniform_pattern() {
        let p = uniform_pattern(24, 4);
        let executed: usize = p.iter().map(|&x| x as usize).sum();
        assert_eq!(executed, 4);
        assert_eq!(p[0], 1); // 1層目は常に実行

        let p12 = uniform_pattern(24, 12);
        assert_eq!(p12.iter().map(|&x| x as usize).sum::<usize>(), 12);

        let p24 = uniform_pattern(24, 24);
        assert!(p24.iter().all(|&x| x == 1));
    }

    #[test]
    fn test_oracle_basic() {
        // 3系列 x 2モデル (c=4, c=8)
        let R = vec![
            vec![0.5, 0.9],
            vec![0.6, 0.8],
            vec![0.7, 0.85],
        ];
        let costs = vec![4, 8];
        let betas = vec![4.0, 6.0, 8.0];

        let results = solve_oracle(&R, &costs, &betas);
        assert_eq!(results.len(), 3);

        // beta=4.0 -> 全員c=4を選択（予算制約）
        assert!(results[0].iter().all(|&j| j == 0));

        // beta=8.0 -> 全員c=8を選択可能
        assert!(results[2].iter().all(|&j| j == 1));
    }

    #[test]
    fn test_greedy_oracle() {
        let R = vec![
            vec![0.5, 0.9, 0.95],
            vec![0.6, 0.85, 0.88],
        ];
        let costs = vec![4, 8, 12];

        let sel = greedy_oracle(&R, &costs, 8);
        assert_eq!(sel, vec![1, 1]); // c=8が最良
    }
}

fn main() {
    // 例: 24層モデルから c=4, 8, 12 を選択
    let L = 24;
    let costs = vec![4, 8, 12, 24];

    println!("=== Uniform Skip Patterns ===");
    for &c in &costs {
        let pattern = uniform_pattern(L, c);
        let executed_layers: Vec<usize> = pattern
            .iter()
            .enumerate()
            .filter(|(_, &v)| v == 1)
            .map(|(i, _)| i + 1)
            .collect();
        println!("c={:2}: {:?} ({} layers)", c, executed_layers, c);
    }

    // ダミーのROUGE-L行列 (10系列 x 4モデル)
    let R: Vec<Vec<f64>> = vec![
        vec![0.45, 0.72, 0.88, 0.95],
        vec![0.50, 0.75, 0.85, 0.92],
        vec![0.42, 0.70, 0.86, 0.94],
        vec![0.48, 0.73, 0.87, 0.93],
        vec![0.55, 0.78, 0.89, 0.96],
        vec![0.40, 0.68, 0.84, 0.91],
        vec![0.52, 0.74, 0.86, 0.93],
        vec![0.47, 0.71, 0.85, 0.92],
        vec![0.53, 0.76, 0.88, 0.95],
        vec![0.44, 0.69, 0.83, 0.90],
    ];

    println!("\n=== Static Model Average ROUGE-L ===");
    for (j, &c) in costs.iter().enumerate() {
        let mean_r: f64 = R.iter().map(|row| row[j]).sum::<f64>() / R.len() as f64;
        println!("c={:2}: {:.3}", c, mean_r);
    }

    println!("\n=== Oracle Analysis ===");
    let betas: Vec<f64> = (4..=24).map(|x| x as f64).step_by(2).collect();
    let oracle_results = solve_oracle(&R, &costs, &betas);

    for (bi, &beta) in betas.iter().enumerate() {
        let selection = &oracle_results[bi];
        let (avg_cost, avg_score) = analyze_selection(&R, &costs, selection);

        // 各モデルの選択比率
        let mut counts = vec![0usize; costs.len()];
        for &j in selection.iter() {
            counts[j] += 1;
        }

        println!(
            "β={:4.1}: avg_cost={:.1}, avg_ROUGE-L={:.3}, selection={:?}",
            beta, avg_cost, avg_score,
            counts.iter().enumerate().map(|(j, &c)| format!("c={}:{}%", costs[j], c * 100 / R.len())).collect::<Vec<_>>()
        );
    }

    println!("\n=== Greedy Oracle (β=8) ===");
    let greedy_sel = greedy_oracle(&R, &costs, 8);
    let (g_cost, g_score) = analyze_selection(&R, &costs, &greedy_sel);
    println!("avg_cost={:.1}, avg_ROUGE-L={:.3}", g_cost, g_score);
}