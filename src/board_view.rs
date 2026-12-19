use crate::game::landing;
use crate::pieces::PieceSet;
use egui::{
    pos2, vec2, Align2, Color32, FontFamily, FontId, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2,
};
use shakmaty::{Board, Color, File, Move, MoveList, Piece, Rank, Role, Square};
#[derive(Default)]
pub struct BoardView {
    pub selected: Option<Square>,
    pub drag: Option<Square>,
    pub drag_pos: Option<Pos2>,
    pub pending_promotion: Option<(Square, Square)>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoardColors {
    pub frame: Color32,
    pub light: Color32,
    pub dark: Color32,
    pub last_move: Color32,
    pub selected: Color32,
    pub check: Color32,
    pub marker: Color32,
    pub coordinate: Color32,
    pub highlight: Color32,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Green,
    Wood,
    Blue,
}
impl Theme {
    pub const ALL: [Theme; 3] = [Theme::Green, Theme::Wood, Theme::Blue];
    pub(crate) fn name(self) -> &'static str {
        match self {
            Theme::Green => "绿色",
            Theme::Wood => "木色",
            Theme::Blue => "蓝色",
        }
    }
    pub(crate) fn name_en(self) -> &'static str {
        match self {
            Theme::Green => "Green",
            Theme::Wood => "Wood",
            Theme::Blue => "Blue",
        }
    }
    pub fn colors(self) -> BoardColors {
        let (light, dark, frame, coordinate) = match self {
            Theme::Green => (
                rgb(0xEB, 0xEC, 0xD0),
                rgb(0x73, 0x95, 0x52),
                rgb(0x5D, 0x7A, 0x43),
                rgb(0x5D, 0x7A, 0x43),
            ),
            Theme::Wood => (
                rgb(0xF0, 0xD9, 0xB5),
                rgb(0xB5, 0x88, 0x63),
                rgb(0x5B, 0x40, 0x2E),
                rgb(0x7A, 0x5C, 0x46),
            ),
            Theme::Blue => (
                rgb(0xDE, 0xE3, 0xE6),
                rgb(0x8C, 0xA2, 0xAD),
                rgb(0x46, 0x5A, 0x66),
                rgb(0x5A, 0x72, 0x7E),
            ),
        };
        BoardColors {
            frame,
            light,
            dark,
            coordinate,
            last_move: rgba(0xF6, 0xF6, 0x69, 0x80),
            selected: rgba(0xF6, 0xF6, 0x69, 0xC8),
            check: rgba(0xE0, 0x3B, 0x2F, 0xC0),
            marker: rgba(0x1F, 0x1F, 0x1F, 0x50),
            highlight: rgba(0x1F, 0x6F, 0xEB, 0xC0),
        }
    }
}
fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}
fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}
pub struct BoardDraw<'a> {
    pub board: &'a Board,
    pub legal: &'a MoveList,
    pub flipped: bool,
    pub last_move: Option<Move>,
    pub highlight: Option<Move>,
    pub highlight_pending: bool,
    pub check: Option<Square>,
}
const PALETTE_CELL: f32 = 56.0;
pub const PALETTE_SIZE: Vec2 = vec2(2.0 * PALETTE_CELL, 6.0 * PALETTE_CELL);
pub const PALETTE: [Piece; 12] = [
    Piece {
        color: Color::White,
        role: Role::King,
    },
    Piece {
        color: Color::White,
        role: Role::Queen,
    },
    Piece {
        color: Color::White,
        role: Role::Rook,
    },
    Piece {
        color: Color::White,
        role: Role::Bishop,
    },
    Piece {
        color: Color::White,
        role: Role::Knight,
    },
    Piece {
        color: Color::White,
        role: Role::Pawn,
    },
    Piece {
        color: Color::Black,
        role: Role::King,
    },
    Piece {
        color: Color::Black,
        role: Role::Queen,
    },
    Piece {
        color: Color::Black,
        role: Role::Rook,
    },
    Piece {
        color: Color::Black,
        role: Role::Bishop,
    },
    Piece {
        color: Color::Black,
        role: Role::Knight,
    },
    Piece {
        color: Color::Black,
        role: Role::Pawn,
    },
];
pub fn palette_cell(palette: Rect, index: usize) -> Rect {
    let (col, row) = (index / 6, index % 6);
    Rect::from_min_size(
        palette.min + vec2(col as f32 * PALETTE_CELL, row as f32 * PALETTE_CELL),
        vec2(PALETTE_CELL, PALETTE_CELL),
    )
}
pub fn palette_piece_at(palette: Rect, pos: Pos2) -> Option<Piece> {
    PALETTE
        .iter()
        .enumerate()
        .find(|(index, _)| palette_cell(palette, *index).contains(pos))
        .map(|(_, piece)| *piece)
}
pub const MARGIN: f32 = 6.0;
pub const COORDINATE_SPACE: f32 = 20.0;
fn cell_rect(board: Rect, col: usize, row: usize) -> Rect {
    let cell = board.width() / 8.0;
    Rect::from_min_size(
        board.min + vec2(col as f32 * cell, row as f32 * cell),
        vec2(cell, cell),
    )
}
pub fn square_rect(board: Rect, sq: Square, flipped: bool) -> Rect {
    let col = sq.file().to_usize();
    let row = 7 - sq.rank().to_usize();
    cell_rect(
        board,
        if flipped { 7 - col } else { col },
        if flipped { 7 - row } else { row },
    )
}
pub fn square_at(board: Rect, pos: Pos2, flipped: bool) -> Option<Square> {
    if !board.contains(pos) {
        return None;
    }
    let cell = board.width() / 8.0;
    let col = ((pos.x - board.left()) / cell).floor().clamp(0.0, 7.0) as usize;
    let row = ((pos.y - board.top()) / cell).floor().clamp(0.0, 7.0) as usize;
    let (col, row) = if flipped {
        (7 - col, 7 - row)
    } else {
        (col, row)
    };
    Some(Square::from_coords(
        File::new(col as u32),
        Rank::new(7 - row as u32),
    ))
}
fn is_dark(sq: Square) -> bool {
    (sq.file().to_usize() + sq.rank().to_usize()) % 2 == 0
}
pub fn draw_dragged(ui: &Ui, board: Rect, pos: Pos2, piece: Piece, pieces: &PieceSet) {
    let cell = board.width() / 8.0;
    let painter = ui.painter();
    let size = vec2(cell * 1.1, cell * 1.1);
    pieces.paint_at(ui.ctx(), &painter, Rect::from_center_size(pos, size), piece);
}
pub fn draw(
    ui: &Ui,
    board: Rect,
    draw: &BoardDraw,
    view: &BoardView,
    pieces: &PieceSet,
    colors: &BoardColors,
) {
    let painter = ui.painter_at(board.expand(MARGIN + COORDINATE_SPACE));
    painter.rect_filled(board.expand(MARGIN), 4, colors.frame);
    for index in 0..64 {
        let sq = Square::new(index);
        let rect = square_rect(board, sq, draw.flipped);
        painter.rect_filled(
            rect,
            0,
            if is_dark(sq) {
                colors.dark
            } else {
                colors.light
            },
        );
    }
    if let Some(mv) = draw.last_move {
        for sq in [mv.from(), Some(landing(&mv))].into_iter().flatten() {
            painter.rect_filled(square_rect(board, sq, draw.flipped), 0, colors.last_move);
        }
    }
    if let Some(king) = draw.check {
        painter.rect_filled(square_rect(board, king, draw.flipped), 0, colors.check);
    }
    if let Some(sq) = view.selected {
        painter.rect_filled(square_rect(board, sq, draw.flipped), 0, colors.selected);
    }
    let cell = board.width() / 8.0;
    for index in 0..64 {
        let sq = Square::new(index);
        if view.drag == Some(sq) {
            continue;
        }
        if let Some(piece) = draw.board.piece_at(sq) {
            pieces.paint_at(
                ui.ctx(),
                &painter,
                square_rect(board, sq, draw.flipped),
                piece,
            );
        }
    }
    if let Some(from) = view.selected {
        for mv in draw.legal.iter() {
            if mv.from() != Some(from) {
                continue;
            }
            let rect = square_rect(board, landing(mv), draw.flipped);
            if mv.is_capture() {
                painter.circle_stroke(
                    rect.center(),
                    cell * 0.45,
                    Stroke::new(cell * 0.10, colors.marker),
                );
            } else {
                painter.circle_filled(rect.center(), cell * 0.14, colors.marker);
            }
        }
    }
    if let Some(mv) = draw.highlight {
        let (color, width) = if draw.highlight_pending {
            (
                rgba(
                    colors.highlight.r(),
                    colors.highlight.g(),
                    colors.highlight.b(),
                    0x55,
                ),
                2.0_f32,
            )
        } else {
            (colors.highlight, 3.0_f32)
        };
        for sq in [mv.from(), Some(landing(&mv))].into_iter().flatten() {
            let rect = square_rect(board, sq, draw.flipped).shrink(2.0);
            painter.rect_stroke(rect, 4, Stroke::new(width, color), StrokeKind::Inside);
        }
    }
    let coord_font = FontId::new(13.0, FontFamily::Proportional);
    for i in 0..8 {
        let bottom = cell_rect(board, i, 7);
        if let Some(sq) = square_at(board, bottom.center(), draw.flipped) {
            painter.text(
                pos2(
                    bottom.center().x,
                    board.bottom() + MARGIN + COORDINATE_SPACE / 2.0,
                ),
                Align2::CENTER_CENTER,
                sq.file().char().to_string(),
                coord_font.clone(),
                colors.coordinate,
            );
        }
        let left = cell_rect(board, 0, i);
        if let Some(sq) = square_at(board, left.center(), draw.flipped) {
            painter.text(
                pos2(
                    board.left() - MARGIN - COORDINATE_SPACE / 2.0,
                    left.center().y,
                ),
                Align2::CENTER_CENTER,
                sq.rank().char().to_string(),
                coord_font.clone(),
                colors.coordinate,
            );
        }
    }
}
