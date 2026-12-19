use crate::app::{App, EngineState, Language, SearchKind, Side, MAX_ELO, MIN_ELO};
use crate::board_view::{self, BoardDraw, Theme, COORDINATE_SPACE, MARGIN, PALETTE, PALETTE_SIZE};
use crate::game::{Eval, GameResult};
use eframe::egui;
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, Id, Label, Layout, Margin, Order, Pos2, Rect,
    RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use shakmaty::{
    san::SanPlus, uci::UciMove, Board, Color, Move, MoveList, Piece, Position, PositionErrorKinds,
};
use std::time::{Duration, Instant};
const BG: Color32 = Color32::from_rgb(0xF4, 0xF1, 0xEA);
const CARD: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
const CARD_BORDER: Color32 = Color32::from_rgb(0xE2, 0xDC, 0xD0);
const TEXT: Color32 = Color32::from_rgb(0x2B, 0x27, 0x22);
const TEXT_DIM: Color32 = Color32::from_rgb(0x7B, 0x74, 0x69);
const ACCENT: Color32 = Color32::from_rgb(0x1F, 0x6F, 0xEB);
const GOOD: Color32 = Color32::from_rgb(0x27, 0x7A, 0x4B);
const BAD: Color32 = Color32::from_rgb(0xD0, 0x3A, 0x2C);
const SIDE_PANEL_WIDTH: f32 = 350.0;
const SLIDER_SIZE: Vec2 = vec2(150.0, 22.0);
const RAIL: f32 = 8.0;
const TRACK_BORDER: Color32 = Color32::from_rgb(0xC9, 0xC2, 0xB4);
const CONFIRM_WINDOW: Duration = Duration::from_secs(3);
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_engine();
        let header = egui::Frame::default()
            .fill(BG)
            .inner_margin(Margin::symmetric(20, 10));
        let side = egui::Frame::default()
            .fill(BG)
            .inner_margin(Margin::symmetric(12, 10));
        let center = egui::Frame::default()
            .fill(BG)
            .inner_margin(Margin::same(8));
        let chart = egui::Frame::default()
            .fill(BG)
            .inner_margin(Margin::symmetric(12, 8));
        if self.draft.is_none() && !ctx.wants_keyboard_input() && self.game.ply() > 0 {
            let max_ply = self.game.ply();
            let viewed = self.viewed_ply();
            let target = ctx.input(|i| {
                if i.key_pressed(egui::Key::ArrowLeft) {
                    Some(viewed.saturating_sub(1))
                } else if i.key_pressed(egui::Key::ArrowRight) {
                    Some((viewed + 1).min(max_ply))
                } else if i.key_pressed(egui::Key::Home) {
                    Some(0)
                } else if i.key_pressed(egui::Key::End) {
                    Some(max_ply)
                } else {
                    None
                }
            });
            if let Some(ply) = target {
                if ply != viewed {
                    self.set_view_ply(ply);
                }
            }
        }
        egui::TopBottomPanel::top("rustfish-header")
            .frame(header)
            .show(ctx, |ui| self.header(ui));
        egui::SidePanel::right("rustfish-side")
            .resizable(false)
            .exact_width(SIDE_PANEL_WIDTH)
            .frame(side)
            .show(ctx, |ui| self.side_panel(ui));
        if self.settings.show_eval_chart && self.draft.is_none() {
            egui::TopBottomPanel::bottom("rustfish-eval-chart")
                .resizable(true)
                .default_height(175.0)
                .height_range(120.0..=320.0)
                .frame(chart)
                .show(ctx, |ui| self.eval_chart_panel(ui));
        }
        let board = egui::CentralPanel::default()
            .frame(center)
            .show(ctx, |ui| self.board_area(ui))
            .inner;
        self.promotion_dialog(ctx);
        self.result_banner(ctx, board);
        if self.is_searching() {
            ctx.request_repaint_after(Duration::from_millis(50));
        } else if matches!(self.engine_state, EngineState::Starting) || self.message.is_some() {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }
}
impl App {
    fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("RustFish").strong().size(22.0).color(TEXT));
            ui.label(RichText::new(self.tr("Stockfish 图形界面", "Stockfish GUI")).color(TEXT_DIM));
        });
        if self
            .message
            .as_ref()
            .is_some_and(|(_, shown_at)| shown_at.elapsed() > Duration::from_secs(4))
        {
            self.message = None;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (text, color) = self.status();
            ui.label(RichText::new(text).strong().color(color));
            if let Some((message, _)) = &self.message {
                ui.label(RichText::new(message).color(ACCENT));
            }
        });
    }
    fn status(&self) -> (String, Color32) {
        if self.draft.is_some() {
            return (self.tr("摆局面", "Setting up a position").to_owned(), TEXT);
        }
        if self.is_reviewing() {
            return (
                format!(
                    "{} {} / {}",
                    self.tr("复盘第", "Reviewing ply"),
                    self.viewed_ply(),
                    self.game.ply()
                ),
                ACCENT,
            );
        }
        if let Some(result) = self.game.result() {
            let text = match result {
                GameResult::Checkmate { winner } => {
                    format!(
                        "{}{}",
                        self.side_name(winner),
                        self.tr("获胜 · 将死", " wins by checkmate")
                    )
                }
                GameResult::Stalemate => self.tr("和棋 · 逼和", "Draw · Stalemate").to_owned(),
                GameResult::InsufficientMaterial => self
                    .tr("和棋 · 子力不足", "Draw · Insufficient material")
                    .to_owned(),
                GameResult::FiftyMoves => self
                    .tr("和棋 · 五十步规则", "Draw · Fifty-move rule")
                    .to_owned(),
                GameResult::ThreefoldRepetition => self
                    .tr("和棋 · 三次重复局面", "Draw · Threefold repetition")
                    .to_owned(),
            };
            return (text, TEXT);
        }
        let side = self.side_name(self.game.turn());
        if self.game.current().is_check() {
            (format!("{side}{}", self.tr("被将军", " is in check")), BAD)
        } else {
            (format!("{}{side}", self.tr("轮到：", "Turn: ")), TEXT)
        }
    }
    fn side_name(&self, color: Color) -> String {
        let name = if color == Color::White {
            self.tr("白方", "White")
        } else {
            self.tr("黑方", "Black")
        };
        name.to_owned()
    }
    fn side_panel(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                self.engine_card(ui);
                ui.add_space(4.0);
                if self.draft.is_some() {
                    self.setup_card(ui);
                    ui.add_space(4.0);
                }
                self.settings_card(ui);
                ui.add_space(4.0);
                if self.draft.is_none() {
                    self.moves_card(ui);
                }
            });
    }
    fn setup_card(&mut self, ui: &mut Ui) {
        card(ui, self.tr("摆局面", "Set up position"), |ui| {
            ui.add(Label::new(RichText::new(self.tr(
                "左键拖动棋子，右键删除，或把左边的棋子拖进棋盘。摆好后点「完成」，引擎开始分析。",
                "Drag pieces with the left button, right-click to remove one, or drag pieces in from the left. Click Done and the engine starts analysing.",
            ))
            .color(TEXT_DIM))
            .wrap());
            ui.add_space(6.0);
            let mut turn = self.draft.as_ref().unwrap().turn;
            ui.horizontal(|ui| {
                ui.add(Label::new(
                    RichText::new(self.tr("轮到", "To move")).color(TEXT_DIM),
                ));
                egui::ComboBox::from_id_salt("rustfish-draft-turn")
                    .selected_text(self.side_name(turn))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut turn, Color::White, self.side_name(Color::White));
                        ui.selectable_value(&mut turn, Color::Black, self.side_name(Color::Black));
                    });
            });
            self.draft.as_mut().unwrap().turn = turn;
            if let Some(error) = self.draft_error {
                ui.add(Label::new(RichText::new(self.setup_error_text(error)).color(BAD)).wrap());
            }
            ui.horizontal(|ui| {
                if ui.add(primary_button(self.tr("完成", "Done"))).clicked() {
                    self.finish_setup();
                }
                if ui.button(self.tr("初始局面", "Start position")).clicked() {
                    self.show_draft(Board::default(), Color::White);
                }
                if ui.button(self.tr("取消", "Cancel")).clicked() {
                    self.cancel_setup();
                }
            });
        });
    }
    fn setup_error_text(&self, error: PositionErrorKinds) -> &'static str {
        for (kind, text) in [
            (
                PositionErrorKinds::EMPTY_BOARD,
                self.tr("棋盘是空的", "The board is empty"),
            ),
            (
                PositionErrorKinds::MISSING_KING | PositionErrorKinds::TOO_MANY_KINGS,
                self.tr(
                    "每一方都要有且只有一个王",
                    "Each side needs exactly one king",
                ),
            ),
            (
                PositionErrorKinds::PAWNS_ON_BACKRANK,
                self.tr("兵不能放在底线", "Pawns cannot stand on the back rank"),
            ),
            (
                PositionErrorKinds::TOO_MUCH_MATERIAL,
                self.tr(
                    "有一方子力太多，正常对局摆不出来（想加子先删掉一个兵）",
                    "One side has more pieces than a real game can reach (remove a pawn before adding a piece)",
                ),
            ),
            (
                PositionErrorKinds::OPPOSITE_CHECK,
                self.tr("不走棋的一方不能被将军", "The side not to move is in check"),
            ),
        ] {
            if error.intersects(kind) {
                return text;
            }
        }
        self.tr("这个局面不合法", "This position is illegal")
    }
    fn search_state(&self) -> (&'static str, Color32) {
        match self.active_kind() {
            Some(SearchKind::Play) => (self.tr("思考中…", "Thinking…"), GOOD),
            Some(SearchKind::Analyse) => (self.tr("分析中…", "Analysing…"), ACCENT),
            Some(SearchKind::BatchAnalyse) => (self.tr("分析整局中…", "Analysing game…"), ACCENT),
            None => (self.tr("空闲", "Idle"), TEXT_DIM),
        }
    }
    fn engine_card(&mut self, ui: &mut Ui) {
        let failure = match &self.engine_state {
            EngineState::Failed { reason } => Some(reason.clone()),
            _ => None,
        };
        card(ui, self.tr("引擎", "Engine"), |ui| {
            if let Some(reason) = failure {
                ui.label(
                    RichText::new(self.tr("引擎没有启动", "Engine is not running"))
                        .strong()
                        .color(BAD),
                );
                ui.add(Label::new(RichText::new(reason).color(TEXT_DIM)).wrap());
                if ui.button(self.tr("重试", "Retry")).clicked() {
                    self.retry_engine();
                }
                return;
            }
            let name = match &self.engine_state {
                EngineState::Ready { name } => name.clone(),
                EngineState::Starting => self.tr("连接中…", "Connecting…").to_owned(),
                EngineState::Failed { .. } => unreachable!("handled above"),
            };
            let (state_text, dot) = self.search_state();
            let elapsed = self.search_elapsed_ms();
            let status_display = match elapsed {
                Some((elapsed_ms, total_ms)) => format!(
                    "{state_text} {:.1} / {:.1} s",
                    elapsed_ms.min(total_ms) as f32 / 1000.0,
                    total_ms as f32 / 1000.0
                ),
                None => state_text.to_owned(),
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new("●").color(dot));
                ui.label(RichText::new(name).strong());
                ui.label(RichText::new(status_display).color(TEXT_DIM));
            });
            if let Some((elapsed_ms, total_ms)) = elapsed {
                ui.add_space(3.0);
                let (bar_rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width().max(1.0), 4.0), Sense::hover());
                let painter = ui.painter();
                painter.rect_filled(bar_rect, 2.0, CARD_BORDER);
                let progress = (elapsed_ms as f32 / total_ms.max(1) as f32).clamp(0.0, 1.0);
                if progress > 0.0 {
                    let fill_rect = Rect::from_min_size(
                        bar_rect.min,
                        vec2(bar_rect.width() * progress, bar_rect.height()),
                    );
                    painter.rect_filled(fill_rect, 2.0, dot);
                }
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| match self.current_eval() {
                Some(eval) => {
                    let (score, description, color) = self.describe_eval(eval);
                    ui.label(
                        RichText::new(score)
                            .monospace()
                            .size(30.0)
                            .strong()
                            .color(color),
                    );
                    ui.vertical(|ui| {
                        ui.add_space(8.0);
                        ui.label(RichText::new(description).color(TEXT_DIM));
                    });
                }
                None => {
                    ui.label(
                        RichText::new(self.tr("暂无评估", "No evaluation yet")).color(TEXT_DIM),
                    );
                }
            });
            if let Some(info) = self.live_info() {
                ui.add_space(4.0);
                egui::Grid::new("rustfish-engine-stats")
                    .num_columns(4)
                    .spacing([6.0, 3.0])
                    .show(ui, |ui| {
                        stat(
                            ui,
                            self.tr("深度", "Depth"),
                            format!("{} ({})", info.depth, info.seldepth),
                        );
                        let time_value = if !self.is_searching()
                            && info.mate.is_some()
                            && info.time_ms + 200 < self.settings.move_time_ms
                        {
                            format!(
                                "{:.2} s ({})",
                                info.time_ms as f32 / 1000.0,
                                self.tr("已算清杀棋", "mate found")
                            )
                        } else {
                            format!("{:.2} s", info.time_ms as f32 / 1000.0)
                        };
                        stat(ui, self.tr("用时", "Time"), time_value);
                        stat(ui, self.tr("节点", "Nodes"), thousands(info.nodes));
                        stat(
                            ui,
                            self.tr("速度", "Speed"),
                            speed_text(info.nps, self.tr(" 节点/秒", " nodes/s")),
                        );
                    });
                ui.add_space(6.0);
                ui.label(RichText::new(self.tr("建议走法", "Suggested line")).color(TEXT_DIM));
                let shown = info.pv.len().min(8);
                let pv = self.pv_san(&info.pv[..shown]);
                ui.add(Label::new(RichText::new(pv).monospace().size(13.5)).wrap());
            } else if !self.settings.hints && self.human_turn() {
                ui.label(
                    RichText::new(self.tr("引擎提示已关闭", "Engine hints are off"))
                        .color(TEXT_DIM),
                );
            }
        });
    }
    fn settings_card(&mut self, ui: &mut Ui) {
        card(ui, self.tr("对局设置", "Settings"), |ui| {
            ui.horizontal(|ui| {
                ui.add(Label::new(
                    RichText::new(self.tr("语言", "Language")).color(TEXT_DIM),
                ));
                let current = self.settings.language;
                let mut chosen = current;
                egui::ComboBox::from_id_salt("rustfish-language")
                    .selected_text(current.name())
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut chosen,
                            Language::English,
                            Language::English.name(),
                        );
                        ui.selectable_value(
                            &mut chosen,
                            Language::Chinese,
                            Language::Chinese.name(),
                        );
                    });
                if chosen != current {
                    self.set_language(chosen);
                }
            });
            ui.horizontal(|ui| {
                ui.add(Label::new(
                    RichText::new(self.tr("我执", "Play as")).color(TEXT_DIM),
                ));
                let current = self.settings.side;
                let name = |side: Side| self.tr(side.name(), side.name_en());
                let mut chosen = current;
                egui::ComboBox::from_id_salt("rustfish-side")
                    .selected_text(name(current))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut chosen, Side::White, name(Side::White));
                        ui.selectable_value(&mut chosen, Side::Black, name(Side::Black));
                        ui.selectable_value(&mut chosen, Side::Both, name(Side::Both));
                    });
                if chosen != current {
                    self.choose_side(chosen);
                }
            });
            let strength_label = self.tr("棋力", "Strength").to_owned();
            let locked_full = self.strength_locked_full();
            let mut display_elo = if locked_full {
                MAX_ELO
            } else {
                self.settings.elo
            };
            let moved = ui
                .horizontal(|ui| {
                    ui.add(Label::new(RichText::new(strength_label).color(TEXT_DIM)));
                    let slider = egui::Slider::new(&mut display_elo, MIN_ELO..=MAX_ELO)
                        .step_by(10.0)
                        .show_value(false);
                    let moved = ui
                        .add_enabled_ui(!locked_full, |ui| bordered_slider(ui, slider))
                        .inner
                        .changed();
                    let text = if locked_full {
                        self.tr("不限制（已锁定）", "No limit (locked)").to_owned()
                    } else if display_elo >= MAX_ELO {
                        self.tr("不限制", "No limit").to_owned()
                    } else {
                        format!("{}{display_elo}", self.tr("等级分 ", "Elo "))
                    };
                    ui.add(Label::new(RichText::new(text).color(TEXT_DIM)));
                    moved
                })
                .inner;
            if !locked_full && moved {
                self.settings.elo = display_elo;
                self.settings_changed();
            }
            if locked_full {
                ui.label(
                    RichText::new(self.tr(
                        "分析 / 摆局面模式下锁定火力全开。",
                        "Locked to full strength in analysis / setup mode.",
                    ))
                    .small()
                    .color(TEXT_DIM),
                );
            } else if display_elo >= MAX_ELO {
                ui.label(
                    RichText::new(self.tr(
                        "引擎火力全开，远超人类顶尖水平。",
                        "Full strength, far beyond any human.",
                    ))
                    .small()
                    .color(TEXT_DIM),
                );
            } else {
                ui.label(
                    RichText::new(self.tr(
                        "仅限制 AI 对手棋力，分析与提示始终使用最高棋力。",
                        "Limits AI opponent only; analysis & hints always use full strength.",
                    ))
                    .small()
                    .color(TEXT_DIM),
                );
            }
            let time_label = self.tr("每步思考", "Think time").to_owned();
            let mut seconds = self.settings.move_time_ms as f32 / 1000.0;
            let moved = ui
                .horizontal(|ui| {
                    ui.add(Label::new(RichText::new(time_label).color(TEXT_DIM)));
                    let slider = egui::Slider::new(&mut seconds, 0.1..=10.0)
                        .logarithmic(true)
                        .show_value(false);
                    let moved = bordered_slider(ui, slider).changed();
                    let text = format!("{seconds:.1}{}", self.tr(" 秒", " s"));
                    ui.add(Label::new(RichText::new(text).color(TEXT_DIM)));
                    moved
                })
                .inner;
            if moved {
                let new_ms = ((seconds * 10.0).round() as u64 * 100).clamp(100, 10_000);
                if new_ms != self.settings.move_time_ms {
                    self.settings.move_time_ms = new_ms;
                    self.settings_changed();
                }
            }
            let hints = self.tr(
                "显示引擎提示（评估和建议着法）",
                "Show engine hints (evaluation and best move)",
            );
            if ui.checkbox(&mut self.settings.hints, hints).changed() {
                self.settings_changed();
            }
            let eval_chart = self.tr("显示对局评估折线面板", "Show evaluation chart panel");
            ui.checkbox(&mut self.settings.show_eval_chart, eval_chart);
            let current = self.settings.theme;
            let mut chosen = current;
            ui.horizontal(|ui| {
                ui.add(Label::new(
                    RichText::new(self.tr("棋盘配色", "Board")).color(TEXT_DIM),
                ));
                egui::ComboBox::from_id_salt("rustfish-theme")
                    .selected_text(self.tr(current.name(), current.name_en()))
                    .show_ui(ui, |ui| {
                        for theme in Theme::ALL {
                            ui.selectable_value(
                                &mut chosen,
                                theme,
                                self.tr(theme.name(), theme.name_en()),
                            );
                        }
                    });
            });
            self.settings.theme = chosen;
            ui.horizontal(|ui| {
                ui.add(Label::new(RichText::new(self.tr("棋子", "Pieces")).color(TEXT_DIM)));
                ui.add(
                    Label::new(RichText::new(self.tr("内置经典棋子", "Classic (built-in)")).color(TEXT))
                        .sense(Sense::hover()),
                )
                .on_hover_text(self.tr(
                    "想换成别的样式：在程序所在目录新建 pieces 文件夹，放入 12 张图（wK、wQ、wR、wB、wN、wP、bK、bQ、bR、bB、bN、bP，svg 或 png），然后重新打开程序。",
                    "To use your own: put 12 images (wK, wQ, wR, wB, wN, wP, bK, bQ, bR, bB, bN, bP; svg or png) in a pieces folder next to the exe and restart.",
                ));
            });
        });
    }
    fn moves_card(&mut self, ui: &mut Ui) {
        let result = self.game.result().map_or("*", |result| result.pgn_result());
        let pgn = self.game.pgn(result);
        let current_fen = self.game.fen();
        let needs_confirm = self.game.ply() > 0 && self.game.result().is_none();
        card(ui, self.tr("对局与棋谱", "Game"), |ui| {
            ui.horizontal_wrapped(|ui| {
                let confirmed_recently = self
                    .confirm_new_game
                    .is_some_and(|clicked_at| clicked_at.elapsed() < CONFIRM_WINDOW);
                let label = if confirmed_recently {
                    self.tr("确定放弃当前对局？", "Abandon this game?")
                } else {
                    self.tr("新对局", "New game")
                };
                if ui.add(primary_button(label)).clicked() {
                    if confirmed_recently || !needs_confirm {
                        self.new_game();
                    } else {
                        self.confirm_new_game = Some(Instant::now());
                    }
                }
                if ui
                    .add_enabled(self.can_undo(), egui::Button::new(self.tr("悔棋", "Undo")))
                    .clicked()
                {
                    self.undo();
                }
                if ui.button(self.tr("翻转棋盘", "Flip board")).clicked() {
                    self.settings.flipped = !self.settings.flipped;
                }
                if ui.button(self.tr("摆局面", "Set up position")).clicked() {
                    self.enter_setup();
                }
                if ui.button(self.tr("复制棋谱", "Copy PGN")).clicked() {
                    ui.ctx().copy_text(pgn.clone());
                    self.notify(self.tr("棋谱已复制", "PGN copied to clipboard"));
                }
                if ui.button(self.tr("复制 FEN", "Copy FEN")).clicked() {
                    ui.ctx().copy_text(current_fen.clone());
                    self.notify(self.tr("FEN 已复制", "FEN copied to clipboard"));
                }
                let chart_label = self.tr("折线面板", "Eval chart");
                let chart_button = if self.settings.show_eval_chart {
                    primary_button(chart_label)
                } else {
                    egui::Button::new(chart_label)
                };
                if ui.add(chart_button).clicked() {
                    self.settings.show_eval_chart = !self.settings.show_eval_chart;
                }
            });
            ui.add_space(2.0);
            let pgn_hint = self.tr(
                "输入或粘贴棋谱（如 1. e4 e5 2. Nf3），自动更新对局",
                "Type or paste PGN (e.g. 1. e4 e5 2. Nf3) to update live",
            );
            let pasted = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))));
            let submit_or_cancel = ui.input(|i| {
                i.key_pressed(egui::Key::Escape)
                    || (i.key_pressed(egui::Key::Enter) && !i.modifiers.shift)
            });
            let pgn_response = egui::ScrollArea::vertical()
                .id_salt("rustfish-pgn-scroll")
                .max_height(100.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.pgn_input)
                            .desired_width(f32::INFINITY)
                            .desired_rows(3)
                            .font(egui::TextStyle::Monospace)
                            .hint_text(pgn_hint),
                    )
                })
                .inner;
            let surrendered = pgn_response.has_focus() && submit_or_cancel;
            if surrendered {
                pgn_response.surrender_focus();
            }
            if pgn_response.changed() {
                self.pgn_dirty = true;
                if !pasted {
                    self.pgn_editing = true;
                }
                self.apply_pgn_input(pasted);
                if pasted && self.pgn_error.is_none() {
                    pgn_response.surrender_focus();
                }
            }
            if pgn_response.lost_focus() || surrendered {
                self.finish_pgn_editing();
            }
            if let Some(err) = &self.pgn_error {
                ui.add(
                    Label::new(
                        RichText::new(format!(
                            "{}{err}",
                            self.tr("棋谱解析中：", "Cannot parse move: ")
                        ))
                        .small()
                        .color(BAD),
                    )
                    .wrap(),
                );
            } else if self.pgn_editing
                && self.game.result().is_none()
                && ((self.settings.side == Side::White && self.game.turn() == Color::Black)
                    || (self.settings.side == Side::Black && self.game.turn() == Color::White))
            {
                ui.add(
                    Label::new(
                        RichText::new(self.tr(
                            "继续输入棋谱，按 Enter 或点击棋盘让 AI 走棋",
                            "Keep typing, or press Enter / click board for AI to move",
                        ))
                        .small()
                        .color(TEXT_DIM),
                    )
                    .wrap(),
                );
            }
            let fen_hint = self.tr("粘贴 FEN 载入局面", "Paste a FEN to load");
            ui.horizontal(|ui| {
                let load_label = self.tr("载入", "Load").to_owned();
                let button_width = 60.0;
                let field_width =
                    (ui.available_width() - button_width - ui.spacing().item_spacing.x).max(80.0);
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.fen_input)
                        .desired_width(field_width)
                        .font(egui::TextStyle::Small)
                        .hint_text(fen_hint),
                );
                if response.changed() {
                    self.fen_dirty = true;
                    if self.fen_input.trim() != current_fen
                        && crate::game::Game::from_fen(&self.fen_input).is_ok()
                    {
                        let fen = self.fen_input.clone();
                        self.load_fen(&fen);
                    }
                }
                if !self.fen_dirty && self.fen_input != current_fen {
                    self.fen_input = current_fen.clone();
                }
                let enter_load =
                    response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if enter_load
                    || ui
                        .add_sized([button_width, 20.0], egui::Button::new(load_label))
                        .clicked()
                {
                    let fen = std::mem::take(&mut self.fen_input);
                    self.fen_dirty = false;
                    self.load_fen(&fen);
                }
            });
        });
    }
    fn board_area(&mut self, ui: &mut Ui) -> Rect {
        let available = ui.available_size();
        let bar_width = 18.0;
        let gap = 18.0;
        let pad = COORDINATE_SPACE + MARGIN;
        let setting_up = self.draft.is_some();
        let palette_width = if setting_up {
            PALETTE_SIZE.x + gap
        } else {
            0.0
        };
        let side = (available.x - bar_width - gap - palette_width - pad - MARGIN)
            .min(available.y - pad - MARGIN)
            .max(200.0);
        let (area, _) = ui.allocate_exact_size(available, Sense::hover());
        let total_width = bar_width + gap + palette_width + pad + side + MARGIN;
        let total_height = pad + side + MARGIN;
        let left = area.left() + ((area.width() - total_width) / 2.0).max(0.0);
        let top = area.top() + ((area.height() - total_height) / 2.0).max(0.0);
        let bar = Rect::from_min_size(pos2(left, top), vec2(bar_width, side));
        let palette = Rect::from_min_size(
            pos2(left + bar_width + gap, top + (side - PALETTE_SIZE.y) / 2.0),
            PALETTE_SIZE,
        );
        let board_left = if setting_up {
            palette.right() + gap
        } else {
            left + bar_width + gap
        };
        let board = Rect::from_min_size(pos2(board_left + pad, top), vec2(side, side));
        self.draw_eval_bar(ui, bar);
        if setting_up {
            self.draw_palette(ui, palette);
        }
        let viewed = self.viewed_ply();
        let reviewing = self.is_reviewing();
        let played = if setting_up || reviewing {
            MoveList::new()
        } else {
            self.game.legal_moves()
        };
        let pos = self.game.position_at(viewed);
        let flipped = self.settings.flipped;
        let draw = match &self.draft {
            Some(draft) => BoardDraw {
                board: &draft.board,
                legal: &played,
                flipped,
                last_move: None,
                highlight: None,
                highlight_pending: false,
                check: None,
            },
            None => BoardDraw {
                board: pos.board(),
                legal: &played,
                flipped,
                last_move: self.game.last_move_at(viewed),
                highlight: self.suggested_move(),
                highlight_pending: self.active_kind() == Some(SearchKind::Analyse),
                check: if pos.is_check() {
                    pos.board().king_of(pos.turn())
                } else {
                    None
                },
            },
        };
        let ghost = self.dragged_piece();
        board_view::draw(ui, board, &draw, &self.board, &self.pieces, &self.colors());
        if let Some((pos, piece)) = ghost {
            board_view::draw_dragged(ui, board, pos, piece, &self.pieces);
        }
        if setting_up {
            self.handle_setup_input(ui.ctx(), board, palette);
        } else if !reviewing {
            self.handle_board_input(ui.ctx(), board, &played);
        }
        board
    }
    fn draw_palette(&self, ui: &Ui, palette: Rect) {
        let painter = ui.painter_at(palette.expand(2.0));
        painter.rect(
            palette,
            8,
            CARD,
            Stroke::new(1.0f32, CARD_BORDER),
            StrokeKind::Inside,
        );
        for (index, piece) in PALETTE.iter().enumerate() {
            if self.palette_drag != Some(*piece) {
                let cell = board_view::palette_cell(palette, index).shrink(6.0);
                self.pieces.paint_at(ui.ctx(), &painter, cell, *piece);
            }
        }
    }
    fn draw_eval_bar(&self, ui: &Ui, bar: Rect) {
        let painter = ui.painter_at(bar.expand(2.0));
        let target = self.current_eval().map_or(0.5, white_share);
        let white_share_now =
            ui.ctx()
                .animate_value_with_time(Id::new("rustfish-eval-bar"), target, 0.25);
        painter.rect_filled(bar, 9, Color32::from_rgb(0x2B, 0x27, 0x22));
        let white_height = (bar.height() * white_share_now).clamp(3.0, bar.height());
        let white = Rect::from_min_max(bar.min, pos2(bar.right(), bar.top() + white_height));
        painter.rect_filled(
            white,
            CornerRadius {
                nw: 9,
                ne: 9,
                sw: 0,
                se: 0,
            },
            Color32::from_rgb(0xFF, 0xFF, 0xFF),
        );
        painter.rect_stroke(
            bar,
            9,
            Stroke::new(1.0f32, Color32::from_rgb(0x5A, 0x53, 0x48)),
            StrokeKind::Inside,
        );
    }
    fn eval_chart_panel(&mut self, ui: &mut Ui) {
        if self
            .selected_chart_game
            .is_some_and(|idx| idx >= self.history.len())
        {
            self.selected_chart_game = None;
        }
        let mut load_history_idx = None;
        let mut view_ply_target = None;
        let mut close_panel = false;
        let mut start_batch = false;
        let mut stop_batch = false;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(self.tr("对局评估折线", "Evaluation Chart"))
                    .strong()
                    .color(TEXT),
            );
            let current_text = format!(
                "{} ({} {})",
                self.tr("当前对局", "Current game"),
                self.game.ply(),
                self.tr("步", "plies")
            );
            let selected_text = match self.selected_chart_game {
                None => current_text.clone(),
                Some(idx) => {
                    let rec = &self.history[idx];
                    format!(
                        "{} #{} ({} {}, {})",
                        self.tr("对局", "Game"),
                        rec.id,
                        rec.game.ply(),
                        self.tr("步", "plies"),
                        rec.result
                    )
                }
            };
            let mut chosen = self.selected_chart_game;
            egui::ComboBox::from_id_salt("rustfish-chart-game")
                .selected_text(selected_text)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut chosen, None, current_text);
                    for (idx, rec) in self.history.iter().enumerate().rev() {
                        let label = format!(
                            "{} #{} ({} {}, {})",
                            self.tr("对局", "Game"),
                            rec.id,
                            rec.game.ply(),
                            self.tr("步", "plies"),
                            rec.result
                        );
                        ui.selectable_value(&mut chosen, Some(idx), label);
                    }
                });
            self.selected_chart_game = chosen;
            match self.selected_chart_game {
                Some(idx) => {
                    if ui
                        .button(self.tr("载入到棋盘", "Load on board"))
                        .clicked()
                    {
                        load_history_idx = Some(idx);
                    }
                }
                None => {
                    if let Some((done, total)) = self.batch_progress() {
                        if ui
                            .button(format!("{} ({done}/{total})", self.tr("停止分析", "Stop")))
                            .clicked()
                        {
                            stop_batch = true;
                        }
                    } else if ui
                        .add_enabled(
                            self.game.ply() > 0 || self.game.evals[0].is_none(),
                            egui::Button::new(self.tr("分析整局", "Analyse game")),
                        )
                        .clicked()
                    {
                        start_batch = true;
                    }
                    if self.is_reviewing()
                        && ui.button(self.tr("回到最新", "Back to latest")).clicked()
                    {
                        view_ply_target = Some(self.game.ply());
                    }
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("✕").clicked() {
                    close_panel = true;
                }
            });
        });
        ui.add_space(4.0);
        let chart_size = ui.available_size();
        let (outer, response) =
            ui.allocate_exact_size(vec2(chart_size.x.max(80.0), chart_size.y.max(64.0)), Sense::click_and_drag());
        let painter = ui.painter_at(outer);
        painter.rect(
            outer,
            8,
            CARD,
            Stroke::new(1.0_f32, CARD_BORDER),
            StrokeKind::Inside,
        );
        let plot = Rect::from_min_max(
            pos2(outer.left() + 34.0, outer.top() + 8.0),
            pos2(outer.right() - 10.0, outer.bottom() - 18.0),
        );
        if plot.width() > 20.0 && plot.height() > 20.0 {
            let y_mid = plot.center().y;
            let half_h = plot.height() / 2.0 - 3.0;
            let norm_to_y = |norm: f32| y_mid - norm * half_h;
            let grid_norm = (3.0_f32 / 4.5_f32).tanh();
            let axis_font = egui::FontId::new(11.0, egui::FontFamily::Monospace);
            for (norm, label, stroke) in [
                (
                    grid_norm,
                    "+3",
                    Stroke::new(1.0_f32, Color32::from_rgb(0xEC, 0xE7, 0xDD)),
                ),
                (
                    0.0,
                    "0",
                    Stroke::new(1.2_f32, Color32::from_rgb(0xC9, 0xC2, 0xB4)),
                ),
                (
                    -grid_norm,
                    "-3",
                    Stroke::new(1.0_f32, Color32::from_rgb(0xEC, 0xE7, 0xDD)),
                ),
            ] {
                let y = norm_to_y(norm);
                painter.line_segment([pos2(plot.left(), y), pos2(plot.right(), y)], stroke);
                painter.text(
                    pos2(plot.left() - 6.0, y),
                    Align2::RIGHT_CENTER,
                    label,
                    axis_font.clone(),
                    TEXT_DIM,
                );
            }
            let target_game = match self.selected_chart_game {
                Some(idx) => &self.history[idx].game,
                None => &self.game,
            };
            let max_ply = target_game.ply();
            let denom = max_ply.max(1) as f32;
            let ply_to_x = |ply: usize| plot.left() + (ply as f32 / denom) * plot.width();
            let points: Vec<(usize, Pos2, Eval)> = (0..=max_ply)
                .filter_map(|ply| {
                    let eval = target_game.evals[ply]?;
                    Some((ply, pos2(ply_to_x(ply), norm_to_y(eval_to_chart_y(eval))), eval))
                })
                .collect();
            if points.is_empty() {
                painter.text(
                    plot.center(),
                    Align2::CENTER_CENTER,
                    self.tr("暂无评估数据，点击「分析整局」生成", "No evaluations yet. Click Analyse game."),
                    egui::FontId::new(13.0, egui::FontFamily::Proportional),
                    TEXT_DIM,
                );
            } else {
                let white_fill = Color32::from_rgba_unmultiplied(0x1F, 0x6F, 0xEB, 0x2C);
                let black_fill = Color32::from_rgba_unmultiplied(0x2B, 0x27, 0x22, 0x36);
                for pair in points.windows(2) {
                    let p0 = pair[0].1;
                    let p1 = pair[1].1;
                    paint_eval_area_segment(&painter, p0, p1, y_mid, white_fill, black_fill);
                    painter.line_segment([p0, p1], Stroke::new(2.0_f32, ACCENT));
                }
                for &(ply, pos, _) in &points {
                    let full = target_game.eval_full[ply];
                    let fill = if full { ACCENT } else { CARD };
                    let stroke_color = if full {
                        CARD
                    } else {
                        Color32::from_rgba_unmultiplied(0x1F, 0x6F, 0xEB, 0xB0)
                    };
                    painter.circle_filled(pos, 2.5, fill);
                    painter.circle_stroke(pos, 2.5, Stroke::new(1.0_f32, stroke_color));
                }
                if self.selected_chart_game.is_none() {
                    let viewed = self.viewed_ply();
                    let vx = ply_to_x(viewed);
                    painter.line_segment(
                        [pos2(vx, plot.top()), pos2(vx, plot.bottom())],
                        Stroke::new(1.2_f32, Color32::from_rgba_unmultiplied(0x1F, 0x6F, 0xEB, 0x90)),
                    );
                    if let Some(&(_, pos, _)) = points.iter().find(|&&(p, _, _)| p == viewed) {
                        painter.circle_filled(pos, 4.5, CARD);
                        painter.circle_stroke(pos, 4.5, Stroke::new(2.0_f32, ACCENT));
                    }
                }
                let step = [1usize, 2, 4, 6, 10, 20, 40, 80]
                    .into_iter()
                    .find(|&s| max_ply / s <= 10)
                    .unwrap_or((max_ply / 8).max(1));
                let mut tick = 0usize;
                while tick <= max_ply {
                    let tx = ply_to_x(tick);
                    painter.text(
                        pos2(tx, plot.bottom() + 9.0),
                        Align2::CENTER_CENTER,
                        tick.to_string(),
                        axis_font.clone(),
                        TEXT_DIM,
                    );
                    if tick == max_ply {
                        break;
                    }
                    let next = tick + step;
                    if next >= max_ply {
                        if max_ply - tick > step / 2 {
                            tick = max_ply;
                        } else {
                            break;
                        }
                    } else {
                        tick = next;
                    }
                }
            }
            if let Some(ptr) = response.hover_pos().filter(|p| plot.contains(*p)) {
                let hover_ply = (((ptr.x - plot.left()) / plot.width()) * max_ply as f32)
                    .round()
                    .clamp(0.0, max_ply as f32) as usize;
                let hx = ply_to_x(hover_ply);
                painter.line_segment(
                    [pos2(hx, plot.top()), pos2(hx, plot.bottom())],
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0x7B, 0x74, 0x69, 0x90)),
                );
                if let Some(eval) = target_game.evals[hover_ply] {
                    let hy = norm_to_y(eval_to_chart_y(eval));
                    painter.circle_filled(pos2(hx, hy), 4.0, ACCENT);
                }
                let move_text = if hover_ply == 0 {
                    self.tr("初始局面", "Start").to_owned()
                } else {
                    target_game.move_label(hover_ply)
                };
                let eval_text = match target_game.evals[hover_ply] {
                    Some(eval) => {
                        let suffix = if target_game.eval_full[hover_ply] {
                            ""
                        } else {
                            "*"
                        };
                        format!("{}{suffix}", format_eval_short(eval))
                    }
                    None => self.tr("暂无评估", "N/A").to_owned(),
                };
                let pill_text = format!("{move_text}  {eval_text}");
                let galley = painter.layout_no_wrap(
                    pill_text,
                    egui::FontId::new(12.0, egui::FontFamily::Monospace),
                    TEXT,
                );
                let pill_size = galley.size() + vec2(12.0, 6.0);
                let pill_x = (hx - pill_size.x / 2.0)
                    .clamp(plot.left(), (plot.right() - pill_size.x).max(plot.left()));
                let pill_rect =
                    Rect::from_min_size(pos2(pill_x, plot.top() + 2.0), pill_size);
                painter.rect(
                    pill_rect,
                    5,
                    Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0xE8),
                    Stroke::new(1.0_f32, CARD_BORDER),
                    StrokeKind::Inside,
                );
                painter.galley(pill_rect.min + vec2(6.0, 3.0), galley, TEXT);
                if self.selected_chart_game.is_none()
                    && (response.clicked() || response.dragged())
                    && hover_ply != self.viewed_ply()
                {
                    view_ply_target = Some(hover_ply);
                }
            }
        }
        if let Some(idx) = load_history_idx {
            self.load_history_game(idx);
        } else {
            if let Some(ply) = view_ply_target {
                self.set_view_ply(ply);
            }
            if start_batch {
                self.start_batch_analysis();
            }
            if stop_batch {
                self.stop_batch_analysis();
            }
        }
        if close_panel {
            self.settings.show_eval_chart = false;
        }
    }
    fn suggested_move(&self) -> Option<Move> {
        let info = self.live_info()?;
        info.pv
            .first()?
            .parse::<UciMove>()
            .ok()?
            .to_move(self.game.position_at(self.viewed_ply()))
            .ok()
    }
    fn dragged_piece(&self) -> Option<(Pos2, Piece)> {
        let piece = if let Some(piece) = self.palette_drag {
            piece
        } else {
            match &self.draft {
                Some(draft) => draft.board.piece_at(self.board.drag?),
                None if self.human_turn() => self.game.current().board().piece_at(self.board.drag?),
                None => None,
            }?
        };
        Some((self.board.drag_pos?, piece))
    }
    fn result_banner(&mut self, ctx: &egui::Context, board: Rect) {
        if self.draft.is_some() || self.is_reviewing() {
            return;
        }
        let Some(result) = self.game.result() else {
            return;
        };
        let (title, detail) = match result {
            GameResult::Checkmate { winner } => (
                format!("{}{}", self.side_name(winner), self.tr("获胜", " wins")),
                self.tr("将死", "Checkmate").to_owned(),
            ),
            GameResult::Stalemate => (
                self.tr("和棋", "Draw").to_owned(),
                self.tr("逼和：对方无棋可走", "Stalemate").to_owned(),
            ),
            GameResult::InsufficientMaterial => (
                self.tr("和棋", "Draw").to_owned(),
                self.tr("双方子力不足", "Insufficient material").to_owned(),
            ),
            GameResult::FiftyMoves => (
                self.tr("和棋", "Draw").to_owned(),
                self.tr("五十步内没有吃子或动兵", "Fifty-move rule")
                    .to_owned(),
            ),
            GameResult::ThreefoldRepetition => (
                self.tr("和棋", "Draw").to_owned(),
                self.tr("同一局面出现了三次", "Threefold repetition")
                    .to_owned(),
            ),
        };
        let center = Pos2::new(board.center().x, board.top() + board.height() * 0.42);
        egui::Area::new(Id::new("rustfish-result"))
            .order(Order::Middle)
            .fixed_pos(center)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .interactable(true)
            .show(ctx, |ui| {
                egui::Frame::default()
                    .fill(CARD)
                    .stroke(Stroke::new(1.0f32, CARD_BORDER))
                    .corner_radius(12)
                    .inner_margin(Margin::symmetric(28, 18))
                    .show(ui, |ui| {
                        ui.set_max_width(board.width() * 0.8);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new(title).size(26.0).strong().color(TEXT));
                            ui.add_space(2.0);
                            ui.label(RichText::new(detail).color(TEXT_DIM));
                            ui.add_space(10.0);
                            if ui
                                .add(primary_button(self.tr("再来一局", "Play again")))
                                .clicked()
                            {
                                self.new_game();
                            }
                        });
                    });
            });
    }
    fn promotion_dialog(&mut self, ctx: &egui::Context) {
        let Some((from, to)) = self.board.pending_promotion else {
            return;
        };
        let choices = self.game.moves_between(from, to);
        let mut chosen = None;
        let modal = egui::Modal::new(Id::new("rustfish-promotion")).show(ctx, |ui| {
            ui.set_min_width(280.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(self.tr("升变成", "Promote to"))
                        .size(18.0)
                        .strong(),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    for mv in &choices {
                        let Some(role) = mv.promotion() else {
                            continue;
                        };
                        let piece = Piece {
                            color: self.game.turn(),
                            role,
                        };
                        let button = egui::Button::image(self.pieces.image(piece, 54.0))
                            .fill(Color32::from_rgb(0xEB, 0xEC, 0xD0))
                            .min_size(vec2(70.0, 70.0));
                        if ui.add(button).clicked() {
                            chosen = Some(*mv);
                        }
                    }
                });
            });
        });
        if let Some(mv) = chosen {
            self.finish_promotion(mv);
        } else if modal.should_close() {
            self.board.pending_promotion = None;
        }
    }
    fn describe_eval(&self, eval: Eval) -> (String, String, Color32) {
        match eval {
            Eval::Pawns(pawns) => {
                let description = if pawns.abs() < 0.5 {
                    self.tr("局面均衡", "Balanced")
                } else if pawns > 0.0 {
                    self.tr("白方占优", "White is better")
                } else {
                    self.tr("黑方占优", "Black is better")
                };
                (format!("{pawns:+.2}"), description.to_owned(), TEXT)
            }
            Eval::Mate(moves) => {
                let (score, description) = if moves > 0 {
                    (
                        format!("M{moves}"),
                        self.tr("白方即将将死对方", "White is mating"),
                    )
                } else {
                    (
                        format!("-M{}", -moves),
                        self.tr("黑方即将将死对方", "Black is mating"),
                    )
                };
                (score, description.to_owned(), BAD)
            }
            Eval::Checkmate(winner) => {
                let (score, description) = if winner == Color::White {
                    (
                        "1-0",
                        self.tr("白方已将死对方", "White won by checkmate"),
                    )
                } else {
                    (
                        "0-1",
                        self.tr("黑方已将死对方", "Black won by checkmate"),
                    )
                };
                (score.to_owned(), description.to_owned(), BAD)
            }
        }
    }
    fn pv_san(&self, pv: &[String]) -> String {
        let mut pos = self.game.position_at(self.viewed_ply()).clone();
        let mut fullmove = pos.fullmoves().get();
        let mut parts = Vec::new();
        for uci in pv {
            let Ok(parsed) = uci.parse::<UciMove>() else {
                break;
            };
            let Ok(mv) = parsed.to_move(&pos) else {
                break;
            };
            if pos.turn() == Color::White {
                parts.push(format!("{fullmove}. "));
            } else if parts.is_empty() {
                parts.push(format!("{fullmove}… "));
            }
            parts.push(SanPlus::from_move_and_play_unchecked(&mut pos, mv).to_string());
            parts.push(" ".to_owned());
            if pos.turn() == Color::White {
                fullmove += 1;
            }
        }
        parts.join("")
    }
}
fn card<R>(ui: &mut Ui, title: &str, content: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::default()
        .fill(CARD)
        .stroke(Stroke::new(1.0f32, CARD_BORDER))
        .corner_radius(10)
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).strong().size(14.0).color(TEXT_DIM));
            ui.add_space(6.0);
            content(ui)
        })
        .inner
}
fn stat(ui: &mut Ui, name: &str, value: String) {
    ui.label(RichText::new(name).color(TEXT_DIM));
    ui.label(RichText::new(value).monospace());
    ui.end_row();
}
fn bordered_slider(ui: &mut Ui, slider: egui::Slider<'_>) -> egui::Response {
    let (_, rect) = ui.allocate_space(SLIDER_SIZE);
    let track = Rect::from_center_size(rect.center(), vec2(rect.width() + 2.0, RAIL + 2.0));
    ui.painter().rect_filled(track, 5, TRACK_BORDER);
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.visuals_mut().slider_trailing_fill = true;
        ui.visuals_mut().selection.bg_fill = ACCENT;
        ui.spacing_mut().slider_width = rect.width();
        ui.spacing_mut().slider_rail_height = RAIL;
        ui.spacing_mut().interact_size.y = rect.height();
        ui.add(slider)
    })
    .inner
}
fn primary_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text).strong().color(Color32::WHITE)).fill(ACCENT)
}
fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let leading = digits.len() % 3;
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index >= leading && index > 0 && (index - leading) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}
fn speed_text(nps: u64, unit: &str) -> String {
    if nps >= 1_000_000 {
        format!("{:.2}M{unit}", nps as f32 / 1_000_000.0)
    } else if nps >= 1_000 {
        format!("{:.1}k{unit}", nps as f32 / 1_000.0)
    } else {
        format!("{nps}{unit}")
    }
}
fn white_share(eval: Eval) -> f32 {
    match eval {
        Eval::Pawns(pawns) => (0.5 + pawns / 20.0).clamp(0.03, 0.97),
        Eval::Mate(moves) => {
            if moves > 0 {
                0.99
            } else {
                0.01
            }
        }
        Eval::Checkmate(Color::White) => 0.99,
        Eval::Checkmate(Color::Black) => 0.01,
    }
}
fn eval_to_chart_y(eval: Eval) -> f32 {
    match eval {
        Eval::Pawns(pawns) => (pawns / 4.5).tanh().clamp(-0.98, 0.98),
        Eval::Mate(moves) => {
            if moves > 0 {
                1.0
            } else {
                -1.0
            }
        }
        Eval::Checkmate(Color::White) => 1.0,
        Eval::Checkmate(Color::Black) => -1.0,
    }
}
fn format_eval_short(eval: Eval) -> String {
    match eval {
        Eval::Pawns(pawns) => format!("{pawns:+.2}"),
        Eval::Mate(moves) => {
            if moves > 0 {
                format!("M{moves}")
            } else {
                format!("-M{}", -moves)
            }
        }
        Eval::Checkmate(Color::White) => "1-0".to_owned(),
        Eval::Checkmate(Color::Black) => "0-1".to_owned(),
    }
}
fn paint_eval_area_segment(
    painter: &egui::Painter,
    p0: Pos2,
    p1: Pos2,
    y_mid: f32,
    white_fill: Color32,
    black_fill: Color32,
) {
    let d0 = p0.y - y_mid;
    let d1 = p1.y - y_mid;
    if d0 == 0.0 && d1 == 0.0 {
        return;
    }
    if d0 <= 0.0 && d1 <= 0.0 {
        painter.add(egui::Shape::convex_polygon(
            vec![pos2(p0.x, y_mid), p0, p1, pos2(p1.x, y_mid)],
            white_fill,
            Stroke::NONE,
        ));
    } else if d0 >= 0.0 && d1 >= 0.0 {
        painter.add(egui::Shape::convex_polygon(
            vec![pos2(p0.x, y_mid), pos2(p1.x, y_mid), p1, p0],
            black_fill,
            Stroke::NONE,
        ));
    } else {
        let t = (y_mid - p0.y) / (p1.y - p0.y);
        let xm = p0.x + (p1.x - p0.x) * t;
        let fill0 = if d0 < 0.0 { white_fill } else { black_fill };
        let fill1 = if d1 < 0.0 { white_fill } else { black_fill };
        painter.add(egui::Shape::convex_polygon(
            vec![pos2(p0.x, y_mid), p0, pos2(xm, y_mid)],
            fill0,
            Stroke::NONE,
        ));
        painter.add(egui::Shape::convex_polygon(
            vec![pos2(xm, y_mid), p1, pos2(p1.x, y_mid)],
            fill1,
            Stroke::NONE,
        ));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chart_eval_mapping_and_formatting() {
        assert!((eval_to_chart_y(Eval::Pawns(0.0))).abs() < 1e-6);
        assert!(eval_to_chart_y(Eval::Pawns(3.0)) > eval_to_chart_y(Eval::Pawns(1.0)));
        assert!(eval_to_chart_y(Eval::Pawns(-3.0)) < eval_to_chart_y(Eval::Pawns(-1.0)));
        assert_eq!(eval_to_chart_y(Eval::Mate(2)), 1.0);
        assert_eq!(eval_to_chart_y(Eval::Mate(-4)), -1.0);
        assert_eq!(eval_to_chart_y(Eval::Checkmate(Color::White)), 1.0);
        assert_eq!(eval_to_chart_y(Eval::Checkmate(Color::Black)), -1.0);
        assert_eq!(format_eval_short(Eval::Pawns(0.45)), "+0.45");
        assert_eq!(format_eval_short(Eval::Pawns(-1.2)), "-1.20");
        assert_eq!(format_eval_short(Eval::Mate(3)), "M3");
        assert_eq!(format_eval_short(Eval::Mate(-2)), "-M2");
        assert_eq!(format_eval_short(Eval::Checkmate(Color::White)), "1-0");
        assert_eq!(format_eval_short(Eval::Checkmate(Color::Black)), "0-1");
    }
    #[test]
    fn numbers_are_formatted_for_humans() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1_000), "1,000");
        assert_eq!(thousands(1_234_567), "1,234,567");
        assert_eq!(thousands(1_000_000), "1,000,000");
        assert_eq!(thousands(12_345), "12,345");
        assert_eq!(speed_text(999, " nodes/s"), "999 nodes/s");
        assert_eq!(speed_text(45_600, " nodes/s"), "45.6k nodes/s");
        assert_eq!(speed_text(2_500_000, " 节点/秒"), "2.50M 节点/秒");
    }
    #[test]
    fn eval_bar_share_follows_the_evaluation() {
        let near = |pawns| (white_share(Eval::Pawns(pawns)) - 0.5).abs() < 1e-6;
        assert!(near(0.0));
        assert!(white_share(Eval::Pawns(4.0)) > white_share(Eval::Pawns(1.0)));
        assert_eq!(white_share(Eval::Pawns(100.0)), 0.97);
        assert_eq!(white_share(Eval::Pawns(-100.0)), 0.03);
        assert_eq!(white_share(Eval::Mate(2)), 0.99);
        assert_eq!(white_share(Eval::Mate(-5)), 0.01);
    }
}
