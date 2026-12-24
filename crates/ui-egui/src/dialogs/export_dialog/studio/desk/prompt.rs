// Legacy layer names remain valid when pasted into the prompt field.
const PREFIXES: [&str; 8] = ["GPT", "豆包", "千问", "中转", "Grok", "Gemini", "FLUX", "混元"];

// Match the longest known name first, since accounts can contain hyphens.
pub(super) fn from_account_layer<'a>(value: &'a str, accounts: &[super::Seat]) -> &'a str {
    accounts.iter().enumerate().filter_map(|(i, seat)| {
        let name = seat.layer_prefix(i);
        let rest = value.trim_start().strip_prefix(name.as_str())?.strip_prefix('-')?;
        (!rest.trim().is_empty()).then(|| rest.trim_start_matches([' ', '\t']))
    }).min_by_key(|rest| rest.len()).unwrap_or_else(|| from_layer(value))
}

#[test]
fn custom_account_layer_roundtrip() {
    let mut seats: Vec<_> = (0..=8).map(super::Seat::preset).collect();
    seats[3].name = "火山plan测试".into();
    seats[8].name = "火山plan测试-备用".into();
    assert_eq!(seats[3].layer_prefix(3), "火山plan测试");
    assert_eq!(from_account_layer("火山plan测试-备用-海边-日落", &seats), "海边-日落");
    assert_eq!(from_account_layer("中转-旧图层", &seats), "旧图层");
    assert_eq!(from_account_layer("周一-海边", &seats), "周一-海边");
}

fn from_layer(value: &str) -> &str {
    let Some((name, prompt)) = value.trim_start().split_once('-') else { return value };
    let aliases = ["OpenAI", "ChatGPT", "Seedream", "Qwen", "Hunyuan", "MiniMax", "DeepSeek", "Claude", "GLM", "Kimi", "MiMo", "百度", "Relay"];
    if !prompt.trim().is_empty() && PREFIXES.iter().chain(&aliases).any(|p| name.trim_end().eq_ignore_ascii_case(p)) {
        prompt.trim_start_matches([' ', '\t'])
    } else {
        value
    }
}

#[test]
fn clean_pasted_labels_only() {
    for prefix in PREFIXES {
        assert_eq!(from_layer(&format!("{prefix}-春天-夜景\n蓝色")), "春天-夜景\n蓝色");
    }
    assert_eq!(from_layer("gPt-海报"), "海报");
    for s in ["今天 GPT-画图", "2026-12-22", "GPT-", "原画", "生图-插画"] {
        assert_eq!(from_layer(s), s);
    }
}

type Phrase = (&'static str, &'static str, &'static str, &'static str);
pub(super) const LIBRARY: &[(&str, &str, &[Phrase])] = &[
    ("镜头与构图", "Lens and composition", &[
        ("背景虚化", "Shallow depth of field", "主体清晰对焦，背景逐渐虚化，远处光点形成柔和散景。", "Keep the subject in sharp focus, with a softly blurred background and distant bokeh."),
        ("环境远景", "Wide establishing shot", "采用广角远景，让主体与周围环境的空间关系清晰可见。", "Use a wide shot that clearly shows the subject in its surroundings."),
        ("留白构图", "Negative space", "主体偏向画面一侧，另一侧保留干净的留白。", "Place the subject off center and leave uncluttered space on the other side."),
    ]),
    ("光线与色彩", "Lighting and color", &[
        ("电影感光影", "Cinematic light", "以侧逆光勾勒主体轮廓，保留暗部层次，让高光柔和过渡。", "Outline the subject with side backlighting, layered shadows and a gentle highlight roll-off."),
        ("窗边柔光", "Soft window light", "让漫射窗光从一侧照入，阴影边缘柔和。", "Use diffused window light from one side with soft-edged shadows."),
        ("日落暖调", "Golden hour", "使用低角度的金色夕阳，阴影略带冷色。", "Use low golden sunlight with slightly cooler shadows."),
    ]),
    ("质感与风格", "Texture and style", &[
        ("清晰细节", "Fine detail", "保留细小纹理和自然的边缘，让主体细节清晰可辨。", "Resolve fine textures and natural edges so small details remain legible."),
        ("产品棚拍", "Studio product shot", "使用简洁的无缝背景，以柔光描出产品轮廓和材质反射。", "Use a seamless backdrop and soft lighting that reveals the product shape and reflections."),
        ("手绘水彩", "Watercolor", "用透明水彩叠色，保留纸纹和颜料晕开的边缘。", "Build translucent watercolor washes with visible paper grain and softly bleeding edges."),
    ]),
    ("人像与参考图", "Portraits and reference images", &[
        ("自然肤质", "Natural skin", "保留毛孔、细小发丝和肤色变化，轻微修饰临时瑕疵。", "Preserve pores, fine hair and subtle skin tones while gently retouching temporary blemishes."),
        ("保持人物特征", "Preserve likeness", "保留参考图中人物的五官比例、表情和发型。", "Preserve the facial proportions, expression and hairstyle in the reference image."),
        ("保持原构图", "Keep framing", "保留参考图的画幅比例、拍摄角度和主体位置。", "Retain the aspect ratio, camera angle and subject placement of the reference image."),
    ]),
    ("排除项（负面提示）", "Exclusions", &[
        ("避免手指异常", "Avoid malformed fingers", "手指结构自然，避免多指、缺指或手指粘连。", "Keep hand anatomy natural and avoid extra, missing or fused fingers."),
        ("避免额外文字", "Avoid extra text", "画面中不要添加额外的文字、签名或水印。", "Avoid adding extra text, signatures or watermarks."),
        ("避免过度锐化", "Avoid processing artifacts", "避免过度锐化、边缘光晕和不自然的皮肤平滑。", "Avoid oversharpening, edge halos and unnaturally smooth skin."),
    ]),
];
