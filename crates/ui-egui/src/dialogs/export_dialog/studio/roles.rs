// Original junior portraits supplied in Benchmark V1.
pub(super) const PORTRAITS: &[(&str, &[u8])] = &[
    ("baidu", include_bytes!("roles/station-dark-1.jpg")),
    ("claude", include_bytes!("roles/claude-junior.webp")),
    ("deepseek", include_bytes!("roles/deepseek-junior.webp")),
    ("deepseek-rice", include_bytes!("roles/station-dark-1.jpg")),
    ("flux", include_bytes!("roles/flux-junior.webp")),
    ("gemini", include_bytes!("roles/gemini-junior.webp")),
    ("glm", include_bytes!("roles/station-dark-0.jpg")),
    ("grok", include_bytes!("roles/grok-junior.webp")),
    ("hunyuan", include_bytes!("roles/hunyuan-junior.webp")),
    ("kimi", include_bytes!("roles/kimi-junior.webp")),
    ("mimo", include_bytes!("roles/mimo-junior.webp")),
    ("minimax", include_bytes!("roles/minimax-junior.webp")),
    ("openai", include_bytes!("roles/openai-junior.webp")),
    ("original-seed", include_bytes!("roles/original-seed-junior.webp")),
    ("qwen", include_bytes!("roles/qwen-junior.webp")),
    ("relay", include_bytes!("roles/relay-junior.webp")),
    ("seed", include_bytes!("roles/station-dark-0.jpg")),
    ("duo-deepseek-claude-key", include_bytes!("roles/duo-deepseek-claude-junior-key.webp")),
    ("duo-deepseek-claude-rice", include_bytes!("roles/station-dark-1.jpg")),
    ("seed-purple-doll", include_bytes!("roles/original-seed-C-revised.webp")),
];

pub(super) fn front(role: usize) -> (&'static str, &'static [u8], &'static [u8]) {
    match PORTRAITS[role].0 {
        "baidu" => ("baidu", include_bytes!("roles/front-baidu.webp"), include_bytes!("roles/baidu.webp")),
        "claude" => ("claude", include_bytes!("roles/front-claude.webp"), include_bytes!("roles/claude.webp")),
        "deepseek" | "deepseek-rice" | "duo-deepseek-claude-key" | "duo-deepseek-claude-rice" => ("deepseek", include_bytes!("roles/front-deepseek.webp"), include_bytes!("roles/deepseek.webp")),
        "flux" => ("flux", include_bytes!("roles/front-flux.webp"), include_bytes!("desk/flux.webp")),
        "gemini" => ("gemini", include_bytes!("roles/front-gemini.webp"), include_bytes!("desk/gemini.webp")),
        "glm" => ("glm", include_bytes!("roles/front-glm.webp"), include_bytes!("roles/glm.webp")),
        "grok" => ("grok", include_bytes!("roles/front-grok.webp"), include_bytes!("desk/grok.webp")),
        "hunyuan" => ("hunyuan", include_bytes!("roles/front-hunyuan.webp"), include_bytes!("desk/hunyuan.webp")),
        "kimi" => ("kimi", include_bytes!("roles/front-kimi.webp"), include_bytes!("roles/kimi.webp")),
        "mimo" => ("mimo", include_bytes!("roles/front-mimo.webp"), include_bytes!("roles/mimo.webp")),
        "minimax" => ("minimax", include_bytes!("roles/front-minimax.webp"), include_bytes!("roles/minimax.webp")),
        "openai" => ("openai", include_bytes!("roles/front-openai.webp"), include_bytes!("desk/openai.webp")),
        "qwen" => ("qwen", include_bytes!("roles/front-qwen.webp"), include_bytes!("desk/qwen.webp")),
        "seed" | "original-seed" | "seed-purple-doll" => ("seed", include_bytes!("roles/front-seed.webp"), include_bytes!("desk/seed.webp")),
        _ => ("relay", include_bytes!("roles/front-relay-C.webp"), include_bytes!("desk/relay.webp")),
    }
}

// seats.json stores PORTRAITS indices. Group the Doubao variants only for display.
pub(super) fn card_face_order() -> Vec<usize> {
    let mut order: Vec<_> = (0..PORTRAITS.len()).collect();
    order.sort_by_key(|&i| match PORTRAITS[i].0 {
        "seed" => 1,
        "seed-purple-doll" => 2,
        "original-seed" => 3,
        _ => 0,
    });
    order
}

pub(super) fn image_label(index: usize) -> Option<&'static str> {
    let zh = crate::i18n::current().code().starts_with("zh");
    Some(match PORTRAITS.get(index)?.0 {
        "openai" => "OpenAI",
        "seed" => if zh { "豆包" } else { "doubao" },
        "seed-purple-doll" => if zh { "豆包 · 紫发与玩偶" } else { "Doubao · Purple & Doll" },
        "original-seed" => if zh { "Seed/豆包" } else { "Doubao · Original" },
        "qwen" => if zh { "千问" } else { "Qwen" },
        "gemini" => "Gemini",
        "grok" => "Grok",
        "minimax" => "MiniMax",
        "hunyuan" => if zh { "腾讯混元" } else { "Hunyuan" },
        "flux" => "FLUX",
        "relay" => if zh { "自定义" } else { "Custom" },
        _ => return None,
    })
}
