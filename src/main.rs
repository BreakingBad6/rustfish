#![cfg_attr(windows, windows_subsystem = "windows")]
mod app;
mod board_view;
mod embedded;
mod game;
mod pieces;
mod uci;
mod ui;
use crate::app::App;
use eframe::egui;
use egui::{Color32, FontFamily, FontId, Stroke};
use std::path::PathBuf;
use std::sync::Arc;
fn main() -> eframe::Result<()> {
    std::panic::set_hook(Box::new(|info| {
        let message = format!("RustFish crashed: {info}");
        let _ = std::fs::write(exe_dir().join("rustfish_error.log"), &message);
        show_message(&message);
    }));
    let mut args = std::env::args().skip(1);
    let engine_arg = if args.next().as_deref() == Some("--engine") {
        args.next()
    } else {
        None
    };
    let icon = image::load_from_memory(include_bytes!("../assets/icon-128.png"))
        .unwrap()
        .to_rgba8();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("RustFish")
            .with_inner_size([1180.0, 850.0])
            .with_min_inner_size([900.0, 640.0])
            .with_icon(egui::IconData {
                width: icon.width(),
                height: icon.height(),
                rgba: icon.into_raw(),
            }),
        ..Default::default()
    };
    eframe::run_native(
        "RustFish",
        options,
        Box::new(move |cc| {
            install_fonts(&cc.egui_ctx);
            install_style(&cc.egui_ctx);
            egui_extras::install_image_loaders(&cc.egui_ctx);
            Ok(Box::new(App::new(engine_arg)))
        }),
    )
}
pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}
pub fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("RustFish")
}
fn find_engine(arg: Option<String>) -> Result<PathBuf, String> {
    match arg {
        Some(path) => Ok(PathBuf::from(path)),
        None => embedded::extract(),
    }
}
fn install_fonts(ctx: &egui::Context) {
    let Ok(bytes) = std::fs::read("C:\\Windows\\Fonts\\msyh.ttc") else {
        return;
    };
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "cjk".to_owned(),
        Arc::new(egui::FontData::from_owned(bytes)),
    );
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .push("cjk".to_owned());
    }
    ctx.set_fonts(fonts);
}
fn install_style(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::light();
    style.visuals.panel_fill = Color32::from_rgb(0xF4, 0xF1, 0xEA);
    style.visuals.window_fill = Color32::WHITE;
    style.visuals.override_text_color = Some(Color32::from_rgb(0x2B, 0x27, 0x22));
    style.visuals.selection.bg_fill = Color32::from_rgb(0xD6, 0xE4, 0xFF);
    style.visuals.selection.stroke = Stroke::new(1.0_f32, Color32::from_rgb(0x1F, 0x6F, 0xEB));
    for (widgets, fill) in [
        (&mut style.visuals.widgets.inactive, Color32::WHITE),
        (
            &mut style.visuals.widgets.hovered,
            Color32::from_rgb(0xF4, 0xF1, 0xEA),
        ),
        (
            &mut style.visuals.widgets.active,
            Color32::from_rgb(0xEA, 0xE6, 0xDC),
        ),
    ] {
        widgets.bg_fill = fill;
        widgets.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(0xE2, 0xDC, 0xD0));
    }
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    for (kind, size) in [
        (egui::TextStyle::Body, 14.5),
        (egui::TextStyle::Button, 14.5),
        (egui::TextStyle::Small, 12.0),
        (egui::TextStyle::Monospace, 13.0),
    ] {
        let family = match kind {
            egui::TextStyle::Monospace => FontFamily::Monospace,
            _ => FontFamily::Proportional,
        };
        style.text_styles.insert(kind, FontId::new(size, family));
    }
    ctx.set_style(style);
}
#[cfg(windows)]
fn show_message(message: &str) {
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(
            hwnd: *mut std::ffi::c_void,
            text: *const u16,
            caption: *const u16,
            kind: u32,
        ) -> i32;
    }
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide(message).as_ptr(),
            wide("RustFish").as_ptr(),
            0x10,
        );
    }
}
#[cfg(not(windows))]
fn show_message(_: &str) {}
