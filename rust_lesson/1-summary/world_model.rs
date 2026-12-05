use nalgebra::{DMatrix, DVector};
use rand::Rng;
use crate::replay_buffer::ReplayBuffer;

/// 簡易線形ワールドモデル
/// 状態 + 行動 → 次状態, 報酬, 終了フラグ, 観測再構成
pub struct WorldModel {
    pub state_dim: usize,
    pub action_dim: usize,
    pub obs_dim: usize,

    // Dynamics: s_{t+1} = W_dyn * [s_t; a_t] + b_dyn
    pub w_dyn: DMatrix<f64>,
    pub b_dyn: DVector<f64>,

    // Reward: r_t = W_r * [s_t; a_t] + b_r
    pub w_r: DMatrix<f64>,
    pub b_r: DVector<f64>,

    // Done: logit = W_d * [s_t; a_t] + b_d → sigmoid
    pub w_d: DMatrix<f64>,
    pub b_d: DVector<f64>,

    // Decoder: obs_t = W_dec * s_t + b_dec
    pub w_dec: DMatrix<f64>,
    pub b_dec: DVector<f64>,

    pub lr: f64,
}

impl WorldModel {
    pub fn new(state_dim: usize, action_dim: usize, obs_dim: usize, lr: f64) -> Self {
        let mut rng = rand::thread_rng();
        let init = |rows: usize, cols: usize| {
            let scale = (1.0 / cols as f64).sqrt();
            let mut m = DMatrix::zeros(rows, cols);
            for i in 0..rows {
                for j in 0..cols {
                    m[(i, j)] = rng.gen_range(-scale..scale);
                }
            }
            m
        };

        Self {
            state_dim,
            action_dim,
            obs_dim,
            w_dyn: init(state_dim, state_dim + action_dim),
            b_dyn: DVector::zeros(state_dim),
            w_r: init(1, state_dim + action_dim),
            b_r: DVector::zeros(1),
            w_d: init(1, state_dim + action_dim),
            b_d: DVector::zeros(1),
            w_dec: init(obs_dim, state_dim),
            b_dec: DVector::zeros(obs_dim),
            lr,
        }
    }

    /// 行動を one-hot 化して状態と結合
    fn concat_state_action(state: &DVector<f64>, action: usize, action_dim: usize) -> DVector<f64> {
        let mut sa = DVector::zeros(state.len() + action_dim);
        sa.rows_mut(0, state.len()).copy_from(state);
        if action < action_dim {
            sa[state.len() + action] = 1.0;
        }
        sa
    }

    /// 次状態を予測
    pub fn predict_next_state(&self, state: &DVector<f64>, action: usize) -> DVector<f64> {
        let sa = Self::concat_state_action(state, action, self.action_dim);
        &self.w_dyn * sa + &self.b_dyn
    }

    /// 報酬を予測
    pub fn predict_reward(&self, state: &DVector<f64>, action: usize) -> f64 {
        let sa = Self::concat_state_action(state, action, self.action_dim);
        ((&self.w_r * sa + &self.b_r)[0]).clamp(-10.0, 10.0)
    }

    /// 終了フラグを予測
    pub fn predict_done(&self, state: &DVector<f64>, action: usize) -> f64 {
        let sa = Self::concat_state_action(state, action, self.action_dim);
        let logit = ((&self.w_d * sa + &self.b_d)[0]).clamp(-10.0, 10.0);
        1.0 / (1.0 + (-logit).exp()) // sigmoid
    }

    /// 観測を再構成（デコーダ）
    pub fn decode_obs(&self, state: &DVector<f64>) -> DVector<f64> {
        &self.w_dec * state + &self.b_dec
    }

    /// 1エポック分の勾配降下（ミニバッチ）
    pub fn train(&mut self, buffer: &ReplayBuffer, batch_size: usize) {
        if buffer.len() < batch_size {
            return;
        }
        let batch = buffer.sample(batch_size, None);
        let n = batch.len() as f64;

        let mut dw_dyn = DMatrix::zeros(self.w_dyn.nrows(), self.w_dyn.ncols());
        let mut db_dyn = DVector::zeros(self.b_dyn.len());
        let mut dw_r = DMatrix::zeros(self.w_r.nrows(), self.w_r.ncols());
        let mut db_r = DVector::zeros(self.b_r.len());
        let mut dw_d = DMatrix::zeros(self.w_d.nrows(), self.w_d.ncols());
        let mut db_d = DVector::zeros(self.b_d.len());
        let mut dw_dec = DMatrix::zeros(self.w_dec.nrows(), self.w_dec.ncols());
        let mut db_dec = DVector::zeros(self.b_dec.len());

        for t in batch {
            let s = DVector::from_vec(t.state.clone());
            let s_next = DVector::from_vec(t.next_state.clone());
            let a = t.action;
            let r = t.reward;
            let done = if t.done { 1.0 } else { 0.0 };
            let obs = DVector::from_vec(t.obs.values.clone());

            let sa = Self::concat_state_action(&s, a, self.action_dim);

            // --- Dynamics loss ---
            let s_pred = &self.w_dyn * &sa + &self.b_dyn;
            let err_dyn = &s_pred - &s_next;
            dw_dyn += &err_dyn * sa.transpose();
            db_dyn += &err_dyn;

            // --- Reward loss ---
            let r_pred = ((&self.w_r * &sa + &self.b_r)[0]).clamp(-10.0, 10.0);
            let err_r = r_pred - r;
            dw_r += err_r * sa.transpose();
            db_r[0] += err_r;

            // --- Done loss (BCE) ---
            let d_logit = ((&self.w_d * &sa + &self.b_d)[0]).clamp(-10.0, 10.0);
            let d_pred = 1.0 / (1.0 + (-d_logit).exp());
            let err_d = d_pred - done;
            let grad_d = err_d * d_pred * (1.0 - d_pred); // sigmoid grad
            dw_d += grad_d * sa.transpose();
            db_d[0] += grad_d;

            // --- Decoder loss ---
            let obs_pred = &self.w_dec * &s + &self.b_dec;
            let err_dec = &obs_pred - &obs;
            dw_dec += &err_dec * s.transpose();
            db_dec += &err_dec;
        }

        let scale = self.lr / n;
        self.w_dyn -= &dw_dyn * scale;
        self.b_dyn -= &db_dyn * scale;
        self.w_r -= &dw_r * scale;
        self.b_r -= &db_r * scale;
        self.w_d -= &dw_d * scale;
        self.b_d -= &db_d * scale;
        self.w_dec -= &dw_dec * scale;
        self.b_dec -= &db_dec * scale;
    }

    /// 想像上のロールアウト: 初期状態から行動列を実行して未来をシミュレート
    pub fn imagine_rollout(
        &self,
        init_state: &DVector<f64>,
        actions: &[usize],
    ) -> Vec<(DVector<f64>, f64, f64)> {
        // (state, reward, done_prob)
        let mut traj = vec![];
        let mut s = init_state.clone();
        for &a in actions {
            let r = self.predict_reward(&s, a);
            let d = self.predict_done(&s, a);
            s = self.predict_next_state(&s, a);
            traj.push((s.clone(), r, d));
        }
        traj
    }
}