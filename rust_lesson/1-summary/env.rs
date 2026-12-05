use serde::{Deserialize, Serialize};
use std::fmt;

/// 行動: 上下左右 + 待機
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Action {
    Up, Down, Left, Right, Stay,
}

impl Action {
    pub fn all() -> Vec<Action> {
        vec![Action::Up, Action::Down, Action::Left, Action::Right, Action::Stay]
    }
    pub fn index(&self) -> usize {
        match self {
            Action::Up => 0,
            Action::Down => 1,
            Action::Left => 2,
            Action::Right => 3,
            Action::Stay => 4,
        }
    }
}

/// 観測: エージェント周囲の部分観測 + 正規化座標
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Observation {
    pub values: Vec<f64>, // 平坦化された観測ベクトル
}

/// 環境の1ステップ結果
#[derive(Clone, Debug)]
pub struct Step {
    pub obs: Observation,
    pub reward: f64,
    pub done: bool,
    pub info: String,
}

/// 2D グリッド世界
/// 0: 空間, 1: 障害物, 2: 目標, 3: トラップ
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GridWorld {
    pub width: usize,
    pub height: usize,
    pub grid: Vec<Vec<u8>>,
    pub agent_pos: (usize, usize),
    pub goal_pos: (usize, usize),
    pub view_radius: usize, // 部分観測の半径
    pub max_steps: usize,
    pub step_count: usize,
}

impl GridWorld {
    pub fn new(width: usize, height: usize) -> Self {
        let mut grid = vec![vec![0u8; width]; height];
        // 障害物をランダム配置（後で再現性のあるシードで初期化）
        // デフォルト: 中央付近に目標
        let goal_pos = (width - 2, height - 2);
        grid[goal_pos.1][goal_pos.0] = 2;
        Self {
            width,
            height,
            grid,
            agent_pos: (1, 1),
            goal_pos,
            view_radius: 2,
            max_steps: 100,
            step_count: 0,
        }
    }

    pub fn with_obstacles(mut self, obstacles: &[(usize, usize)]) -> Self {
        for &(x, y) in obstacles {
            if self.grid[y][x] == 0 {
                self.grid[y][x] = 1;
            }
        }
        self
    }

    pub fn reset(&mut self) -> Step {
        self.agent_pos = (1, 1);
        self.step_count = 0;
        self.observe()
    }

    pub fn step(&mut self, action: Action) -> Step {
        if self.step_count >= self.max_steps {
            return self.observe_with(0.0, true, "max_steps");
        }
        self.step_count += 1;

        let (x, y) = self.agent_pos;
        let (nx, ny) = match action {
            Action::Up => (x, y.saturating_sub(1)),
            Action::Down => (x, (y + 1).min(self.height - 1)),
            Action::Left => (x.saturating_sub(1), y),
            Action::Right => ((x + 1).min(self.width - 1), y),
            Action::Stay => (x, y),
        };

        // 障害物チェック
        let (fx, fy) = if self.grid[ny][nx] == 1 {
            (x, y) // 衝突したら元の位置
        } else {
            (nx, ny)
        };

        self.agent_pos = (fx, fy);
        let cell = self.grid[fy][fx];
        let reward = match cell {
            2 => 10.0,  // 目標
            3 => -5.0,  // トラップ
            _ => -0.1,  // 通常ステップペナルティ
        };
        let done = cell == 2 || cell == 3 || self.step_count >= self.max_steps;

        self.observe_with(reward, done, "")
    }

    fn observe(&self) -> Step {
        self.observe_with(0.0, false, "")
    }

    fn observe_with(&self, reward: f64, done: bool, info: &str) -> Step {
        let mut values = vec![];

        // 1. エージェントの正規化座標
        values.push(self.agent_pos.0 as f64 / self.width as f64);
        values.push(self.agent_pos.1 as f64 / self.height as f64);

        // 2. 周囲の部分観測（view_radius）
        for dy in -(self.view_radius as isize)..=self.view_radius as isize {
            for dx in -(self.view_radius as isize)..=self.view_radius as isize {
                let gy = (self.agent_pos.1 as isize + dy).clamp(0, self.height as isize - 1) as usize;
                let gx = (self.agent_pos.0 as isize + dx).clamp(0, self.width as isize - 1) as usize;
                let cell = self.grid[gy][gx];
                // one-hot-like: 空間, 障害物, 目標, トラップ
                values.push(if cell == 0 { 1.0 } else { 0.0 });
                values.push(if cell == 1 { 1.0 } else { 0.0 });
                values.push(if cell == 2 { 1.0 } else { 0.0 });
                values.push(if cell == 3 { 1.0 } else { 0.0 });
            }
        }

        Step {
            obs: Observation { values },
            reward,
            done,
            info: info.to_string(),
        }
    }

    pub fn state_vector(&self) -> Vec<f64> {
        // ワールドモデル用の「完全状態」（学習時に使う低次元表現）
        vec![
            self.agent_pos.0 as f64 / self.width as f64,
            self.agent_pos.1 as f64 / self.height as f64,
            self.goal_pos.0 as f64 / self.width as f64,
            self.goal_pos.1 as f64 / self.height as f64,
            self.step_count as f64 / self.max_steps as f64,
        ]
    }
}

impl fmt::Display for GridWorld {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for y in 0..self.height {
            for x in 0..self.width {
                let c = if (x, y) == self.agent_pos {
                    'A'
                } else {
                    match self.grid[y][x] {
                        0 => '.',
                        1 => '#',
                        2 => 'G',
                        3 => 'T',
                        _ => '?',
                    }
                };
                write!(f, "{} ", c)?;
            }
            writeln!(f)?;
        }
        Ok(())
    }
}