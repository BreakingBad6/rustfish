use shakmaty::{
    fen::Fen,
    san::{San, SanPlus},
    uci::UciMove,
    Bitboard, Board, CastlingMode, Chess, Color, EnPassantMode, File, FromSetup, KnownOutcome,
    Move, MoveList, Outcome, Piece, Position, PositionError, Role, Setup, Square,
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameResult {
    Checkmate { winner: Color },
    Stalemate,
    InsufficientMaterial,
    FiftyMoves,
    ThreefoldRepetition,
}
impl GameResult {
    pub fn pgn_result(&self) -> &'static str {
        match self {
            GameResult::Checkmate {
                winner: Color::White,
            } => "1-0",
            GameResult::Checkmate {
                winner: Color::Black,
            } => "0-1",
            _ => "1/2-1/2",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Eval {
    Pawns(f32),
    Mate(i32),
    Checkmate(Color),
}
pub const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
fn position_key(pos: &Chess) -> String {
    let fen = Fen::from_position(pos, EnPassantMode::PseudoLegal).to_string();
    fen.split_whitespace().take(4).collect::<Vec<_>>().join(" ")
}
pub fn landing(mv: &Move) -> Square {
    match mv {
        Move::Castle { king, rook } => {
            let file = if rook > king { File::G } else { File::C };
            Square::from_coords(file, king.rank())
        }
        _ => mv.to(),
    }
}
#[derive(Clone)]
pub struct Game {
    start: Chess,
    positions: Vec<Chess>,
    moves: Vec<Move>,
    sans: Vec<String>,
    keys: Vec<String>,
    pub evals: Vec<Option<Eval>>,
    pub eval_full: Vec<bool>,
}
impl Game {
    pub fn new() -> Game {
        Game::from_fen(START_FEN).unwrap()
    }
    pub fn from_fen(fen: &str) -> Result<Game, String> {
        let setup = fen
            .trim()
            .parse::<Fen>()
            .map_err(|e| format!("invalid FEN: {e}"))?
            .into_setup();
        Game::from_setup(setup).map_err(|e| e.to_string())
    }
    pub fn from_board(board: Board, turn: Color) -> Result<Game, PositionError<Chess>> {
        let mut castling_rights = Bitboard::EMPTY;
        for (color, king, rooks) in [
            (Color::White, Square::E1, [Square::H1, Square::A1]),
            (Color::Black, Square::E8, [Square::H8, Square::A8]),
        ] {
            for rook in rooks {
                if board.piece_at(king)
                    == Some(Piece {
                        color,
                        role: Role::King,
                    })
                    && board.piece_at(rook)
                        == Some(Piece {
                            color,
                            role: Role::Rook,
                        })
                {
                    castling_rights |= Bitboard::from_square(rook);
                }
            }
        }
        Game::from_setup(Setup {
            board,
            turn,
            castling_rights,
            ep_square: None,
            ..Setup::default()
        })
    }
    fn from_setup(setup: Setup) -> Result<Game, PositionError<Chess>> {
        Chess::from_setup(setup, CastlingMode::Standard)
            .or_else(|error| error.ignore_impossible_check())
            .map(Game::from_position)
    }
    fn outcome_eval(pos: &Chess) -> Option<Eval> {
        match pos.outcome() {
            Outcome::Known(KnownOutcome::Decisive { winner }) => Some(Eval::Checkmate(winner)),
            Outcome::Known(KnownOutcome::Draw) => Some(Eval::Pawns(0.0)),
            Outcome::Unknown => None,
        }
    }
    fn from_position(start: Chess) -> Game {
        let key = position_key(&start);
        let terminal = Self::outcome_eval(&start);
        Game {
            start: start.clone(),
            positions: vec![start],
            moves: Vec::new(),
            sans: Vec::new(),
            keys: vec![key],
            evals: vec![terminal],
            eval_full: vec![terminal.is_some()],
        }
    }
    pub fn from_pgn(input: &str) -> Result<Game, String> {
        Game::from_pgn_with_default_fen(input, None)
    }
    pub fn from_pgn_with_default_fen(
        input: &str,
        default_fen: Option<&str>,
    ) -> Result<Game, String> {
        let trimmed = input.trim_start_matches('\u{feff}').trim();
        if !trimmed.contains('[') {
            if let Ok(game) = Game::from_fen(trimmed) {
                return Ok(game);
            }
        }
        let (fen_tag, tokens) = scan_pgn(trimmed);
        let mut game = match fen_tag.as_deref().or(default_fen) {
            Some(fen) => Game::from_fen(fen)?,
            None => Game::new(),
        };
        for token in &tokens {
            if matches!(
                token.as_str(),
                "1-0" | "0-1" | "1/2-1/2" | "½-½" | "*"
            ) {
                break;
            }
            if token.starts_with('$') || token == "e.p." {
                continue;
            }
            let d_end = token
                .bytes()
                .position(|b| !b.is_ascii_digit())
                .unwrap_or(token.len());
            let rest = &token[d_end..];
            if rest.is_empty() {
                continue;
            }
            let raw_move = if rest.starts_with('.') || rest.starts_with('…') {
                let stripped = rest.trim_start_matches(['.', '…']);
                if stripped.is_empty() {
                    continue;
                }
                stripped
            } else {
                token.as_str()
            };
            let norm = normalize_move_token(raw_move);
            if norm.is_empty() {
                continue;
            }
            let pos = game.current();
            let mv = parse_san_or_uci(pos, &norm)
                .ok_or_else(|| format!("invalid move: {token}"))?;
            game.play(mv);
        }
        Ok(game)
    }
    pub fn current(&self) -> &Chess {
        self.positions.last().unwrap()
    }
    pub fn position_at(&self, ply: usize) -> &Chess {
        &self.positions[ply.min(self.ply())]
    }
    pub fn ply(&self) -> usize {
        self.moves.len()
    }
    pub fn turn(&self) -> Color {
        self.current().turn()
    }
    #[cfg(test)]
    pub fn sans(&self) -> &[String] {
        &self.sans
    }
    pub fn moves(&self) -> &[Move] {
        &self.moves
    }
    pub fn start_fen(&self) -> String {
        Fen::from_position(&self.start, EnPassantMode::PseudoLegal).to_string()
    }
    pub fn last_move_at(&self, ply: usize) -> Option<Move> {
        if ply == 0 {
            None
        } else {
            self.moves.get(ply - 1).copied()
        }
    }
    pub fn terminal_eval_at(&self, ply: usize) -> Option<Eval> {
        Self::outcome_eval(self.position_at(ply))
    }
    pub fn set_eval(&mut self, ply: usize, eval: Eval, full_strength: bool) {
        if ply >= self.evals.len() {
            return;
        }
        if !full_strength && self.eval_full[ply] {
            return;
        }
        self.evals[ply] = Some(eval);
        if full_strength {
            self.eval_full[ply] = true;
        }
    }
    pub fn mark_eval_full(&mut self, ply: usize) {
        if ply < self.eval_full.len() && self.evals[ply].is_some() {
            self.eval_full[ply] = true;
        }
    }
    pub fn preserve_evals_from(&mut self, previous: &Game) {
        if self.start_fen() != previous.start_fen() {
            return;
        }
        let common = self
            .moves
            .iter()
            .zip(&previous.moves)
            .take_while(|(a, b)| a == b)
            .count();
        for i in 0..=common {
            if self.evals[i].is_none() || (previous.eval_full[i] && !self.eval_full[i]) {
                self.evals[i] = previous.evals[i];
                self.eval_full[i] = previous.eval_full[i];
            }
        }
    }
    pub fn legal_moves(&self) -> MoveList {
        self.current().legal_moves()
    }
    pub fn result(&self) -> Option<GameResult> {
        let pos = self.current();
        match pos.outcome() {
            Outcome::Known(KnownOutcome::Decisive { winner }) => {
                return Some(GameResult::Checkmate { winner });
            }
            Outcome::Known(KnownOutcome::Draw) => {
                return Some(if pos.is_insufficient_material() {
                    GameResult::InsufficientMaterial
                } else {
                    GameResult::Stalemate
                });
            }
            Outcome::Unknown => {}
        }
        if pos.halfmoves() >= 100 {
            return Some(GameResult::FiftyMoves);
        }
        let ply = self.ply();
        let oldest = ply.saturating_sub(pos.halfmoves() as usize);
        let key = self.keys[ply].as_str();
        let mut repetitions = 0;
        let mut i = ply;
        loop {
            if self.keys[i] == key {
                repetitions += 1;
            }
            if i < oldest + 2 {
                break;
            }
            i -= 2;
        }
        if repetitions >= 3 {
            return Some(GameResult::ThreefoldRepetition);
        }
        None
    }
    pub fn play(&mut self, mv: Move) {
        let mut next = self.current().clone();
        let san = SanPlus::from_move_and_play_unchecked(&mut next, mv).to_string();
        let terminal = Self::outcome_eval(&next);
        self.keys.push(position_key(&next));
        self.positions.push(next);
        self.moves.push(mv);
        self.sans.push(san);
        self.evals.push(terminal);
        self.eval_full.push(terminal.is_some());
    }
    pub fn undo(&mut self, count: usize) {
        for _ in 0..count {
            self.positions.pop();
            self.moves.pop();
            self.sans.pop();
            self.keys.pop();
            self.evals.pop();
            self.eval_full.pop();
        }
    }
    pub fn move_from_uci(&self, uci: &str) -> Option<Move> {
        uci.parse::<UciMove>().ok()?.to_move(self.current()).ok()
    }
    #[cfg(test)]
    pub fn position_command(&self) -> String {
        self.position_command_at(self.ply())
    }
    pub fn position_command_at(&self, ply: usize) -> String {
        let mut command = format!("fen {}", self.start_fen());
        let end = ply.min(self.moves.len());
        if end > 0 {
            command.push_str(" moves");
            for mv in &self.moves[..end] {
                command.push(' ');
                command.push_str(&mv.to_uci(CastlingMode::Standard).to_string());
            }
        }
        command
    }
    pub fn fen(&self) -> String {
        Fen::from_position(self.current(), EnPassantMode::PseudoLegal).to_string()
    }
    pub fn move_label(&self, ply: usize) -> String {
        if ply == 0 || ply > self.sans.len() {
            return String::new();
        }
        let idx = ply - 1;
        let start_fullmove = self.start.fullmoves().get();
        let start_white = self.start.turn() == Color::White;
        let is_white = if start_white {
            idx % 2 == 0
        } else {
            idx % 2 == 1
        };
        let fullmove = start_fullmove
            + if start_white {
                idx as u32 / 2
            } else {
                (idx as u32 + 1) / 2
            };
        if is_white {
            format!("{fullmove}. {}", self.sans[idx])
        } else {
            format!("{fullmove}... {}", self.sans[idx])
        }
    }
    pub fn pgn(&self, result: &str) -> String {
        let mut fullmove = self.start.fullmoves().get();
        let mut white_to_move = self.start.turn() == Color::White;
        let mut pgn = String::new();
        for san in &self.sans {
            if white_to_move {
                pgn.push_str(&format!("{fullmove}. "));
            } else if pgn.is_empty() {
                pgn.push_str(&format!("{fullmove}... "));
            }
            pgn.push_str(san);
            pgn.push(' ');
            if !white_to_move {
                fullmove += 1;
            }
            white_to_move = !white_to_move;
        }
        pgn.push_str(result);
        pgn
    }
    pub fn pgn_with_header(&self, result: &str) -> String {
        let start_fen = self.start_fen();
        if start_fen == START_FEN {
            self.pgn(result)
        } else {
            format!("[FEN \"{start_fen}\"]\n{}", self.pgn(result))
        }
    }
    pub fn moves_between(&self, sq1: Square, sq2: Square) -> Vec<Move> {
        self.legal_moves()
            .iter()
            .filter(|mv| mv.from() == Some(sq1) && landing(mv) == sq2)
            .copied()
            .collect()
    }
}
fn scan_pgn(input: &str) -> (Option<String>, Vec<String>) {
    let mut chars = input.chars().peekable();
    let mut fen_tag = None;
    let mut tokens = Vec::new();
    while let Some(ch) = chars.next() {
        if ch.is_whitespace() {
            continue;
        }
        match ch {
            '[' => {
                let mut content = String::new();
                let mut in_quotes = false;
                let mut escaped = false;
                while let Some(c) = chars.next() {
                    if in_quotes {
                        if escaped {
                            escaped = false;
                            content.push(c);
                        } else if c == '\\' {
                            escaped = true;
                            content.push(c);
                        } else {
                            if c == '"' {
                                in_quotes = false;
                            }
                            content.push(c);
                        }
                    } else if c == '"' {
                        in_quotes = true;
                        content.push(c);
                    } else if c == ']' {
                        break;
                    } else {
                        content.push(c);
                    }
                }
                if let Some((name, value)) = parse_pgn_tag(&content) {
                    if name == "FEN" {
                        fen_tag = Some(value);
                    }
                }
            }
            '{' => {
                for c in chars.by_ref() {
                    if c == '}' {
                        break;
                    }
                }
            }
            ';' => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            '(' => {
                let mut depth = 1usize;
                while let Some(c) = chars.next() {
                    match c {
                        '{' => {
                            for cc in chars.by_ref() {
                                if cc == '}' {
                                    break;
                                }
                            }
                        }
                        ';' => {
                            for cc in chars.by_ref() {
                                if cc == '\n' {
                                    break;
                                }
                            }
                        }
                        '"' => {
                            let mut escaped = false;
                            for cc in chars.by_ref() {
                                if escaped {
                                    escaped = false;
                                } else if cc == '\\' {
                                    escaped = true;
                                } else if cc == '"' {
                                    break;
                                }
                            }
                        }
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                }
            }
            ']' | '}' | ')' => continue,
            _ => {
                let mut token = String::new();
                token.push(ch);
                while let Some(&next) = chars.peek() {
                    if next.is_whitespace()
                        || matches!(next, '[' | ']' | '{' | '}' | '(' | ')' | ';')
                    {
                        break;
                    }
                    token.push(chars.next().unwrap());
                }
                tokens.push(token);
            }
        }
    }
    (fen_tag, tokens)
}
fn parse_pgn_tag(content: &str) -> Option<(String, String)> {
    let trimmed = content.trim();
    let name_end = trimmed.find(char::is_whitespace)?;
    let name = &trimmed[..name_end];
    let rest = trimmed[name_end..].trim_start();
    let mut chars = rest.chars();
    if chars.next()? != '"' {
        return None;
    }
    let mut value = String::new();
    let mut escaped = false;
    for c in chars {
        if escaped {
            value.push(c);
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '"' {
            return Some((name.to_owned(), value));
        } else {
            value.push(c);
        }
    }
    None
}
fn normalize_move_token(raw: &str) -> String {
    let trimmed = raw
        .trim_end_matches(['!', '?'])
        .trim_end_matches("e.p.")
        .trim_end_matches(['!', '?']);
    let replaced = trimmed.replace('×', "x").replace(['–', '—'], "-");
    if let Some(rest) = replaced.strip_prefix("0-0-0") {
        format!("O-O-O{rest}")
    } else if let Some(rest) = replaced.strip_prefix("0-0") {
        format!("O-O{rest}")
    } else {
        replaced
    }
}
fn parse_san_or_uci(pos: &Chess, norm: &str) -> Option<Move> {
    if let Some(mv) = San::from_ascii(norm.as_bytes())
        .ok()
        .and_then(|san| san.to_move(pos).ok())
    {
        return Some(mv);
    }
    let core = norm.trim_end_matches(['+', '#']);
    let suffix = &norm[core.len()..];
    if !core.contains('=') && core.len() >= 3 {
        let bytes = core.as_bytes();
        let promo = bytes[bytes.len() - 1];
        let rank = bytes[bytes.len() - 2];
        if matches!(promo, b'Q' | b'R' | b'B' | b'N') && matches!(rank, b'1' | b'8') {
            let fixed = format!(
                "{}={}{}",
                &core[..core.len() - 1],
                promo as char,
                suffix
            );
            if let Some(mv) = San::from_ascii(fixed.as_bytes())
                .ok()
                .and_then(|san| san.to_move(pos).ok())
            {
                return Some(mv);
            }
        }
    }
    norm.to_ascii_lowercase()
        .parse::<UciMove>()
        .ok()?
        .to_move(pos)
        .ok()
}
#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::{Role, Square};
    fn game_from_uci(moves: &[&str]) -> Game {
        let mut game = Game::new();
        for uci in moves {
            let legal = game
                .legal_moves()
                .iter()
                .map(|mv| mv.to_uci(CastlingMode::Standard).to_string())
                .collect::<Vec<_>>()
                .join(" ");
            let mv = game.move_from_uci(uci).unwrap_or_else(|| {
                panic!(
                    "{uci} 应该是合法着法；当前局面 {}，合法着法：{legal}",
                    game.fen()
                )
            });
            game.play(mv);
        }
        game
    }
    #[test]
    fn start_position() {
        let game = Game::new();
        assert_eq!(game.ply(), 0);
        assert_eq!(game.turn(), Color::White);
        assert_eq!(game.legal_moves().len(), 20);
        assert!(game.result().is_none());
        assert_eq!(
            game.position_command(),
            "fen rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
        );
        assert_eq!(game.pgn("*"), "*");
    }
    #[test]
    fn moves_are_recorded_in_san_and_uci() {
        let mut game = game_from_uci(&[
            "e2e4", "e7e5", "g1f3", "b8c6", "f1b5", "a7a6", "b5c6", "d7c6",
        ]);
        assert_eq!(game.ply(), 8);
        assert_eq!(
            game.sans(),
            ["e4", "e5", "Nf3", "Nc6", "Bb5", "a6", "Bxc6", "dxc6"]
        );
        assert_eq!(game.turn(), Color::White);
        assert_eq!(
            game.position_command(),
            "fen rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1 moves e2e4 e7e5 g1f3 b8c6 f1b5 a7a6 b5c6 d7c6"
        );
        assert_eq!(
            game.pgn("*"),
            "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Bxc6 dxc6 *"
        );
        assert_eq!(
            game.fen(),
            "r1bqkbnr/1pp2ppp/p1p5/4p3/4P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 0 5"
        );
        game.undo(3);
        assert_eq!(game.ply(), 5);
        assert_eq!(
            game.fen(),
            "r1bqkbnr/pppp1ppp/2n5/1B2p3/4P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 3 3"
        );
        assert!(game.move_from_uci("e2e4").is_none());
        assert!(game.move_from_uci("a1a1").is_none());
        assert!(game.move_from_uci("zz9").is_none());
    }
    #[test]
    fn castling_promotion_and_fen_roundtrip() {
        let game = game_from_uci(&["e2e4", "e7e5", "g1f3", "f8c5", "f1c4", "b8c6", "e1g1"]);
        assert_eq!(game.sans()[6], "O-O");
        assert_eq!(
            game.moves[6].to_uci(CastlingMode::Standard).to_string(),
            "e1g1"
        );
        let reloaded = Game::from_fen(&game.fen()).expect("FEN 应该能重新载入");
        assert_eq!(reloaded.current().board(), game.current().board());
        assert_eq!(reloaded.turn(), game.turn());
        let promo = Game::from_fen("7k/P7/8/8/8/8/8/K7 w - - 0 1").unwrap();
        let promotions = promo.moves_between(Square::A7, Square::A8);
        assert_eq!(promotions.len(), 4);
        assert!(promotions.iter().all(|mv| mv.is_promotion()));
        let mut promo = promo;
        promo.play(promo.move_from_uci("a7a8q").unwrap());
        assert_eq!(promo.sans(), ["a8=Q+"]);
    }
    #[test]
    fn castling_is_the_king_moving_two_squares() {
        let role_at = |game: &Game, sq| game.current().board().piece_at(sq).map(|piece| piece.role);
        let mut game = game_from_uci(&["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "g8f6"]);
        assert!(game.moves_between(Square::E1, Square::H1).is_empty());
        let kingside = game.moves_between(Square::E1, Square::G1);
        assert_eq!(kingside.len(), 1);
        game.play(kingside[0]);
        assert_eq!(game.sans()[6], "O-O");
        assert_eq!(role_at(&game, Square::G1), Some(Role::King));
        assert_eq!(role_at(&game, Square::F1), Some(Role::Rook));
        assert_eq!(role_at(&game, Square::H1), None);
        let mut game = game_from_uci(&[
            "d2d4", "d7d5", "b1c3", "b8c6", "c1f4", "c8f5", "d1d2", "d8d7",
        ]);
        assert!(game.moves_between(Square::E1, Square::A1).is_empty());
        let queenside = game.moves_between(Square::E1, Square::C1);
        assert_eq!(queenside.len(), 1);
        game.play(queenside[0]);
        assert_eq!(game.sans()[8], "O-O-O");
        assert_eq!(role_at(&game, Square::C1), Some(Role::King));
        assert_eq!(role_at(&game, Square::D1), Some(Role::Rook));
    }
    #[test]
    fn a_position_built_by_hand_becomes_a_game() {
        let fen = |board: Board| Game::from_board(board, Color::White).map(|game| game.fen());
        assert_eq!(fen(Board::default()).unwrap(), START_FEN);
        let mut board = Board::default();
        board.discard_piece_at(Square::A1);
        assert_eq!(
            fen(board).unwrap(),
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/1NBQKBNR w Kkq - 0 1"
        );
        let kinds = |board: Board| Game::from_board(board, Color::White).err().unwrap().kinds();
        let mut board = Board::default();
        board.discard_piece_at(Square::E8);
        assert_eq!(kinds(board), shakmaty::PositionErrorKinds::MISSING_KING);
        let mut board = Board::default();
        board.discard_piece_at(Square::A1);
        board.set_piece_at(
            Square::A1,
            Piece {
                color: Color::White,
                role: Role::Pawn,
            },
        );
        board.discard_piece_at(Square::A2);
        assert_eq!(
            kinds(board),
            shakmaty::PositionErrorKinds::PAWNS_ON_BACKRANK
        );
        let mut board = Board::default();
        board.set_piece_at(
            Square::E4,
            Piece {
                color: Color::White,
                role: Role::Queen,
            },
        );
        assert!(kinds(board).contains(shakmaty::PositionErrorKinds::TOO_MUCH_MATERIAL));
    }
    #[test]
    fn fools_mate_is_checkmate() {
        let game = game_from_uci(&["f2f3", "e7e5", "g2g4", "d8h4"]);
        assert_eq!(
            game.result(),
            Some(GameResult::Checkmate {
                winner: Color::Black
            })
        );
        assert_eq!(game.result().unwrap().pgn_result(), "0-1");
        assert_eq!(game.pgn("0-1"), "1. f3 e5 2. g4 Qh4# 0-1");
    }
    #[test]
    fn stalemate_and_insufficient_material() {
        let mut stalemate = Game::from_fen("7k/8/6K1/8/8/8/8/5Q2 w - - 0 1").unwrap();
        stalemate.play(stalemate.move_from_uci("f1f7").unwrap());
        assert_eq!(stalemate.result(), Some(GameResult::Stalemate));
        let kings = Game::from_fen("8/8/4k3/8/8/3K4/8/8 w - - 0 1").unwrap();
        assert_eq!(kings.result(), Some(GameResult::InsufficientMaterial));
        let pawn = Game::from_fen("8/8/4k3/8/8/3K4/4P3/8 w - - 0 1").unwrap();
        assert_eq!(pawn.result(), None);
    }
    #[test]
    fn threefold_repetition_and_fifty_moves() {
        let mut game = game_from_uci(&[
            "g1f3", "g8f6", "f3g1", "f6g8", "g1f3", "g8f6", "f3g1", "f6g8",
        ]);
        assert_eq!(game.result(), Some(GameResult::ThreefoldRepetition));
        game.undo(2);
        assert_eq!(game.result(), None);
        let game = game_from_uci(&[
            "g1f3", "g8f6", "f3g1", "f6g8", "e2e4", "e7e5", "g1f3", "g8f6",
        ]);
        assert_eq!(game.result(), None);
        let fifty = Game::from_fen("8/8/4k3/8/8/3K4/8/7R w - - 99 70").unwrap();
        assert_eq!(fifty.result(), None);
        let fifty = Game::from_fen("8/8/4k3/8/8/3K4/8/7R w - - 100 70").unwrap();
        assert_eq!(fifty.result(), Some(GameResult::FiftyMoves));
    }
    #[test]
    fn pgn_started_from_black_to_move() {
        let game =
            Game::from_fen("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1").unwrap();
        let mut game = game;
        game.play(game.move_from_uci("e7e5").unwrap());
        assert_eq!(game.pgn("*"), "1... e5 *");
        assert!(game.position_command().starts_with(
            "fen rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1 moves e7e5"
        ));
    }
    #[test]
    fn bad_fens_are_rejected() {
        assert!(Game::from_fen("not a fen").is_err());
        assert!(Game::from_fen("8/8/8/8/8/8/8/8 w - - 0 1").is_err());
        assert!(Game::from_fen("7k/8/6K1/8/8/8/8/7Q w - - 0 1").is_err());
    }
    #[test]
    fn from_pgn_parses_headers_comments_variations_and_notations() {
        let pgn = "\u{feff}[Event \"Test\"]\n[Site \"Here\"]\n1.e4! {king pawn} (1. d4 (1... d5) Nf6) 1... e5 $1 2. Nf3?! Nc6; line comment\n3. Bc4 Bc5 4. 0-0 Nf6 5. d3 d6 1/2-1/2";
        let game = Game::from_pgn(pgn).expect("PGN should parse");
        assert_eq!(
            game.sans(),
            ["e4", "e5", "Nf3", "Nc6", "Bc4", "Bc5", "O-O", "Nf6", "d3", "d6"]
        );
        assert_eq!(game.move_label(1), "1. e4");
        assert_eq!(game.move_label(2), "1... e5");
        assert_eq!(game.move_label(7), "4. O-O");

        let promo_pgn = "[FEN \"7k/P7/8/8/8/8/8/K7 w - - 0 1\"]\n1. a8Q+ *";
        let promo = Game::from_pgn(promo_pgn).expect("promo PGN without = should parse");
        assert_eq!(promo.sans(), ["a8=Q+"]);
        assert!(promo.pgn_with_header("*").starts_with("[FEN \"7k/P7/8/8/8/8/8/K7 w - - 0 1\"]\n"));

        let uci_game = Game::from_pgn("e2e4 e7e5 g1f3").expect("UCI fallback should parse");
        assert_eq!(uci_game.sans(), ["e4", "e5", "Nf3"]);

        let bare_fen = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
        let from_fen = Game::from_pgn(bare_fen).expect("bare FEN should parse");
        assert_eq!(from_fen.turn(), Color::Black);
        assert_eq!(from_fen.ply(), 0);

        let black_start = Game::from_pgn(
            "[FEN \"rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1\"]\n1... e5 2. Nf3 Nc6 0-0",
        );
        assert!(black_start.is_err());
        let black_start_ok = Game::from_pgn(
            "[FEN \"rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1\"]\n1... e5 2. Nf3 Nc6 *",
        )
        .expect("black-to-move PGN should parse");
        assert_eq!(black_start_ok.move_label(1), "1... e5");
        assert_eq!(black_start_ok.move_label(2), "2. Nf3");
        assert_eq!(black_start_ok.move_label(3), "2... Nc6");

        let castles = Game::from_pgn(
            "1. d4 d5 2. Nc3 Nc6 3. Bf4 Bf5 4. Qd2 Qd7 5. 0-0-0 0-0-0 1-0",
        )
        .expect("queenside zero castling should parse");
        assert_eq!(castles.sans()[8], "O-O-O");
        assert_eq!(castles.sans()[9], "O-O-O");

        assert!(Game::from_pgn("1. e4 e5 2. InvalidMove").is_err());
    }
    #[test]
    fn preserve_evals_keeps_common_prefix_and_full_strength() {
        let mut prev = Game::from_pgn("1. e4 e5 2. Nf3").unwrap();
        prev.set_eval(0, Eval::Pawns(0.2), true);
        prev.set_eval(1, Eval::Pawns(0.3), false);
        prev.set_eval(2, Eval::Pawns(0.1), true);
        prev.set_eval(3, Eval::Pawns(0.4), true);

        let mut next = Game::from_pgn("1. e4 e5 2. Bc4").unwrap();
        next.set_eval(0, Eval::Pawns(0.9), false);
        next.set_eval(1, Eval::Pawns(0.5), false);
        next.preserve_evals_from(&prev);

        assert_eq!(next.evals[0], Some(Eval::Pawns(0.2)));
        assert!(next.eval_full[0]);
        assert_eq!(next.evals[1], Some(Eval::Pawns(0.5)));
        assert!(!next.eval_full[1]);
        assert_eq!(next.evals[2], Some(Eval::Pawns(0.1)));
        assert!(next.eval_full[2]);
        assert_eq!(next.evals[3], None);

        // Full-strength eval must not be overwritten by limited-Elo eval
        next.set_eval(0, Eval::Pawns(-1.0), false);
        assert_eq!(next.evals[0], Some(Eval::Pawns(0.2)));

        // Terminal eval is recorded automatically
        let mate = Game::from_pgn("1. f3 e5 2. g4 Qh4#").unwrap();
        assert_eq!(mate.evals[4], Some(Eval::Checkmate(Color::Black)));
        assert!(mate.eval_full[4]);
    }
}
