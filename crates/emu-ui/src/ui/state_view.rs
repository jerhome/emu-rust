//! What the chosen slot holds: its picture and its date, in the menu and in the questions about its state.

use std::cell::OnceCell;

use egui::{
    Align, ColorImage, Layout, Response, RichText, TextureHandle, TextureOptions, Ui, Vec2,
};
use emu_runtime::{FrameRgba, StateSlot};

use super::{UiData, text};
use crate::lang;

/// Largest size of the picture, in points. The height is also the one of the block.
const PICTURE: Vec2 = Vec2::new(320.0, 160.0);

/// The picture of a state, sent to the graphics card the first time it is drawn.
pub struct StatePicture {
    pixels: ColorImage,
    texture: OnceCell<TextureHandle>,
}

impl StatePicture {
    pub fn new(frame: FrameRgba) -> Self {
        let size = [frame.width() as usize, frame.height() as usize];
        Self::from_pixels(ColorImage::from_rgba_unmultiplied(size, frame.pixels()))
    }

    pub(super) fn from_pixels(pixels: ColorImage) -> Self {
        Self {
            pixels,
            texture: OnceCell::new(),
        }
    }

    fn show(&self, ui: &mut Ui) {
        let texture = self.texture.get_or_init(|| {
            ui.ctx()
                .load_texture("state-picture", self.pixels.clone(), TextureOptions::LINEAR)
        });
        // A narrow window keeps room for the date.
        let room = Vec2::new(PICTURE.x.min(ui.available_width() * 0.6), PICTURE.y);
        let size = texture.size_vec2();
        let scale = (room / size).min_elem();
        ui.image((texture.id(), size * scale));
    }
}

/// Never takes the focus. The height is the same whatever the slot holds: the window is centered, its rows would move
/// from one slot to the next.
pub(super) fn show(ui: &mut Ui, data: &UiData<'_>) -> Response {
    let l = lang::of(ui.ctx());
    let held = data
        .slots
        .get(usize::from(data.slot))
        .copied()
        .unwrap_or(StateSlot::Empty);
    let (picture, info) = match held {
        StateSlot::Empty => (None, text::SLOT_EMPTY.get(l).to_owned()),
        StateSlot::Unreadable => (None, text::SLOT_UNREADABLE.get(l).to_owned()),
        StateSlot::Saved { created_unix } => {
            let date = text::format_unix_utc(created_unix);
            match data.picture {
                Some(picture) => (Some(picture), text::slot_saved_at(l, &date)),
                None => (None, text::slot_saved_without_picture(l, &date)),
            }
        }
    };
    let size = Vec2::new(ui.available_width(), PICTURE.y);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Min), |ui| {
        ui.set_min_size(size);
        if let Some(picture) = picture {
            picture.show(ui);
        }
        ui.add(egui::Label::new(RichText::new(info).weak()).wrap());
    })
    .response
}
