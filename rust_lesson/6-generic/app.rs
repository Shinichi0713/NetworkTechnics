use eframe::egui;
use egui_extras::{Column, TableBuilder};
use crate::eval::{evaluate_sample, compute_averages, Metrics, TokenizerMode};

#[derive(Deserialize)]
struct JsonSample {
    hypothesis: String,
    #[serde(default)]
    reference: String,
    #[serde(default)]
    references: Vec<String>,
}

use serde::Deserialize;

pub struct EvalApp {
    mode: TokenizerMode,
    results: Vec<Metrics>,
    avg: Metrics,
    status: String,
    hyp_input: String,
    ref_input: String,
    selected_row: Option<usize>,
    sort_column: SortColumn,
    sort_ascending: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum SortColumn {
    Id,
    ExactMatch,
    Bleu1,
    Bleu2,
    Bleu4,
    Rouge1,
    Rouge2,
    RougeL,
    RefLen,
    HypLen,
}

impl Default for EvalApp {
    fn default() -> Self {
        Self {
            mode: TokenizerMode::Word,
            results: vec![],
            avg: Metrics::default(),
            status: "Ready".to_string(),
            hyp_input: String::new(),
            ref_input: String::new(),
            selected_row: None,
            sort_column: SortColumn::Id,
            sort_ascending: true,
        }
    }
}

impl EvalApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        Self::default()
    }

    fn run_single_eval(&mut self) {
        if self.hyp_input.trim().is_empty() || self.ref_input.trim().is_empty() {
            self.status = "Error: hypothesis and reference must not be empty".to_string();
            return;
        }
        let refs: Vec<String> = self.ref_input.lines().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
        let m = evaluate_sample(0, &self.hyp_input, &refs, self.mode);
        self.results = vec![m.clone()];
        self.avg = m;
        self.status = format!("Single evaluation complete. ROUGE-L = {:.4}", m.rouge_l_f);
    }

    fn load_jsonl(&mut self) {
        if let Some(path) = rfd::FileDialog::new().add_filter("JSON Lines", &["jsonl", "json"]).pick_file() {
            let file = std::fs::File::open(&path).unwrap();
            let reader = std::io::BufReader::new(file);
            let mut new_results = vec![];
            for (i, line) in std::io::BufRead::lines(reader).flatten().enumerate() {
                if line.trim().is_empty() { continue; }
                match serde_json::from_str::<JsonSample>(&line) {
                    Ok(sample) => {
                        let refs = if sample.references.is_empty() {
                            vec![sample.reference]
                        } else {
                            sample.references
                        };
                        new_results.push(evaluate_sample(i, &sample.hypothesis, &refs, self.mode));
                    }
                    Err(e) => {
                        self.status = format!("Parse error at line {}: {}", i + 1, e);
                        return;
                    }
                }
            }
            self.status = format!("Loaded {} samples from {:?}", new_results.len(), path);
            self.results = new_results;
            self.avg = compute_averages(&self.results);
            self.sort_results();
        }
    }

    fn load_csv(&mut self) {
        if let Some(path) = rfd::FileDialog::new().add_filter("CSV", &["csv"]).pick_file() {
            let mut rdr = csv::Reader::from_path(&path).unwrap();
            let mut new_results = vec![];
            for (i, result) in rdr.records().enumerate() {
                if let Ok(record) = result {
                    let hyp = record.get(0).unwrap_or("").to_string();
                    let refs: Vec<String> = record.iter().skip(1).map(|s| s.to_string()).collect();
                    new_results.push(evaluate_sample(i, &hyp, &refs, self.mode));
                }
            }
            self.status = format!("Loaded {} samples from {:?}", new_results.len(), path);
            self.results = new_results;
            self.avg = compute_averages(&self.results);
            self.sort_results();
        }
    }

    fn export_csv(&mut self) {
        if self.results.is_empty() {
            self.status = "No results to export".to_string();
            return;
        }
        if let Some(path) = rfd::FileDialog::new().add_filter("CSV", &["csv"]).save_file() {
            let mut out = vec![Metrics::csv_header().to_string()];
            for m in &self.results {
                out.push(m.to_csv_row());
            }
            std::fs::write(&path, out.join("\n")).unwrap();
            self.status = format!("Exported {} rows to {:?}", self.results.len(), path);
        }
    }

    fn sort_results(&mut self) {
        let col = self.sort_column;
        let asc = self.sort_ascending;
        self.results.sort_by(|a, b| {
            let cmp = match col {
                SortColumn::Id => a.id.cmp(&b.id),
                SortColumn::ExactMatch => a.exact_match.cmp(&b.exact_match),
                SortColumn::Bleu1 => a.bleu1.partial_cmp(&b.bleu1).unwrap(),
                SortColumn::Bleu2 => a.bleu2.partial_cmp(&b.bleu2).unwrap(),
                SortColumn::Bleu4 => a.bleu4.partial_cmp(&b.bleu4).unwrap(),
                SortColumn::Rouge1 => a.rouge1_f.partial_cmp(&b.rouge1_f).unwrap(),
                SortColumn::Rouge2 => a.rouge2_f.partial_cmp(&b.rouge2_f).unwrap(),
                SortColumn::RougeL => a.rouge_l_f.partial_cmp(&b.rouge_l_f).unwrap(),
                SortColumn::RefLen => a.ref_len.cmp(&b.ref_len),
                SortColumn::HypLen => a.hyp_len.cmp(&b.hyp_len),
            };
            if asc { cmp } else { cmp.reverse() }
        });
    }

    fn header_button(&mut self, ui: &mut egui::Ui, label: &str, col: SortColumn) {
        let button = egui::Button::new(
            if self.sort_column == col {
                format!("{} {}", label, if self.sort_ascending { "▲" } else { "▼" })
            } else {
                label.to_string()
            }
        ).small();
        if ui.add(button).clicked() {
            if self.sort_column == col {
                self.sort_ascending = !self.sort_ascending;
            } else {
                self.sort_column = col;
                self.sort_ascending = false; // デフォルト降順（高い値が上）
            }
            self.sort_results();
        }
    }
}

