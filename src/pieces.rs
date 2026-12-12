use egui::load::{Bytes, TexturePoll};
use egui::{pos2, Color32, Image, ImageSource, Rect};
use shakmaty::{ByColor, ByRole, Color, Piece, Role};
use std::path::Path;
type Images = ByColor<ByRole<ImageSource<'static>>>;
fn embedded(role: Role, color: Color) -> &'static [u8] {
    match (role, color) {
        (Role::Pawn, Color::White) => include_bytes!("../assets/pieces/cburnett/wP.svg"),
        (Role::Knight, Color::White) => include_bytes!("../assets/pieces/cburnett/wN.svg"),
        (Role::Bishop, Color::White) => include_bytes!("../assets/pieces/cburnett/wB.svg"),
        (Role::Rook, Color::White) => include_bytes!("../assets/pieces/cburnett/wR.svg"),
        (Role::Queen, Color::White) => include_bytes!("../assets/pieces/cburnett/wQ.svg"),
        (Role::King, Color::White) => include_bytes!("../assets/pieces/cburnett/wK.svg"),
        (Role::Pawn, Color::Black) => include_bytes!("../assets/pieces/cburnett/bP.svg"),
        (Role::Knight, Color::Black) => include_bytes!("../assets/pieces/cburnett/bN.svg"),
        (Role::Bishop, Color::Black) => include_bytes!("../assets/pieces/cburnett/bB.svg"),
        (Role::Rook, Color::Black) => include_bytes!("../assets/pieces/cburnett/bR.svg"),
        (Role::Queen, Color::Black) => include_bytes!("../assets/pieces/cburnett/bQ.svg"),
        (Role::King, Color::Black) => include_bytes!("../assets/pieces/cburnett/bK.svg"),
    }
}
fn source(
    tag: &str,
    piece: Piece,
    extension: &str,
    bytes: impl Into<Bytes>,
) -> ImageSource<'static> {
    ImageSource::Bytes {
        uri: format!(
            "bytes://rustfish/{tag}/{}{}.{}",
            piece.color.char(),
            piece.role.upper_char(),
            extension
        )
        .into(),
        bytes: bytes.into(),
    }
}
pub struct PieceSet(Images);
impl PieceSet {
    pub fn load(folder: &Path) -> PieceSet {
        PieceSet(ByColor::new_with(|color| {
            ByRole::new_with(|role| {
                let file_name = format!("{}{}", color.char(), role.upper_char());
                let custom = ["svg", "png"].into_iter().find_map(|extension| {
                    std::fs::read(folder.join(format!("{file_name}.{extension}")))
                        .ok()
                        .map(|bytes| (extension, bytes))
                });
                match custom {
                    Some((extension, bytes)) => {
                        source("custom", Piece { color, role }, extension, bytes)
                    }
                    None => source(
                        "cburnett",
                        Piece { color, role },
                        "svg",
                        embedded(role, color),
                    ),
                }
            })
        }))
    }
    pub fn paint_at(&self, ctx: &egui::Context, painter: &egui::Painter, rect: Rect, piece: Piece) {
        let render = ((rect.width().min(rect.height()) / 4.0).ceil() * 4.0).max(4.0);
        let image = Image::new(self.0.get(piece.color).get(piece.role).clone());
        if let Ok(TexturePoll::Ready { texture }) =
            image.load_for_size(ctx, egui::vec2(render, render))
        {
            painter.image(
                texture.id,
                rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
    }
    pub fn image(&self, piece: Piece, size: f32) -> Image<'static> {
        Image::new(self.0.get(piece.color).get(piece.role).clone())
            .fit_to_exact_size(egui::vec2(size, size))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pieces_come_from_the_folder_when_it_has_them() {
        let folder = std::env::temp_dir().join(format!("rustfish-pieces-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("wK.png"), b"png bytes").unwrap();
        let set = PieceSet::load(&folder);
        let ImageSource::Bytes { uri, bytes } = set.0.get(Color::White).get(Role::King) else {
            panic!("the king should be image bytes");
        };
        assert_eq!(uri, "bytes://rustfish/custom/wK.png");
        assert_eq!(bytes.as_ref(), b"png bytes");
        let ImageSource::Bytes { uri, .. } = set.0.get(Color::White).get(Role::Queen) else {
            panic!("the queen should be image bytes");
        };
        assert_eq!(uri, "bytes://rustfish/cburnett/wQ.svg");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
