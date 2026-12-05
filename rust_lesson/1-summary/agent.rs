use rand::seq::IteratorRandom;
use rand::Rng;
use crate::env::Action;

/// ε-greedy 方策（テーブルまたは線形）
pub struct Agent {
    pub epsilon: f64,
    pub action_dim: usize,
}

impl Agent {
    pub fn new(action_dim: usize, epsilon: f64) -> Self {
        Self { epsilon, action_dim }
    }

    pub fn select_action(&self, _obs: &crate::env::Observation) -> Action {
        let mut rng = rand::thread_rng();
        if rng.gen::<f64>() < self.epsilon {
            Action::all().into_iter().choose(&mut rng).unwrap()
        } else {
            // 簡易: ランダム（本来は価値ネットワークから選択）
            Action::all().into_iter().choose(&mut rng).unwrap()
        }
    }
}