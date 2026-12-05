use crate::env::{Action, Observation};

/// 1ステップの遷移
#[derive(Clone, Debug)]
pub struct Transition {
    pub state: Vec<f64>,      // エンコード済み状態
    pub action: usize,         // 行動インデックス
    pub reward: f64,
    pub next_state: Vec<f64>,
    pub done: bool,
    pub obs: Observation,     // 生観測（再構成用）
}

#[derive(Clone, Debug)]
pub struct ReplayBuffer {
    pub buffer: Vec<Transition>,
    pub capacity: usize,
}

impl ReplayBuffer {
    pub fn new(capacity: usize) -> Self {
        Self {
            buffer: Vec::with_capacity(capacity),
            capacity,
        }
    }

    pub fn push(&mut self, t: Transition) {
        if self.buffer.len() >= self.capacity {
            self.buffer.remove(0);
        }
        self.buffer.push(t);
    }

    pub fn len(&self) -> usize {
        self.buffer.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty()
    }

    pub fn sample(&self, batch_size: usize, seed: Option<u64>) -> Vec<&Transition> {
        use rand::seq::IteratorRandom;
        let mut rng = match seed {
            Some(s) => rand::rngs::StdRng::seed_from_u64(s),
            None => rand::rngs::StdRng::from_entropy(),
        };
        self.buffer.iter().choose_multiple(&mut rng, batch_size)
    }
}

use rand::SeedableRng;
use rand::RngCore;