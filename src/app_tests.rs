use super::*;
use crate::game::GameResult;
use shakmaty::Role;
use std::time::{Duration, Instant};
fn pump_until(app: &mut App, timeout: Duration, done: impl Fn(&App) -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while !done(app) && Instant::now() < deadline {
        app.poll_engine();
        std::thread::sleep(Duration::from_millis(10));
    }
    done(app)
}
fn wait_for_idle(app: &mut App) -> bool {
    pump_until(app, Duration::from_secs(20), |app| !app.is_searching())
}
fn app_with_engine() -> App {
    let engine = std::env::var_os("RUSTFISH_ENGINE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("stockfish")
                .join("stockfish-windows-x86-64-universal.exe")
        });
    let mut app = App::new(Some(engine.display().to_string()));
    assert!(
        pump_until(&mut app, Duration::from_secs(20), App::is_engine_ready),
        "the engine did not start: {:?}",
        app.engine_failure()
    );
    app
}
#[test]
fn engine_replies_to_a_human_move() {
    let mut app = app_with_engine();
    assert!(wait_for_idle(&mut app));
    let analysis = app
        .live_info()
        .expect("the start position should be analysed");
    assert!(analysis.depth >= 1 && analysis.cp.is_some());
    assert_eq!(app.ply(), 0);
    let legal = app.game.legal_moves();
    assert!(app.try_move(Square::E2, Square::E4, &legal));
    assert_eq!(app.game.sans(), ["e4"]);
    assert!(
        app.is_searching(),
        "it is the engine's turn, it should be searching"
    );
    assert!(pump_until(&mut app, Duration::from_secs(20), |app| app
        .ply()
        >= 2));
    assert_eq!(app.ply(), 2);
    assert_eq!(app.game.turn(), Color::White);
    assert_eq!(app.game.sans()[0], "e4");
    let legal = app.game.legal_moves();
    assert!(!app.try_move(Square::E2, Square::E5, &legal));
    assert!(!app.try_move(Square::A1, Square::A8, &legal));
    assert!(
        !app.try_move(Square::E7, Square::E5, &legal),
        "cannot move for the other side"
    );
    assert_eq!(app.ply(), 2);
    assert!(wait_for_idle(&mut app));
    let analysis = app
        .live_info()
        .expect("the current position should be analysed");
    assert!(app.current_eval().is_some());
    assert!(app.game.move_from_uci(&analysis.pv[0]).is_some());
    app.quit_engine();
}
#[test]
fn undo_side_switch_and_new_game() {
    let mut app = app_with_engine();
    let legal = app.game.legal_moves();
    assert!(app.try_move(Square::E2, Square::E4, &legal));
    assert!(pump_until(&mut app, Duration::from_secs(20), |app| app
        .ply()
        >= 2));
    app.undo();
    assert_eq!(app.ply(), 0);
    assert!(!app.can_undo(), "back at the start, nothing left to undo");
    assert!(wait_for_idle(&mut app));
    app.choose_side(Side::Black);
    assert!(app.settings.flipped, "playing black should flip the board");
    assert!(pump_until(&mut app, Duration::from_secs(20), |app| app
        .ply()
        == 1));
    assert_eq!(app.game.turn(), Color::Black);
    assert!(
        !app.can_undo(),
        "undoing the engine's first move is pointless"
    );
    app.new_game();
    assert_eq!(app.ply(), 0);
    assert!(pump_until(&mut app, Duration::from_secs(20), |app| app
        .ply()
        == 1));
    assert_eq!(app.game.sans().len(), 1);
    app.quit_engine();
}
#[test]
fn promotion_game_over_and_hints_off() {
    let mut app = app_with_engine();
    app.settings.hints = false;
    app.settings_changed();
    assert!(wait_for_idle(&mut app));
    assert!(!app.is_searching());
    assert!(app.live_info().is_none(), "no analysis when hints are off");
    app.load_fen("7k/P7/8/8/8/8/8/K7 w - - 0 1");
    let legal = app.game.legal_moves();
    assert!(app.try_move(Square::A7, Square::A8, &legal));
    assert_eq!(app.board.pending_promotion, Some((Square::A7, Square::A8)));
    assert_eq!(
        app.ply(),
        0,
        "nothing is played until the promotion piece is chosen"
    );
    let queen = app
        .game
        .moves_between(Square::A7, Square::A8)
        .into_iter()
        .find(|mv| mv.promotion() == Some(Role::Queen))
        .expect("promoting to a queen should be possible");
    app.finish_promotion(queen);
    assert_eq!(app.ply(), 1);
    assert_eq!(app.game.sans(), ["a8=Q+"]);
    assert!(app.board.pending_promotion.is_none());
    app.load_fen("rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR w KQkq - 1 3");
    assert_eq!(
        app.game.result(),
        Some(GameResult::Checkmate {
            winner: Color::Black
        })
    );
    assert_eq!(
        app.game.result().map(|result| result.pgn_result()),
        Some("0-1")
    );
    let before = app.game.fen();
    app.load_fen("this is not a fen");
    assert_eq!(app.game.fen(), before);
    assert!(app.message.is_some());
    assert!(
        wait_for_idle(&mut app),
        "the game is over, the engine should not search"
    );
    app.quit_engine();
}
#[test]
fn castling_is_done_by_moving_the_king() {
    let mut app = app_with_engine();
    app.choose_side(Side::Both);
    app.settings.hints = false;
    app.settings_changed();
    for uci in ["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "g8f6"] {
        app.play(
            app.game
                .move_from_uci(uci)
                .expect("the move should be legal"),
        );
    }
    let legal = app.game.legal_moves();
    assert!(
        !app.try_move(Square::E1, Square::H1, &legal),
        "clicking the rook must not castle"
    );
    assert_eq!(app.game.sans().len(), 6);
    assert!(app.try_move(Square::E1, Square::G1, &legal));
    assert_eq!(app.game.sans()[6], "O-O");
    app.quit_engine();
}
#[test]
fn a_position_set_up_by_hand_is_analysed_when_done() {
    let mut app = app_with_engine();
    app.enter_setup();
    assert!(app.live_info().is_none(), "no analysis while setting up");
    let ctx = egui::Context::default();
    let board = Rect::from_min_size(egui::Pos2::new(200.0, 50.0), egui::vec2(400.0, 400.0));
    let palette = Rect::from_min_size(egui::Pos2::new(20.0, 100.0), board_view::PALETTE_SIZE);
    let on_board = |sq: Square| board_view::square_rect(board, sq, false).center();
    let click = |pos: egui::Pos2, button: egui::PointerButton, pressed: bool| {
        ctx.input_mut(|i| {
            i.events.clear();
            i.events.push(egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Default::default(),
            })
        });
    };
    let handle = |app: &mut App| app.handle_setup_input(&ctx, board, palette);
    let drag = |app: &mut App, from: egui::Pos2, to: egui::Pos2| {
        click(from, egui::PointerButton::Primary, true);
        handle(app);
        click(to, egui::PointerButton::Primary, false);
        handle(app);
    };
    let remove = |app: &mut App, sq: Square| {
        click(on_board(sq), egui::PointerButton::Secondary, true);
        handle(app);
    };
    let piece_at = |app: &App, sq: Square| app.draft.as_ref().unwrap().board.piece_at(sq);
    drag(&mut app, on_board(Square::E2), on_board(Square::E4));
    remove(&mut app, Square::G7);
    drag(
        &mut app,
        board_view::palette_cell(palette, 7).center(),
        on_board(Square::G6),
    );
    assert_eq!(
        piece_at(&app, Square::E4),
        Some(Piece {
            color: Color::White,
            role: Role::Pawn
        })
    );
    assert_eq!(piece_at(&app, Square::E2), None);
    assert_eq!(piece_at(&app, Square::G7), None);
    assert_eq!(
        piece_at(&app, Square::G6),
        Some(Piece {
            color: Color::Black,
            role: Role::Queen
        })
    );
    assert!(app.live_info().is_none());
    app.finish_setup();
    let fen = "rnbqkbnr/pppppp1p/6q1/8/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 1";
    assert!(app.draft.is_none());
    assert_eq!(app.game.fen(), fen);
    assert!(app.settings.side == Side::Both);
    assert!(pump_until(&mut app, Duration::from_secs(20), |app| app
        .live_info()
        .is_some()));
    assert!(wait_for_idle(&mut app));
    assert_eq!(app.ply(), 0, "analysis only, the engine must not move");
    assert!(app.current_eval().is_some());
    app.enter_setup();
    assert!(app.live_info().is_none());
    remove(&mut app, Square::E8);
    app.finish_setup();
    assert!(app.draft.is_some(), "a position without a king is rejected");
    assert_eq!(app.draft_error, Some(PositionErrorKinds::MISSING_KING));
    assert!(!app.is_searching());
    drag(
        &mut app,
        board_view::palette_cell(palette, 6).center(),
        on_board(Square::E8),
    );
    app.finish_setup();
    assert!(app.draft.is_none());
    assert_eq!(app.game.fen(), fen);
    app.quit_engine();
}
#[test]
fn analysis_locks_full_strength_and_respects_move_time() {
    let mut app = app_with_engine();
    assert!(wait_for_idle(&mut app));
    assert_eq!(app.play_settings().elo, Some(1500));
    assert_eq!(app.analysis_settings().elo, None);
    assert_eq!(
        app.analysis_done.unwrap().settings.elo,
        None,
        "analysis must use full strength even while playing an Elo-limited opponent"
    );

    app.choose_side(Side::Both);
    assert!(app.strength_locked_full());
    assert_eq!(app.play_settings().elo, None);
    assert_eq!(app.analysis_settings().elo, None);
    assert_eq!(app.settings.elo, 1500);

    app.choose_side(Side::White);
    assert!(!app.strength_locked_full());
    assert_eq!(app.play_settings().elo, Some(1500));
    assert_eq!(app.analysis_settings().elo, None);

    app.choose_side(Side::Both);
    assert!(wait_for_idle(&mut app));
    app.settings.move_time_ms = 1200;
    app.load_fen("8/5pk1/6p1/3R4/5P2/4r1P1/6K1/8 w - - 0 40");
    assert!(app.is_searching());
    assert!(wait_for_idle(&mut app));
    let info = app
        .live_info()
        .expect("rook endgame should be analysed");
    assert!(
        info.depth > 18 && info.time_ms > 800,
        "expected analysis beyond hardcoded depth 18 / 800ms, got depth={} time_ms={}",
        info.depth,
        info.time_ms
    );
    app.quit_engine();
}
#[test]
fn ai_opponent_uses_limited_elo_while_analysis_uses_full_strength() {
    let mut app = app_with_engine();
    assert!(wait_for_idle(&mut app));
    assert_eq!(app.settings.side, Side::White);
    assert_eq!(app.settings.elo, 1500);
    assert!(app.settings.hints);
    assert_eq!(app.analysis_done.unwrap().settings.elo, None);
    assert!(app.game.eval_full[0]);

    let legal = app.game.legal_moves();
    assert!(app.try_move(Square::E2, Square::E4, &legal));
    let play_spec = app.active.expect("AI should be thinking").spec;
    assert_eq!(play_spec.kind, SearchKind::Play);
    assert_eq!(play_spec.settings.elo, Some(1500));
    assert!(
        app.live_info().is_none(),
        "limited-Elo play search info must not leak as analysis hint"
    );

    assert!(pump_until(&mut app, Duration::from_secs(20), |app| app
        .ply()
        == 2));
    assert!(wait_for_idle(&mut app));
    let after_ai = app
        .analysis_done
        .expect("ply 2 should be analysed after AI moves");
    assert_eq!(after_ai.ply, 2);
    assert_eq!(after_ai.kind, SearchKind::Analyse);
    assert_eq!(after_ai.settings.elo, None);
    assert!(app.game.eval_full[2]);
    assert!(app.live_info().is_some());
    app.quit_engine();
}
#[test]
fn changing_settings_and_hints_retriggers_analysis() {
    let mut app = app_with_engine();
    assert!(wait_for_idle(&mut app));
    let first_id = app.analysis_done.unwrap();
    assert_eq!(first_id.settings.elo, None);

    app.settings.elo = 2000;
    app.settings_changed();
    assert!(
        !app.is_searching(),
        "changing AI opponent Elo on human turn should not re-run already full-strength analysis"
    );
    assert_eq!(app.play_settings().elo, Some(2000));

    app.settings.move_time_ms = 700;
    app.settings_changed();
    assert!(app.is_searching(), "changing move time should restart analysis");
    assert_eq!(app.active.unwrap().spec.move_time_ms, 700);
    assert_eq!(app.active.unwrap().spec.settings.elo, None);
    assert!(wait_for_idle(&mut app));
    let updated = app.analysis_done.unwrap();
    assert_eq!(updated.settings.elo, None);
    assert_eq!(updated.move_time_ms, 700);

    app.settings.hints = false;
    app.settings_changed();
    assert!(wait_for_idle(&mut app));
    assert!(app.live_info().is_none());
    assert!(app.analysis_done.is_none());

    app.settings.hints = true;
    app.settings_changed();
    assert!(app.is_searching(), "re-enabling hints should re-analyse");
    assert!(wait_for_idle(&mut app));
    assert!(app.live_info().is_some());
    app.quit_engine();
}
#[test]
fn pgn_input_and_batch_analysis_fill_eval_chart() {
    let mut app = app_with_engine();
    app.choose_side(Side::Both);
    app.settings.move_time_ms = 150;
    app.pgn_input = "1. e4 e5 2. Nf3 Nc6".to_owned();
    app.apply_pgn_input(true);
    assert_eq!(app.ply(), 4);
    assert_eq!(app.game.sans(), ["e4", "e5", "Nf3", "Nc6"]);

    app.start_batch_analysis();
    assert!(app.batch_progress().is_some());
    assert!(wait_for_idle(&mut app));
    assert!(app.batch_progress().is_none());
    for ply in 0..=4 {
        assert!(
            app.game.evals[ply].is_some(),
            "ply {ply} should have an evaluation"
        );
        assert!(
            app.game.eval_full[ply],
            "ply {ply} evaluation should be full strength"
        );
    }
    app.quit_engine();
}
#[test]
fn analysis_only_two_seconds_runs_full_time_and_matches_bestmove() {
    let mut app = app_with_engine();
    app.choose_side(Side::Both);
    assert!(wait_for_idle(&mut app));
    app.settings.move_time_ms = 2000;
    let t0 = Instant::now();
    app.load_fen("2b5/1r6/2kBp1p1/p2pP1P1/2pP4/1pP3K1/1R3P2/8 b - - 0 1");
    assert!(app.is_searching());
    assert!(wait_for_idle(&mut app));
    let elapsed_ms = t0.elapsed().as_millis() as u64;
    let info = app.live_info().expect("wac_230 should have analysis info");
    assert!(
        elapsed_ms >= 1800,
        "expected wall-clock >= 1800ms, got {elapsed_ms}ms"
    );
    assert!(
        info.time_ms >= 1800,
        "expected displayed info.time_ms >= 1800ms, got {}ms",
        info.time_ms
    );
    assert!(
        info.pv.first().and_then(|uci| app.game.move_from_uci(uci)).is_some(),
        "PV first move should be legal: {:?}",
        info.pv
    );
    app.quit_engine();
}
#[test]
fn a_missing_engine_is_reported() {
    let mut app = App::new(Some("Z:/no/such/stockfish.exe".to_owned()));
    let failure = app
        .engine_failure()
        .expect("a bad engine path should be reported");
    assert!(failure.contains("Z:/no/such/stockfish.exe"), "{failure}");
    assert!(!app.is_engine_ready());
    app.quit_engine();
}
