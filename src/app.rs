use crate::board_view::{self, BoardColors, BoardView, Theme};
use crate::game::{landing, Eval, Game};
use crate::pieces::PieceSet;
use crate::uci::{Engine, EngineEvent, EngineSettings, SearchInfo};
use egui::Rect;
use shakmaty::{Board, Color, Move, MoveList, Piece, Position, PositionErrorKinds, Square};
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
#[derive(Clone, Copy, PartialEq, Eq)]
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
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SearchSpec {
    ply: usize,
    kind: SearchKind,
    settings: EngineSettings,
    move_time_ms: u64,
}
#[derive(Clone, Copy)]
struct ActiveSearch {
    id: u64,
    spec: SearchSpec,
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
    pub(crate) flipped: bool,
    pub(crate) theme: Theme,
    pub(crate) language: Language,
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
    pub(crate) settings: Settings,
    pub(crate) board: BoardView,
    pub(crate) draft: Option<Draft>,
    pub(crate) draft_error: Option<PositionErrorKinds>,
    pub(crate) palette_drag: Option<Piece>,
    pub(crate) pieces: PieceSet,
    info: Option<(usize, SearchInfo)>,
    active: Option<ActiveSearch>,
    analysis_done: Option<SearchSpec>,
    pub(crate) message: Option<(String, Instant)>,
    pub(crate) confirm_new_game: Option<Instant>,
    pub(crate) fen_input: String,
    pub(crate) fen_dirty: bool,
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
            settings: Settings {
                side: Side::White,
                elo: 1500,
                move_time_ms: 500,
                hints: true,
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
    fn engine_settings(&self) -> EngineSettings {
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
    fn fail_engine(&mut self, reason: String) {
        self.active = None;
        self.info = None;
        self.engine_state = EngineState::Failed { reason };
    }
    fn human_color(&self) -> Option<Color> {
        match self.settings.side {
            Side::White => Some(Color::White),
            Side::Black => Some(Color::Black),
            Side::Both => None,
        }
    }
    pub(crate) fn human_turn(&self) -> bool {
        self.game.result().is_none()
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
        let ply = self.game.ply();
        self.game.evals[ply].or_else(|| ply.checked_sub(1).and_then(|last| self.game.evals[last]))
    }
    pub(crate) fn live_info(&self) -> Option<SearchInfo> {
        if self.draft.is_some() {
            return None;
        }
        self.info
            .as_ref()
            .filter(|(ply, _)| *ply == self.game.ply())
            .map(|(_, info)| info.clone())
    }
    pub(crate) fn is_searching(&self) -> bool {
        self.active.is_some()
    }
    pub(crate) fn active_kind(&self) -> Option<SearchKind> {
        self.active.map(|active| active.spec.kind)
    }
    pub(crate) fn sync_engine(&mut self) {
        if self.engine.as_ref().is_none_or(|engine| !engine.ready) {
            return;
        }
        let ply = self.game.ply();
        let settings = self.engine_settings();
        let move_time_ms = self.settings.move_time_ms;
        let analyse_spec = SearchSpec {
            ply,
            kind: SearchKind::Analyse,
            settings,
            move_time_ms,
        };
        let wanted = if self.draft.is_some() || self.game.result().is_some() {
            None
        } else if self.engine_turn() {
            Some(SearchSpec {
                ply,
                kind: SearchKind::Play,
                settings,
                move_time_ms,
            })
        } else if self.settings.hints && self.analysis_done != Some(analyse_spec) {
            Some(analyse_spec)
        } else {
            None
        };
        if wanted.is_some_and(|spec| self.active.is_some_and(|active| active.spec == spec)) {
            return;
        }
        let position = self.game.position_command();
        let engine = self.engine.as_mut().unwrap();
        engine.set_settings(settings);
        let spec = match wanted {
            Some(spec) => spec,
            None => {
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
        let go = format!("movetime {}", spec.move_time_ms);
        match engine.start_search(&position, &go) {
            Ok(id) => self.active = Some(ActiveSearch { id, spec }),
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
        if active.id != search || active.spec.ply != self.game.ply() {
            return;
        }
        if let Some(eval) = to_white_eval(&info, self.game.turn()) {
            self.game.evals[active.spec.ply] = Some(eval);
        }
        self.info = Some((active.spec.ply, info));
    }
    fn on_best_move(&mut self, search: u64, best: Option<String>) {
        let Some(active) = self.active else {
            return;
        };
        if active.id != search {
            return;
        }
        self.active = None;
        match active.spec.kind {
            SearchKind::Play => {
                if active.spec.ply == self.game.ply() && self.engine_turn() {
                    match best.as_deref().and_then(|uci| self.game.move_from_uci(uci)) {
                        Some(mv) => self.play(mv),
                        None => self.fail_engine("the engine returned an unknown move".to_owned()),
                    }
                } else {
                    self.sync_engine();
                }
            }
            SearchKind::Analyse => {
                self.analysis_done = Some(active.spec);
                self.sync_engine();
            }
        }
    }
    pub(crate) fn retry_engine(&mut self) {
        self.connect_engine();
    }
    fn play(&mut self, mv: Move) {
        self.game.play(mv);
        self.board.selected = None;
        self.board.drag = None;
        self.board.pending_promotion = None;
        self.analysis_done = None;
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
                self.draft = None;
                self.draft_error = None;
                self.game = game;
                self.board = BoardView::default();
                self.palette_drag = None;
                self.info = None;
                self.analysis_done = None;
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
        self.game = Game::new();
        self.board.selected = None;
        self.board.drag = None;
        self.board.pending_promotion = None;
        self.analysis_done = None;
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
        self.board.selected = None;
        self.board.drag = None;
        self.board.pending_promotion = None;
        self.analysis_done = None;
        self.sync_engine();
    }
    pub(crate) fn load_fen(&mut self, fen: &str) {
        match Game::from_fen(fen) {
            Ok(game) => {
                self.game = game;
                self.board.selected = None;
                self.board.drag = None;
                self.board.pending_promotion = None;
                self.analysis_done = None;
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
        assert_eq!(app.engine_settings().elo, Some(1500));

        app.choose_side(Side::Black);
        assert!(!app.strength_locked_full());
        assert_eq!(app.engine_settings().elo, Some(1500));

        app.choose_side(Side::Both);
        assert!(app.strength_locked_full());
        assert_eq!(app.engine_settings().elo, None);
        assert_eq!(app.settings.elo, 1500);

        app.choose_side(Side::White);
        assert!(!app.strength_locked_full());
        assert_eq!(app.engine_settings().elo, Some(1500));

        app.enter_setup();
        assert!(app.strength_locked_full());
        assert_eq!(app.engine_settings().elo, None);

        app.cancel_setup();
        assert!(!app.strength_locked_full());
        assert_eq!(app.engine_settings().elo, Some(1500));

        app.settings.elo = MAX_ELO;
        assert_eq!(app.engine_settings().elo, None);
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
