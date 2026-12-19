use crate::board_view::{self, BoardColors, BoardView, Theme};
use crate::game::{landing, Eval, Game, START_FEN};
use crate::pieces::PieceSet;
use crate::uci::{Engine, EngineEvent, EngineSettings, SearchInfo};
use egui::Rect;
use shakmaty::{Board, Color, Move, MoveList, Piece, Position, PositionErrorKinds, Square};
use std::collections::VecDeque;
use std::time::Instant;
pub(crate) const MIN_ELO: u32 = 1320;
pub(crate) const MAX_ELO: u32 = 3200;
const HASH_MB: u32 = 256;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Language {
    English,
    Chinese,
}
impl Language {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Language::English => "English",
            Language::Chinese => "简体中文",
        }
    }
    fn load() -> Language {
        let saved = std::fs::read_to_string(crate::data_dir().join("language")).unwrap_or_default();
        if saved.trim() == "zh" {
            Language::Chinese
        } else {
            Language::English
        }
    }
    fn save(self) {
        if std::fs::create_dir_all(crate::data_dir()).is_ok() {
            let text = if self == Language::Chinese {
                "zh"
            } else {
                "en"
            };
            let _ = std::fs::write(crate::data_dir().join("language"), text);
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    White,
    Black,
    Both,
}
impl Side {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Side::White => "白方",
            Side::Black => "黑方",
            Side::Both => "双方（只分析）",
        }
    }
    pub(crate) fn name_en(self) -> &'static str {
        match self {
            Side::White => "White",
            Side::Black => "Black",
            Side::Both => "Both (analysis only)",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SearchKind {
    Play,
    Analyse,
    BatchAnalyse,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SearchSpec {
    game_gen: u64,
    ply: usize,
    kind: SearchKind,
    settings: EngineSettings,
    move_time_ms: u64,
}
#[derive(Clone, Copy)]
struct ActiveSearch {
    id: u64,
    spec: SearchSpec,
    started_at: Instant,
}
pub(crate) enum EngineState {
    Starting,
    Ready { name: String },
    Failed { reason: String },
}
pub(crate) struct Settings {
    pub(crate) side: Side,
    pub(crate) elo: u32,
    pub(crate) move_time_ms: u64,
    pub(crate) hints: bool,
    pub(crate) show_eval_chart: bool,
    pub(crate) flipped: bool,
    pub(crate) theme: Theme,
    pub(crate) language: Language,
}
pub(crate) struct GameRecord {
    pub(crate) id: usize,
    pub(crate) game: Game,
    pub(crate) result: String,
}
pub(crate) struct Draft {
    pub(crate) board: Board,
    pub(crate) turn: Color,
}
pub struct App {
    engine_arg: Option<String>,
    engine: Option<Engine>,
    pub(crate) engine_state: EngineState,
    threads: u32,
    pub(crate) game: Game,
    game_gen: u64,
    pub(crate) settings: Settings,
    pub(crate) board: BoardView,
    pub(crate) draft: Option<Draft>,
    pub(crate) draft_error: Option<PositionErrorKinds>,
    pub(crate) palette_drag: Option<Piece>,
    pub(crate) pieces: PieceSet,
    info: Option<(u64, usize, SearchInfo)>,
    active: Option<ActiveSearch>,
    analysis_done: Option<SearchSpec>,
    pub(crate) message: Option<(String, Instant)>,
    pub(crate) confirm_new_game: Option<Instant>,
    pub(crate) fen_input: String,
    pub(crate) fen_dirty: bool,
    pub(crate) pgn_input: String,
    pub(crate) pgn_dirty: bool,
    pub(crate) pgn_error: Option<String>,
    pub(crate) pgn_editing: bool,
    pub(crate) view_ply: Option<usize>,
    pub(crate) history: Vec<GameRecord>,
    next_game_id: usize,
    pub(crate) selected_chart_game: Option<usize>,
    batch_queue: VecDeque<usize>,
    batch_total: usize,
}
pub(crate) fn to_white_eval(info: &SearchInfo, turn: Color) -> Option<Eval> {
    let white_to_move = turn == Color::White;
    if let Some(mate) = info.mate {
        return Some(Eval::Mate(if white_to_move { mate } else { -mate }));
    }
    let sign = if white_to_move { 1.0 } else { -1.0 };
    info.cp.map(|cp| Eval::Pawns(sign * cp as f32 / 100.0))
}
impl App {
    pub fn new(engine_arg: Option<String>) -> App {
        let mut app = App {
            engine_arg,
            engine: None,
            engine_state: EngineState::Starting,
            threads: std::thread::available_parallelism()
                .map_or(1, |n| (n.get() as u32 / 2).clamp(1, 8)),
            game: Game::new(),
            game_gen: 0,
            settings: Settings {
                side: Side::White,
                elo: 1500,
                move_time_ms: 500,
                hints: true,
                show_eval_chart: false,
                flipped: false,
                theme: Theme::Green,
                language: Language::load(),
            },
            board: BoardView::default(),
            draft: None,
            draft_error: None,
            palette_drag: None,
            pieces: PieceSet::load(&crate::exe_dir().join("pieces")),
            info: None,
            active: None,
            analysis_done: None,
            message: None,
            confirm_new_game: None,
            fen_input: String::new(),
            fen_dirty: false,
            pgn_input: String::new(),
            pgn_dirty: false,
            pgn_error: None,
            pgn_editing: false,
            view_ply: None,
            history: Vec::new(),
            next_game_id: 1,
            selected_chart_game: None,
            batch_queue: VecDeque::new(),
            batch_total: 0,
        };
        app.connect_engine();
        app
    }
    pub(crate) fn tr<'a>(&self, chinese: &'a str, english: &'a str) -> &'a str {
        match self.settings.language {
            Language::English => english,
            Language::Chinese => chinese,
        }
    }
    pub(crate) fn set_language(&mut self, language: Language) {
        self.settings.language = language;
        language.save();
    }
    pub(crate) fn colors(&self) -> BoardColors {
        self.settings.theme.colors()
    }
    pub(crate) fn notify(&mut self, message: impl Into<String>) {
        self.message = Some((message.into(), Instant::now()));
    }
    fn connect_engine(&mut self) {
        self.active = None;
        self.info = None;
        self.analysis_done = None;
        let found =
            crate::find_engine(self.engine_arg.clone()).and_then(|path| Engine::spawn(&path));
        self.engine_state = match found {
            Ok(engine) => {
                self.engine = Some(engine);
                EngineState::Starting
            }
            Err(reason) => {
                self.engine = None;
                EngineState::Failed { reason }
            }
        };
    }
    pub(crate) fn strength_locked_full(&self) -> bool {
        self.settings.side == Side::Both || self.draft.is_some()
    }
    pub(crate) fn play_settings(&self) -> EngineSettings {
        let elo = if self.strength_locked_full() || self.settings.elo >= MAX_ELO {
            None
        } else {
            Some(self.settings.elo)
        };
        EngineSettings {
            elo,
            threads: self.threads,
            hash_mb: HASH_MB,
        }
    }
    pub(crate) fn analysis_settings(&self) -> EngineSettings {
        EngineSettings {
            elo: None,
            threads: self.threads,
            hash_mb: HASH_MB,
        }
    }
    fn fail_engine(&mut self, reason: String) {
        self.active = None;
        self.info = None;
        self.batch_queue.clear();
        self.batch_total = 0;
        self.engine_state = EngineState::Failed { reason };
    }
    fn human_color(&self) -> Option<Color> {
        match self.settings.side {
            Side::White => Some(Color::White),
            Side::Black => Some(Color::Black),
            Side::Both => None,
        }
    }
    pub(crate) fn viewed_ply(&self) -> usize {
        self.view_ply
            .map_or(self.game.ply(), |ply| ply.min(self.game.ply()))
    }
    pub(crate) fn is_reviewing(&self) -> bool {
        self.view_ply.is_some_and(|ply| ply < self.game.ply())
    }
    pub(crate) fn set_view_ply(&mut self, ply: usize) {
        self.view_ply = if ply >= self.game.ply() {
            None
        } else {
            Some(ply)
        };
        self.board.selected = None;
        self.board.drag = None;
        self.board.pending_promotion = None;
        self.analysis_done = None;
        self.sync_engine();
    }
    pub(crate) fn human_turn(&self) -> bool {
        !self.is_reviewing()
            && self.game.result().is_none()
            && self
                .human_color()
                .map_or(true, |color| color == self.game.turn())
    }
    fn engine_turn(&self) -> bool {
        self.game.result().is_none()
            && self
                .human_color()
                .is_some_and(|color| color != self.game.turn())
    }
    pub(crate) fn current_eval(&self) -> Option<Eval> {
        if self.draft.is_some() {
            return None;
        }
        let ply = self.viewed_ply();
        if self.is_reviewing() {
            self.game.evals[ply]
        } else {
            self.game.evals[ply].or_else(|| ply.checked_sub(1).and_then(|last| self.game.evals[last]))
        }
    }
    pub(crate) fn live_info(&self) -> Option<SearchInfo> {
        if self.draft.is_some() {
            return None;
        }
        let ply = self.viewed_ply();
        self.info
            .as_ref()
            .filter(|(info_gen, info_ply, _)| *info_gen == self.game_gen && *info_ply == ply)
            .map(|(_, _, info)| info.clone())
    }
    pub(crate) fn is_searching(&self) -> bool {
        self.active.is_some()
    }
    pub(crate) fn active_kind(&self) -> Option<SearchKind> {
        self.active.map(|active| active.spec.kind)
    }
    pub(crate) fn search_elapsed_ms(&self) -> Option<(u64, u64)> {
        self.active.map(|active| {
            (
                active.started_at.elapsed().as_millis() as u64,
                active.spec.move_time_ms,
            )
        })
    }
    pub(crate) fn batch_progress(&self) -> Option<(usize, usize)> {
        if self.batch_queue.is_empty() {
            None
        } else {
            Some((
                self.batch_total.saturating_sub(self.batch_queue.len()),
                self.batch_total,
            ))
        }
    }
    pub(crate) fn start_batch_analysis(&mut self) {
        let mut queue: Vec<usize> = (0..=self.game.ply())
            .filter(|&ply| !self.game.eval_full[ply] && self.game.terminal_eval_at(ply).is_none())
            .collect();
        if queue.is_empty() {
            queue = (0..=self.game.ply())
                .filter(|&ply| self.game.terminal_eval_at(ply).is_none())
                .collect();
        }
        if queue.is_empty() {
            return;
        }
        self.batch_total = queue.len();
        self.batch_queue = queue.into();
        self.sync_engine();
    }
    pub(crate) fn stop_batch_analysis(&mut self) {
        self.batch_queue.clear();
        self.batch_total = 0;
        self.sync_engine();
    }
    pub(crate) fn sync_engine(&mut self) {
        if self.engine.as_ref().is_none_or(|engine| !engine.ready) {
            return;
        }
        while let Some(&front) = self.batch_queue.front() {
            if front > self.game.ply() {
                self.batch_queue.pop_front();
            } else if let Some(eval) = self.game.terminal_eval_at(front) {
                self.game.set_eval(front, eval, true);
                self.batch_queue.pop_front();
            } else {
                break;
            }
        }
        if self.batch_queue.is_empty() {
            self.batch_total = 0;
        }
        let game_gen = self.game_gen;
        let move_time_ms = self.settings.move_time_ms;
        let analysis_settings = self.analysis_settings();
        let play_settings = self.play_settings();
        let wanted = if self.draft.is_some() {
            None
        } else if let Some(&batch_ply) = self.batch_queue.front() {
            Some(SearchSpec {
                game_gen,
                ply: batch_ply,
                kind: SearchKind::BatchAnalyse,
                settings: analysis_settings,
                move_time_ms,
            })
        } else if self.is_reviewing() {
            let ply = self.viewed_ply();
            let analyse_spec = SearchSpec {
                game_gen,
                ply,
                kind: SearchKind::Analyse,
                settings: analysis_settings,
                move_time_ms,
            };
            if self.settings.hints
                && self.game.terminal_eval_at(ply).is_none()
                && self.analysis_done != Some(analyse_spec)
            {
                Some(analyse_spec)
            } else {
                None
            }
        } else if self.game.result().is_some() {
            None
        } else if self.engine_turn() && !self.pgn_editing {
            Some(SearchSpec {
                game_gen,
                ply: self.game.ply(),
                kind: SearchKind::Play,
                settings: play_settings,
                move_time_ms,
            })
        } else {
            let analyse_spec = SearchSpec {
                game_gen,
                ply: self.game.ply(),
                kind: SearchKind::Analyse,
                settings: analysis_settings,
                move_time_ms,
            };
            if self.settings.hints && self.analysis_done != Some(analyse_spec) {
                Some(analyse_spec)
            } else {
                None
            }
        };
        if wanted.is_some_and(|spec| self.active.is_some_and(|active| active.spec == spec)) {
            return;
        }
        let spec = match wanted {
            Some(spec) => spec,
            None => {
                let engine = self.engine.as_mut().unwrap();
                let stopped = if engine.is_searching() {
                    engine.stop()
                } else {
                    Ok(())
                };
                if let Err(reason) = stopped {
                    self.fail_engine(reason);
                    return;
                }
                self.active = None;
                if !self.settings.hints {
                    self.info = None;
                    self.analysis_done = None;
                }
                return;
            }
        };
        let position = self.game.position_command_at(spec.ply);
        let engine = self.engine.as_mut().unwrap();
        engine.set_settings(spec.settings);
        let go = format!("movetime {}", spec.move_time_ms);
        match engine.start_search(&position, &go) {
            Ok(id) => {
                self.active = Some(ActiveSearch {
                    id,
                    spec,
                    started_at: Instant::now(),
                })
            }
            Err(reason) => self.fail_engine(reason),
        }
    }
    pub(crate) fn poll_engine(&mut self) {
        let mut events = Vec::new();
        if let Some(engine) = self.engine.as_mut() {
            events.extend(std::iter::from_fn(|| engine.poll()));
        }
        for event in events {
            match event {
                EngineEvent::Ready { name } => {
                    self.engine_state = EngineState::Ready { name };
                    self.sync_engine();
                }
                EngineEvent::Info { search, info } => self.on_info(search, info),
                EngineEvent::BestMove { search, best } => self.on_best_move(search, best),
                EngineEvent::Failed(reason) => self.fail_engine(reason),
            }
        }
    }
    fn on_info(&mut self, search: u64, info: SearchInfo) {
        let Some(active) = self.active else {
            return;
        };
        if active.id != search
            || active.spec.game_gen != self.game_gen
            || active.spec.ply > self.game.ply()
        {
            return;
        }
        let turn = self.game.position_at(active.spec.ply).turn();
        let full = active.spec.settings.elo.is_none();
        if let Some(eval) = to_white_eval(&info, turn) {
            self.game.set_eval(active.spec.ply, eval, full);
        }
        if active.spec.kind == SearchKind::Analyse
            || (active.spec.kind == SearchKind::BatchAnalyse
                && active.spec.ply == self.viewed_ply()
                && self.settings.hints)
        {
            self.info = Some((self.game_gen, active.spec.ply, info));
        }
    }
    fn reconcile_analysis_finish(
        &mut self,
        ply: usize,
        move_time_ms: u64,
        elapsed_ms: u64,
        best: Option<String>,
        bound: Option<SearchInfo>,
    ) {
        let turn = self.game.position_at(ply).turn();
        let mut current = self.info.take().and_then(|(gen, info_ply, info)| {
            (gen == self.game_gen && info_ply == ply).then_some(info)
        });
        if let Some(b) = bound {
            let bound_matches_best = best
                .as_deref()
                .is_none_or(|bm| b.pv.first().map(String::as_str) == Some(bm));
            if bound_matches_best {
                if current
                    .as_ref()
                    .is_some_and(|existing| existing.pv.first() == b.pv.first())
                {
                    let existing = current.as_mut().unwrap();
                    existing.depth = existing.depth.max(b.depth);
                    existing.seldepth = existing.seldepth.max(b.seldepth);
                    existing.nodes = existing.nodes.max(b.nodes);
                    if b.nps > 0 {
                        existing.nps = b.nps;
                    }
                    existing.time_ms = existing.time_ms.max(b.time_ms);
                    if b.pv.len() >= existing.pv.len() {
                        existing.pv = b.pv;
                    }
                } else {
                    if let Some(eval) = to_white_eval(&b, turn) {
                        self.game.set_eval(ply, eval, true);
                    }
                    current = Some(b);
                }
            }
        }
        if let Some(bm) = best {
            match current.as_mut() {
                Some(info) => {
                    if info.pv.first().map(String::as_str) != Some(bm.as_str()) {
                        info.pv = vec![bm];
                    }
                }
                None => {
                    current = Some(SearchInfo {
                        time_ms: elapsed_ms,
                        pv: vec![bm],
                        ..Default::default()
                    });
                }
            }
        }
        if let Some(mut info) = current {
            if info.mate.is_none() && elapsed_ms >= move_time_ms.saturating_sub(150) {
                info.time_ms = info.time_ms.max(elapsed_ms.min(move_time_ms));
            }
            self.info = Some((self.game_gen, ply, info));
        }
    }
    fn on_best_move(&mut self, search: u64, best: Option<String>) {
        let Some(active) = self.active else {
            return;
        };
        if active.id != search {
            return;
        }
        self.active = None;
        let bound = self
            .engine
            .as_mut()
            .and_then(|engine| engine.take_last_bound(search));
        let elapsed_ms = active.started_at.elapsed().as_millis() as u64;
        match active.spec.kind {
            SearchKind::Play => {
                if active.spec.game_gen == self.game_gen
                    && active.spec.ply == self.game.ply()
                    && self.engine_turn()
                    && !self.pgn_editing
                {
                    match best.as_deref().and_then(|uci| self.game.move_from_uci(uci)) {
                        Some(mv) => self.play(mv),
                        None => self.fail_engine("the engine returned an unknown move".to_owned()),
                    }
                } else {
                    self.sync_engine();
                }
            }
            SearchKind::Analyse => {
                if active.spec.game_gen == self.game_gen {
                    self.reconcile_analysis_finish(
                        active.spec.ply,
                        active.spec.move_time_ms,
                        elapsed_ms,
                        best,
                        bound,
                    );
                    self.game.mark_eval_full(active.spec.ply);
                    self.analysis_done = Some(active.spec);
                }
                self.sync_engine();
            }
            SearchKind::BatchAnalyse => {
                if active.spec.game_gen == self.game_gen {
                    if self.game.evals[active.spec.ply].is_none() {
                        if let Some(b) = bound {
                            let turn = self.game.position_at(active.spec.ply).turn();
                            if let Some(eval) = to_white_eval(&b, turn) {
                                self.game.set_eval(active.spec.ply, eval, true);
                            }
                        }
                    }
                    self.game.mark_eval_full(active.spec.ply);
                    if self.batch_queue.front() == Some(&active.spec.ply) {
                        self.batch_queue.pop_front();
                    }
                    if self.batch_queue.is_empty() {
                        self.batch_total = 0;
                    }
                }
                self.sync_engine();
            }
        }
    }
    pub(crate) fn retry_engine(&mut self) {
        self.connect_engine();
    }
    fn reset_game_state(&mut self) {
        self.game_gen += 1;
        self.view_ply = None;
        self.info = None;
        self.board.selected = None;
        self.board.drag = None;
        self.board.pending_promotion = None;
        self.analysis_done = None;
        self.batch_queue.clear();
        self.batch_total = 0;
    }
    fn sync_inputs_from_game(&mut self) {
        self.pgn_dirty = false;
        self.pgn_error = None;
        self.pgn_input = if self.game.ply() == 0 && self.game.start_fen() == START_FEN {
            String::new()
        } else {
            let result = self.game.result().map_or("*", |r| r.pgn_result());
            self.game.pgn_with_header(result)
        };
        self.fen_dirty = false;
        self.fen_input = self.game.fen();
    }
    fn archive_current_game(&mut self) {
        if self.game.ply() == 0 {
            return;
        }
        let result = self
            .game
            .result()
            .map_or("*", |r| r.pgn_result())
            .to_owned();
        if let Some(last) = self.history.last_mut() {
            if last.game.start_fen() == self.game.start_fen()
                && last.game.moves() == self.game.moves()
            {
                last.game = self.game.clone();
                last.result = result;
                return;
            }
        }
        self.history.push(GameRecord {
            id: self.next_game_id,
            game: self.game.clone(),
            result,
        });
        self.next_game_id += 1;
        if self.history.len() > 50 {
            self.history.remove(0);
            self.selected_chart_game = match self.selected_chart_game {
                Some(0) => None,
                Some(idx) => Some(idx - 1),
                None => None,
            };
        }
    }
    pub(crate) fn load_history_game(&mut self, index: usize) {
        let Some(record_game) = self.history.get(index).map(|rec| rec.game.clone()) else {
            return;
        };
        self.archive_current_game();
        self.game = record_game;
        self.selected_chart_game = None;
        self.info = None;
        self.pgn_editing = false;
        self.reset_game_state();
        self.sync_inputs_from_game();
        self.sync_engine();
    }
    pub(crate) fn apply_pgn_input(&mut self, pasted: bool) {
        let trimmed = self.pgn_input.trim();
        if trimmed.is_empty() {
            self.pgn_error = None;
            return;
        }
        let parsed = Game::from_pgn(&self.pgn_input).or_else(|err| {
            if self.game.start_fen() != START_FEN {
                Game::from_pgn_with_default_fen(&self.pgn_input, Some(&self.game.start_fen()))
            } else {
                Err(err)
            }
        });
        let mut parsed = match parsed {
            Ok(game) => game,
            Err(err) => {
                self.pgn_error = Some(err);
                return;
            }
        };
        self.pgn_error = None;
        if parsed.start_fen() == self.game.start_fen() && parsed.moves() == self.game.moves() {
            if pasted {
                self.pgn_editing = false;
                self.sync_engine();
            }
            return;
        }
        let different_game = parsed.start_fen() != self.game.start_fen()
            || (self.game.ply() >= 2 && parsed.moves().first() != self.game.moves().first());
        if different_game {
            self.archive_current_game();
        }
        parsed.preserve_evals_from(&self.game);
        self.game = parsed;
        self.reset_game_state();
        self.info = None;
        self.fen_dirty = false;
        self.fen_input = self.game.fen();
        self.selected_chart_game = None;
        if pasted {
            self.pgn_editing = false;
        }
        self.sync_engine();
    }
    pub(crate) fn finish_pgn_editing(&mut self) {
        self.pgn_editing = false;
        if self.pgn_error.is_none() {
            self.sync_inputs_from_game();
        }
        self.sync_engine();
    }
    fn play(&mut self, mv: Move) {
        self.game.play(mv);
        self.reset_game_state();
        self.sync_inputs_from_game();
        self.sync_engine();
    }
    fn owns(&self, sq: Square) -> bool {
        self.game
            .current()
            .board()
            .piece_at(sq)
            .is_some_and(|piece| piece.color == self.game.turn())
    }
    fn try_move(&mut self, from: Square, to: Square, legal: &MoveList) -> bool {
        let mut candidates = legal
            .iter()
            .filter(|mv| mv.from() == Some(from) && landing(mv) == to);
        let Some(first) = candidates.next().copied() else {
            return false;
        };
        if candidates.next().is_some() {
            self.board.pending_promotion = Some((from, to));
        } else {
            self.play(first);
        }
        true
    }
    pub(crate) fn handle_board_input(
        &mut self,
        ctx: &egui::Context,
        board: Rect,
        legal: &MoveList,
    ) {
        if self.board.pending_promotion.is_some() {
            return;
        }
        let (presses, releases, pointer) = ctx.input(|i| {
            let mut presses = Vec::new();
            let mut releases = Vec::new();
            for event in &i.events {
                if let egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    ..
                } = event
                {
                    if *pressed {
                        presses.push(*pos);
                    } else {
                        releases.push(*pos);
                    }
                }
            }
            (presses, releases, i.pointer.latest_pos())
        });
        self.board.drag_pos = if self.board.drag.is_some() {
            pointer
        } else {
            None
        };
        for pos in presses {
            let Some(sq) = board_view::square_at(board, pos, self.settings.flipped) else {
                continue;
            };
            if !self.human_turn() {
                continue;
            }
            if let Some(from) = self.board.selected {
                if self.try_move(from, sq, legal) {
                    self.board.drag = None;
                    continue;
                }
            }
            if self.owns(sq) {
                self.board.drag = Some(sq);
            } else {
                self.board.selected = None;
            }
        }
        for pos in releases {
            let Some(from) = self.board.drag.take() else {
                continue;
            };
            match board_view::square_at(board, pos, self.settings.flipped) {
                Some(to) if to != from => {
                    if !self.try_move(from, to, legal) {
                        self.board.selected = None;
                    }
                }
                _ => {
                    self.board.selected = if self.board.selected == Some(from) {
                        None
                    } else {
                        Some(from)
                    };
                }
            }
        }
    }
    pub(crate) fn enter_setup(&mut self) {
        let current = self.game.current();
        let (board, turn) = (current.board().clone(), current.turn());
        self.show_draft(board, turn);
        self.confirm_new_game = None;
        self.sync_engine();
    }
    pub(crate) fn cancel_setup(&mut self) {
        self.draft = None;
        self.draft_error = None;
        self.board = BoardView::default();
        self.palette_drag = None;
        self.sync_engine();
    }
    pub(crate) fn finish_setup(&mut self) {
        let Some(draft) = &self.draft else {
            return;
        };
        match Game::from_board(draft.board.clone(), draft.turn) {
            Ok(game) => {
                self.archive_current_game();
                self.draft = None;
                self.draft_error = None;
                self.game = game;
                self.palette_drag = None;
                self.info = None;
                self.selected_chart_game = None;
                self.pgn_editing = false;
                self.reset_game_state();
                self.sync_inputs_from_game();
                self.choose_side(Side::Both);
            }
            Err(error) => self.draft_error = Some(error.kinds()),
        }
    }
    pub(crate) fn show_draft(&mut self, board: Board, turn: Color) {
        self.draft = Some(Draft { board, turn });
        self.draft_error = None;
        self.board = BoardView::default();
        self.palette_drag = None;
    }
    pub(crate) fn handle_setup_input(&mut self, ctx: &egui::Context, board: Rect, palette: Rect) {
        let (presses, releases, pointer) = ctx.input(|i| {
            let mut presses = Vec::new();
            let mut releases = Vec::new();
            for event in &i.events {
                if let egui::Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    ..
                } = event
                {
                    if *pressed {
                        presses.push((*pos, *button));
                    } else {
                        releases.push((*pos, *button));
                    }
                }
            }
            (presses, releases, i.pointer.latest_pos())
        });
        let flipped = self.settings.flipped;
        let square = |pos| board_view::square_at(board, pos, flipped);
        let Some(draft) = self.draft.as_mut() else {
            return;
        };
        self.board.drag_pos = if self.board.drag.is_some() || self.palette_drag.is_some() {
            pointer
        } else {
            None
        };
        for (pos, button) in presses {
            match (button, board_view::palette_piece_at(palette, pos)) {
                (egui::PointerButton::Primary, Some(piece)) => self.palette_drag = Some(piece),
                (egui::PointerButton::Primary, None) => {
                    let Some(sq) = square(pos) else {
                        continue;
                    };
                    if let Some(from) = self.board.selected.take() {
                        if from != sq {
                            if let Some(piece) = draft.board.remove_piece_at(from) {
                                draft.board.set_piece_at(sq, piece);
                            }
                            continue;
                        }
                    }
                    self.board.drag = draft.board.piece_at(sq).is_some().then_some(sq);
                }
                (egui::PointerButton::Secondary, _) => {
                    if let Some(sq) = square(pos) {
                        draft.board.discard_piece_at(sq);
                        self.board.selected = None;
                    }
                }
                _ => {}
            }
        }
        for (pos, button) in releases {
            if button != egui::PointerButton::Primary {
                continue;
            }
            let target = square(pos);
            if let Some(piece) = self.palette_drag.take() {
                if let Some(sq) = target {
                    self.board.selected = None;
                    draft.board.set_piece_at(sq, piece);
                }
            } else if let Some(from) = self.board.drag.take() {
                match target {
                    Some(to) if to != from => {
                        self.board.selected = None;
                        if let Some(piece) = draft.board.remove_piece_at(from) {
                            draft.board.set_piece_at(to, piece);
                        }
                    }
                    _ => self.board.selected = Some(from),
                }
            }
        }
    }
    pub(crate) fn finish_promotion(&mut self, mv: Move) {
        self.board.pending_promotion = None;
        if self.human_turn() {
            self.play(mv);
        }
    }
    pub(crate) fn new_game(&mut self) {
        self.confirm_new_game = None;
        self.archive_current_game();
        self.game = Game::new();
        self.info = None;
        self.selected_chart_game = None;
        self.pgn_editing = false;
        self.reset_game_state();
        self.sync_inputs_from_game();
        if let Some(engine) = self.engine.as_mut() {
            engine.new_game();
        }
        self.sync_engine();
    }
    pub(crate) fn can_undo(&self) -> bool {
        let ply = self.game.ply();
        ply > 0 && !(ply == 1 && self.settings.side == Side::Black)
    }
    pub(crate) fn undo(&mut self) {
        if !self.can_undo() {
            return;
        }
        self.game.undo(1);
        if self.settings.side != Side::Both && self.engine_turn() && self.game.ply() > 0 {
            self.game.undo(1);
        }
        self.pgn_editing = false;
        self.reset_game_state();
        self.sync_inputs_from_game();
        self.sync_engine();
    }
    pub(crate) fn load_fen(&mut self, fen: &str) {
        match Game::from_fen(fen) {
            Ok(game) => {
                self.archive_current_game();
                self.game = game;
                self.info = None;
                self.selected_chart_game = None;
                self.pgn_editing = false;
                self.reset_game_state();
                self.sync_inputs_from_game();
                self.sync_engine();
            }
            Err(reason) => self.notify(format!(
                "{}{reason}",
                self.tr("载入失败：", "Could not load: ")
            )),
        }
    }
    pub(crate) fn settings_changed(&mut self) {
        self.sync_engine();
    }
    pub(crate) fn choose_side(&mut self, side: Side) {
        self.settings.side = side;
        if side != Side::Both {
            self.settings.flipped = side == Side::Black;
        }
        self.board.selected = None;
        self.settings_changed();
    }
    #[cfg(test)]
    pub(crate) fn is_engine_ready(&self) -> bool {
        matches!(self.engine_state, EngineState::Ready { .. })
    }
    #[cfg(test)]
    pub(crate) fn engine_failure(&self) -> Option<String> {
        match &self.engine_state {
            EngineState::Failed { reason } => Some(reason.clone()),
            _ => None,
        }
    }
    #[cfg(test)]
    pub(crate) fn ply(&self) -> usize {
        self.game.ply()
    }
    #[cfg(test)]
    pub(crate) fn quit_engine(&mut self) {
        if let Some(engine) = self.engine.as_mut() {
            engine.quit();
        }
    }
}
#[cfg(test)]
#[path = "app_tests.rs"]
mod engine_tests;
#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Pos2, Rect};
    #[test]
    fn engine_scores_are_converted_to_white_point_of_view() {
        let cp = |cp| SearchInfo {
            cp: Some(cp),
            ..Default::default()
        };
        assert_eq!(
            to_white_eval(&cp(35), Color::White),
            Some(Eval::Pawns(0.35))
        );
        assert_eq!(
            to_white_eval(&cp(35), Color::Black),
            Some(Eval::Pawns(-0.35))
        );
        let mate = SearchInfo {
            mate: Some(3),
            ..Default::default()
        };
        assert_eq!(to_white_eval(&mate, Color::Black), Some(Eval::Mate(-3)));
        assert_eq!(to_white_eval(&SearchInfo::default(), Color::White), None);
    }
    #[test]
    fn strength_is_locked_full_in_analysis_and_setup_modes() {
        let mut app = App::new(Some("Z:/no/such/stockfish.exe".to_owned()));
        assert_eq!(app.settings.elo, 1500);
        assert!(!app.strength_locked_full());
        assert_eq!(app.play_settings().elo, Some(1500));
        assert_eq!(app.analysis_settings().elo, None);

        app.choose_side(Side::Black);
        assert!(!app.strength_locked_full());
        assert_eq!(app.play_settings().elo, Some(1500));
        assert_eq!(app.analysis_settings().elo, None);

        app.choose_side(Side::Both);
        assert!(app.strength_locked_full());
        assert_eq!(app.play_settings().elo, None);
        assert_eq!(app.analysis_settings().elo, None);
        assert_eq!(app.settings.elo, 1500);

        app.choose_side(Side::White);
        assert!(!app.strength_locked_full());
        assert_eq!(app.play_settings().elo, Some(1500));
        assert_eq!(app.analysis_settings().elo, None);

        app.enter_setup();
        assert!(app.strength_locked_full());
        assert_eq!(app.play_settings().elo, None);
        assert_eq!(app.analysis_settings().elo, None);

        app.cancel_setup();
        assert!(!app.strength_locked_full());
        assert_eq!(app.play_settings().elo, Some(1500));
        assert_eq!(app.analysis_settings().elo, None);

        app.settings.elo = MAX_ELO;
        assert_eq!(app.play_settings().elo, None);
        assert_eq!(app.analysis_settings().elo, None);
    }
    #[test]
    fn pgn_input_auto_updates_preserves_evals_and_archives_history() {
        let mut app = App::new(Some("Z:/no/such/stockfish.exe".to_owned()));
        app.pgn_input = "1. e4 e5".to_owned();
        app.apply_pgn_input(false);
        assert_eq!(app.game.sans(), ["e4", "e5"]);
        assert!(app.pgn_error.is_none());

        app.game.set_eval(0, Eval::Pawns(0.25), true);
        app.game.set_eval(1, Eval::Pawns(0.35), true);
        app.game.set_eval(2, Eval::Pawns(0.15), true);
        let gen_before = app.game_gen;

        // No-op trailing whitespace / incomplete move number
        app.pgn_input = "1. e4 e5 2. ".to_owned();
        app.apply_pgn_input(false);
        assert_eq!(app.game.sans(), ["e4", "e5"]);
        assert_eq!(app.game_gen, gen_before);
        assert!(app.pgn_error.is_none());

        // Partial invalid token must not wipe the current game
        app.pgn_input = "1. e4 e5 2. N".to_owned();
        app.apply_pgn_input(false);
        assert_eq!(app.game.sans(), ["e4", "e5"]);
        assert!(app.pgn_error.is_some());

        // Extending prefix preserves previous evals
        app.pgn_input = "1. e4 e5 2. Nf3".to_owned();
        app.apply_pgn_input(false);
        assert_eq!(app.game.sans(), ["e4", "e5", "Nf3"]);
        assert!(app.pgn_error.is_none());
        assert_eq!(app.game.evals[0], Some(Eval::Pawns(0.25)));
        assert_eq!(app.game.evals[2], Some(Eval::Pawns(0.15)));
        assert_eq!(app.game.evals[3], None);
        assert!(app.history.is_empty());

        // Truncating preserves prefix evals
        app.pgn_input = "1. e4".to_owned();
        app.apply_pgn_input(false);
        assert_eq!(app.game.sans(), ["e4"]);
        assert_eq!(app.game.evals[1], Some(Eval::Pawns(0.35)));

        // Re-extend then paste empty -> must NOT wipe current game
        app.pgn_input = "1. e4 e5 2. Nf3".to_owned();
        app.apply_pgn_input(true);
        app.pgn_input = "   ".to_owned();
        app.apply_pgn_input(false);
        assert_eq!(app.game.sans(), ["e4", "e5", "Nf3"]);
        assert!(app.pgn_error.is_none());

        // Loading a distinct game archives the previous one
        app.pgn_input = "1. d4 d5 2. c4".to_owned();
        app.apply_pgn_input(true);
        assert_eq!(app.game.sans(), ["d4", "d5", "c4"]);
        assert_eq!(app.history.len(), 1);
        assert_eq!(app.history[0].game.sans(), ["e4", "e5", "Nf3"]);

        // Loading archived game back restores it and archives the current one
        app.load_history_game(0);
        assert_eq!(app.game.sans(), ["e4", "e5", "Nf3"]);
        assert_eq!(app.history.len(), 2);
        assert_eq!(app.history[1].game.sans(), ["d4", "d5", "c4"]);
    }
    #[test]
    fn undo_and_different_move_does_not_leak_previous_branch_info() {
        let mut app = App::new(Some("Z:/no/such/stockfish.exe".to_owned()));
        app.choose_side(Side::Both);
        let e4 = app.game.move_from_uci("e2e4").unwrap();
        app.play(e4);
        app.info = Some((
            app.game_gen,
            1,
            SearchInfo {
                depth: 22,
                cp: Some(30),
                time_ms: 2000,
                pv: vec!["e7e5".into()],
                ..Default::default()
            },
        ));
        assert!(app.live_info().is_some());

        app.undo();
        assert!(app.live_info().is_none());
        let d4 = app.game.move_from_uci("d2d4").unwrap();
        app.play(d4);
        assert_eq!(app.ply(), 1);
        assert!(
            app.live_info().is_none(),
            "stale analysis from previous branch must not appear on a different move"
        );
    }
    #[test]
    fn analyse_bestmove_reconciles_bound_pv_and_time() {
        let mut app = App::new(Some("Z:/no/such/stockfish.exe".to_owned()));
        app.choose_side(Side::Both);
        app.load_fen("2b5/1r6/2kBp1p1/p2pP1P1/2pP4/1pP3K1/1R3P2/8 b - - 0 1");
        let turn = app.game.turn();
        assert_eq!(turn, Color::Black);

        // Simulate wac_230: exact depth 19 at 1661ms for c6b5, then bound depth 20 at 2001ms for b7h7
        let exact = SearchInfo {
            depth: 19,
            seldepth: 30,
            cp: Some(105),
            nodes: 7_000_000,
            nps: 4_200_000,
            time_ms: 1661,
            pv: vec!["c6b5".into(), "b2b1".into()],
            ..Default::default()
        };
        app.game.set_eval(0, to_white_eval(&exact, turn).unwrap(), true);
        app.info = Some((app.game_gen, 0, exact));

        let bound = SearchInfo {
            depth: 20,
            seldepth: 34,
            cp: Some(65),
            nodes: 8_900_000,
            nps: 4_450_000,
            time_ms: 2001,
            pv: vec!["b7h7".into(), "b2b1".into()],
            ..Default::default()
        };
        app.reconcile_analysis_finish(0, 2000, 2002, Some("b7h7".into()), Some(bound));
        let updated = app.live_info().expect("reconciled info should exist");
        assert_eq!(updated.depth, 20);
        assert!(updated.time_ms >= 2000);
        assert_eq!(updated.pv[0], "b7h7");
        assert_eq!(app.game.evals[0], Some(Eval::Pawns(-0.65)));

        // Same-move newer bound preserves exact cp while updating depth and time_ms
        let same_move_bound = SearchInfo {
            depth: 21,
            seldepth: 36,
            cp: Some(99),
            nodes: 9_500_000,
            nps: 4_500_000,
            time_ms: 2005,
            pv: vec!["b7h7".into(), "b2b1".into(), "h7b7".into()],
            ..Default::default()
        };
        // Set an exact cp first so we confirm it's preserved
        app.info.as_mut().unwrap().2.cp = Some(62);
        app.reconcile_analysis_finish(0, 2000, 2005, Some("b7h7".into()), Some(same_move_bound));
        let merged = app.live_info().unwrap();
        assert_eq!(merged.depth, 21);
        assert_eq!(merged.time_ms, 2005);
        assert_eq!(merged.cp, Some(62));
        assert_eq!(merged.pv.len(), 3);
    }
    #[test]
    fn palette_cells_map_back_to_pieces() {
        let palette = Rect::from_min_size(Pos2::new(10.0, 20.0), board_view::PALETTE_SIZE);
        for (index, piece) in board_view::PALETTE.iter().enumerate() {
            let cell = board_view::palette_cell(palette, index);
            assert_eq!(
                palette.contains(cell.min) && palette.contains(cell.max),
                true
            );
            assert_eq!(
                board_view::palette_piece_at(palette, cell.center()),
                Some(*piece)
            );
        }
        assert_eq!(
            board_view::palette_piece_at(palette, Pos2::new(9.0, 30.0)),
            None
        );
        assert_eq!(
            board_view::palette_piece_at(palette, palette.right_bottom() + egui::vec2(1.0, 1.0)),
            None
        );
    }
    #[test]
    fn mouse_position_maps_to_board_squares() {
        let board = Rect::from_min_size(Pos2::new(100.0, 50.0), egui::vec2(400.0, 400.0));
        let square_rect = |sq: Square, flipped: bool| board_view::square_rect(board, sq, flipped);
        let center = |sq: Square| square_rect(sq, false).center();
        assert_eq!(
            board_view::square_at(board, center(Square::A1), false),
            Some(Square::A1)
        );
        assert_eq!(
            board_view::square_at(board, center(Square::H8), false),
            Some(Square::H8)
        );
        assert_eq!(
            board_view::square_at(board, center(Square::E4), false),
            Some(Square::E4)
        );
        let flipped_a1 = square_rect(Square::A1, true);
        assert_eq!(flipped_a1.min.x, board.right() - 50.0);
        assert_eq!(flipped_a1.min.y, board.top());
        assert_eq!(
            board_view::square_at(board, flipped_a1.center(), true),
            Some(Square::A1)
        );
        assert_eq!(
            board_view::square_at(board, Pos2::new(99.0, 200.0), false),
            None
        );
        assert_eq!(
            board_view::square_at(board, board.right_bottom(), false),
            Some(Square::H1)
        );
        for index in 0..64 {
            let sq = Square::new(index);
            assert_eq!(board_view::square_at(board, center(sq), false), Some(sq));
            assert_eq!(
                board_view::square_at(board, square_rect(sq, true).center(), true),
                Some(sq)
            );
        }
    }
}
