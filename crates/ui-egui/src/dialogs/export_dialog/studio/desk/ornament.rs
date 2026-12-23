use super::*;
use egui::{Rect, pos2};

// Dark surface, light surface, bright gem and deep enamel sampled by frame family.
// Use the frame identity, so changing the illustration also changes the controls.
pub(super) fn face_colors(brand: &str) -> (u32, u32, u32, u32) {
    match brand {
        "qwen" => (0x181B38, 0xF1F2FF, 0xACB6FF, 0x4449A6),
        "openai" => (0x172B34, 0xEDF7F8, 0x8EDCE1, 0x186672),
        "seed" => (0x371D2A, 0xFFF2EE, 0xFFB28D, 0x943B36),
        "gemini" => (0x251A40, 0xF6F1FF, 0xC9ABFF, 0x6737A5),
        "deepseek" => (0x122446, 0xEDF4FF, 0x95BBFF, 0x294EAC),
        "grok" => (0x33232B, 0xFFF4EA, 0xF7C28F, 0x8A4828),
        "claude" => (0x382421, 0xFFF2E9, 0xFFAF8F, 0x97432B),
        "hunyuan" => (0x102E40, 0xE8F8FF, 0x8BDAFA, 0x155D80),
        "flux" => (0x102F2C, 0xEBFAF3, 0x79E3BD, 0x11654E),
        "glm" => (0x242437, 0xF5F5FC, 0xC1BCEB, 0x535185),
        "kimi" => (0x20203A, 0xF1F1FC, 0xACB0FF, 0x474998),
        "mimo" => (0x352619, 0xFFF6E6, 0xFFC26D, 0x8B4A0C),
        "minimax" => (0x39211F, 0xFFF1EC, 0xFFAB89, 0x973F2A),
        "baidu" => (0x182849, 0xEFF4FF, 0xA1BCFF, 0x304DA3),
        _ => (0x2B193B, 0xFAEFFF, 0xDEA7FF, 0x763895),
    }
}

// Rail centres on Patchy Super's 1060 × 1484 masters. Stretch only straight
// sections between the corners and central jewels, keeping the art inside its slot.
pub(super) fn draw(ui: &Ui, name: &str, texture: &TextureHandle, slot: Rect, body: Rect, width: f32) {
    let [x, y, w, h]: [f32; 4] = match name {
        "relay" => return panels::paint(ui, texture, body),
        "openai" => [65., 162., 930., 1256.],
        "seed" => [67., 68., 920., 1255.],
        "gemini" => [56., 64., 948., 1351.],
        "grok" => [86., 65., 888., 1355.],
        "qwen" => [110., 148., 841., 1185.],
        "minimax" => [67., 80., 926., 1319.],
        "hunyuan" => [59., 59., 942., 1365.],
        "flux" => [77., 79., 904., 1333.],
        "deepseek" => [68., 94., 922., 1296.],
        _ => [60., 70., 940., 1340.],
    };
    let unit = (slot.width() / 1300.).min((slot.width() * 0.065 - 1.) / x.max(1060. - x - w)).min((slot.height() * 0.065 - 1.) / y.max(1484. - y - h));
    let axis = |src: [f32; 6], start: f32, len: f32, at: f32, span: f32, scale: f32| -> [f32; 6] {
        std::array::from_fn(|i| at + (src[i] - start) * scale + (i / 2) as f32 * 0.5 * (span - len * scale))
    };
    let xs = [0., 300., 410., 650., 760., 1060.];
    let ys = [0., 470., 570., 840., 940., 1484.];
    let dx = axis(xs, x, w, body.left(), body.width(), unit * width);
    let dy = axis(ys, y, h, body.top(), body.height(), unit);
    let mut mesh = egui::Mesh::with_texture(texture.id());
    for j in 0..5 {
        for i in 0..5 {
            if i != 0 && i != 4 && j != 0 && j != 4 {
                continue;
            }
            mesh.add_rect_with_uv(
                Rect::from_min_max(pos2(dx[i], dy[j]), pos2(dx[i + 1], dy[j + 1])),
                Rect::from_min_max(pos2(xs[i] / 1060., ys[j] / 1484.), pos2(xs[i + 1] / 1060., ys[j + 1] / 1484.)),
                Color32::WHITE,
            );
        }
    }
    ui.painter().add(mesh);
}