impl eframe::App for EvalApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::TopBottomPanel::top("menu").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading("LLM Evaluator");
                ui.separator();
                ui.label("Tokenizer:");
                ui.radio_value(&mut self.mode, TokenizerMode::Word, "Word");
                ui.radio_value(&mut self.mode, TokenizerMode::Char, "Char");
                ui.separator();
                if ui.button("📂 Load JSONL").clicked() { self.load_jsonl(); }
                if ui.button("📄 Load CSV").clicked() { self.load_csv(); }
                if ui.button("💾 Export CSV").clicked() { self.export_csv(); }
                ui.separator();
                ui.label(&self.status);
            });
        });

        egui::SidePanel::left("input_panel").min_width(300.0).show(ctx, |ui| {
            ui.heading("Single Evaluation");
            ui.label("Hypothesis:");
            ui.text_edit_multiline(&mut self.hyp_input);
            ui.label("Reference(s) (one per line):");
            ui.text_edit_multiline(&mut self.ref_input);
            if ui.button("▶ Run Evaluation").clicked() {
                self.run_single_eval();
            }
            ui.separator();

            if !self.results.is_empty() {
                ui.heading("Average Scores");
                let avg = &self.avg;
                ui.monospace(format!("Exact Match : {:.2}%", if avg.exact_match { 100.0 } else { 0.0 }));
                ui.monospace(format!("BLEU-1      : {:.4}", avg.bleu1));
                ui.monospace(format!("BLEU-2      : {:.4}", avg.bleu2));
                ui.monospace(format!("BLEU-4      : {:.4}", avg.bleu4));
                ui.monospace(format!("ROUGE-1 F   : {:.4}", avg.rouge1_f));
                ui.monospace(format!("ROUGE-2 F   : {:.4}", avg.rouge2_f));
                ui.monospace(format!("ROUGE-L F   : {:.4}", avg.rouge_l_f));
                ui.monospace(format!("ROUGE-L R   : {:.4}", avg.rouge_l_r));
                ui.monospace(format!("ROUGE-L P   : {:.4}", avg.rouge_l_p));
                ui.monospace(format!("Samples     : {}", self.results.len()));
            }
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            if self.results.is_empty() {
                ui.centered_and_justified(|ui| {
                    ui.label("Load a file or run single evaluation to see results");
                });
                return;
            }

            ui.heading(format!("Results ({} samples)", self.results.len()));

            let text_height = egui::TextStyle::Body.resolve(ui.style()).size;

            TableBuilder::new(ui)
                .striped(true)
                .resizable(true)
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .columns(Column::auto(), 11)
                .header(text_height * 1.5, |mut header| {
                    header.col(|ui| { self.header_button(ui, "ID", SortColumn::Id); });
                    header.col(|ui| { self.header_button(ui, "EM", SortColumn::ExactMatch); });
                    header.col(|ui| { self.header_button(ui, "BLEU1", SortColumn::Bleu1); });
                    header.col(|ui| { self.header_button(ui, "BLEU2", SortColumn::Bleu2); });
                    header.col(|ui| { self.header_button(ui, "BLEU4", SortColumn::Bleu4); });
                    header.col(|ui| { self.header_button(ui, "R1-F", SortColumn::Rouge1); });
                    header.col(|ui| { self.header_button(ui, "R2-F", SortColumn::Rouge2); });
                    header.col(|ui| { self.header_button(ui, "RL-F", SortColumn::RougeL); });
                    header.col(|ui| { self.header_button(ui, "RefLen", SortColumn::RefLen); });
                    header.col(|ui| { self.header_button(ui, "HypLen", SortColumn::HypLen); });
                    header.col(|ui| { ui.label("Preview"); });
                })
                .body(|mut body| {
                    body.rows(text_height, self.results.len(), |mut row| {
                        let idx = row.index();
                        let m = &self.results[idx];
                        let selected = self.selected_row == Some(idx);

                        row.set_selected(selected);
                        row.col(|ui| { ui.label(m.id.to_string()); });
                        row.col(|ui| { ui.label(if m.exact_match { "✓" } else { "" }); });
                        row.col(|ui| { ui.label(format!("{:.3}", m.bleu1)); });
                        row.col(|ui| { ui.label(format!("{:.3}", m.bleu2)); });
                        row.col(|ui| { ui.label(format!("{:.3}", m.bleu4)); });
                        row.col(|ui| { ui.label(format!("{:.3}", m.rouge1_f)); });
                        row.col(|ui| { ui.label(format!("{:.3}", m.rouge2_f)); });
                        row.col(|ui| { ui.label(format!("{:.3}", m.rouge_l_f)); });
                        row.col(|ui| { ui.label(m.ref_len.to_string()); });
                        row.col(|ui| { ui.label(m.hyp_len.to_string()); });
                        row.col(|ui| {
                            let preview = if m.hypothesis.len() > 40 {
                                format!("{}...", &m.hypothesis[..40])
                            } else {
                                m.hypothesis.clone()
                            };
                            ui.label(preview);
                        });

                        if row.response().clicked() {
                            self.selected_row = Some(idx);
                        }
                    });
                });

            // 選択行の詳細表示
            if let Some(sel) = self.selected_row {
                if let Some(m) = self.results.get(sel) {
                    ui.separator();
                    ui.group(|ui| {
                        ui.heading(format!("Detail #{}", m.id));
                        ui.label("Hypothesis:");
                        ui.monospace(&m.hypothesis);
                        ui.label("Reference:");
                        ui.monospace(&m.reference);
                    });
                }
            }
        });
    }
}