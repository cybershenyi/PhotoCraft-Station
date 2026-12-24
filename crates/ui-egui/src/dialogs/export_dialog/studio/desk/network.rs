//! Provider adapters. Keys are never persisted with account JSON. Authenticated
//! requests reject redirects. Image downloads use a fresh unauthenticated request.
use super::*;
use base64::engine::general_purpose::STANDARD;
use std::io::Write;
const LIMIT: u64 = 80 * 1024 * 1024;

pub(super) struct Reply {
    pub(super) images: Vec<PathBuf>,
    pub(super) text: String,
    pub(super) usage: Option<u64>,
    pub(super) cost: Option<String>,
    pub(super) dimensions: Option<String>,
}
fn error(e: ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(401 | 403) => "认证失败，请检查当前账户密钥及权限".into(),
        ureq::Error::StatusCode(429) => "请求过于频繁或额度不足".into(),

        ureq::Error::StatusCode(400|422)=>"请求参数不兼容，请确认模型是否支持当前编辑方式".into(),
        ureq::Error::StatusCode(404)=>"未找到接口或模型，请核对根地址和模型 ID".into(),
        ureq::Error::Timeout(stage)=>format!("请求超时（{stage:?}），请检查代理和网络"),
        ureq::Error::HostNotFound=>"域名解析失败".into(),
        ureq::Error::ConnectionFailed=>"无法连接服务，请检查网络和代理".into(),
        ureq::Error::Io(e)=>format!("网络读写失败（{:?}）",e.kind()),
        ureq::Error::Tls(_)=>"无法建立安全连接，请检查证书".into(),
        ureq::Error::StatusCode(code) => format!("服务返回 HTTP {code}"),
        _ => "请求失败，请检查网络、模型和接口地址".into(),
    }
}
fn proxy()->Option<ureq::Proxy>{
    // All AI endpoints are HTTPS. ureq tries ALL_PROXY first, including SOCKS
    // proxies unsupported by this build. Honor the more specific HTTPS route.
    for name in ["HTTPS_PROXY", "https_proxy"] {
        let Ok(value) = std::env::var(name) else { continue };
        let Ok(p) = ureq::Proxy::new(&value) else { continue };
        if !matches!(p.protocol(), ureq::ProxyProtocol::Http | ureq::ProxyProtocol::Https) { continue; }
        let mut builder = ureq::Proxy::builder(p.protocol()).host(p.host()).port(p.port()).resolve_target(p.resolve_target());
        if let Some(user) = p.username() { builder = builder.username(user); }
        if let Some(pass) = p.password() { builder = builder.password(pass); }
        if let Ok(skip) = std::env::var("NO_PROXY").or_else(|_| std::env::var("no_proxy")) {
            for item in skip.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                builder = builder.no_proxy(item);
            }
        }
        if let Ok(proxy) = builder.build() { return Some(proxy); }
    }
    if let Some(p)=ureq::Proxy::try_from_env(){return Some(p)}
    #[cfg(target_os="macos")] {
        let data=std::process::Command::new("/usr/sbin/scutil").arg("--proxy").output().ok()?;
        let text=String::from_utf8(data.stdout).ok()?;
        let read=|k:&str|text.lines().filter_map(|s|s.trim().split_once(" : ")).find(|(key,_)|*key==k).map(|(_,v)|v);
        if read("HTTPSEnable")==Some("1"){
            let url=format!("http://{}:{}",read("HTTPSProxy")?,read("HTTPSPort")?.parse::<u16>().ok()?);
            return ureq::Proxy::new(&url).ok()
        }
    }
    None
}
fn agent() -> ureq::Agent {
    ureq::Agent::new_with_config(ureq::Agent::config_builder().proxy(proxy()).timeout_connect(Some(Duration::from_secs(20))).timeout_global(Some(Duration::from_secs(300))).max_redirects(0).build())
}
pub(super) fn models(base: &str, key: &str) -> Result<Vec<String>, String> {
    if base==ARK_PLAN {
        // A missing model is rejected before inference. Never send user content in a probe.
        let mut response=agent().post(format!("{ARK_PLAN}/images/generations"))
            .header("Authorization",format!("Bearer {key}")).header("Content-Type","application/json")
            .config().http_status_as_error(false).build().send("{}").map_err(error)?;
        let status=response.status().as_u16();
        if status!=400 {return Err(error(ureq::Error::StatusCode(status)));}
        let raw=response.body_mut().with_config().limit(65536).read_to_vec().map_err(error)?;
        let body:Value=serde_json::from_slice(&raw).unwrap_or_default();
        if body["error"]["code"]=="MissingParameter" && body["error"]["message"].as_str().is_some_and(|s|s.contains("model")) {
            return Ok(vec![]);
        }
        return Err("套餐接口返回了未预期的响应，未验证密钥".into());
    }
    let mut response = agent().get(format!("{}/models", base.trim_end_matches('/'))).header("Authorization", format!("Bearer {key}")).call().map_err(error)?;
    let raw = response.body_mut().with_config().limit(2 * 1024 * 1024).read_to_vec().map_err(error)?;
    let json: Value = serde_json::from_slice(&raw).map_err(|_| "模型列表无法读取")?;
    let list: Vec<_> = json["data"]
        .as_array()
        .ok_or("缺少模型列表")?
        .iter()
        .filter_map(|v| v["id"].as_str())
        .filter(|s| s.len() <= 255 && !s.to_ascii_lowercase().contains("claude"))
        .take(300)
        .map(str::to_string)
        .collect();
    if list.is_empty() {
        return Err("没有可用模型".into());
    }
    Ok(list)
}
fn json_request(seat: &Seat, base: &str, prompt: &str, inputs: &[Arc<Vec<u8>>], describe: bool) -> (String, Value) {
    let pictures: Vec<_> = inputs.iter().map(|b| format!("data:image/png;base64,{}", STANDARD.encode(b.as_slice()))).collect();
    let n = seat.quantity.clamp(1, 4);
    if !describe && seat.image && base=="https://openrouter.ai/api/v1"{
        let mut contents=vec![json!({"type":"text","text":prompt})];
        contents.extend(pictures.into_iter().map(|s|json!({"type":"image_url","image_url":{"url":s}})));
        let modalities=if seat.model.starts_with("google/"){json!(["image","text"])}else{json!(["image"])};
        return (format!("{base}/chat/completions"),json!({"model":seat.model,"messages":[{"role":"user","content":contents}],"modalities":modalities,"n":n}));
    }
    if describe || !seat.image {
        let mut contents = vec![json!({"type":"text","text":prompt})];
        contents.extend(pictures.into_iter().map(|s| json!({"type":"image_url","image_url":{"url":s}})));
        return (format!("{base}/chat/completions"), json!({"model":seat.model,"messages":[{"role":"user","content":contents}]}));
    }
    match seat.protocol {
        1 => {
            let mut body = json!({"model":seat.model,"prompt":prompt,"response_format":"b64_json","size":"2K","watermark":seat.watermark});
            if !pictures.is_empty() {
                body["image"] = if pictures.len() == 1 { json!(pictures[0]) } else { json!(pictures) };
            }
            if n > 1 {
                body["sequential_image_generation"] = json!("auto");
                body["sequential_image_generation_options"] = json!({"max_images":n});
            }
            (format!("{base}/images/generations"), body)
        }
        2 => {
            let mut contents: Vec<_> = pictures.into_iter().map(|s| json!({"image":s})).collect();
            contents.push(json!({"text":prompt}));
            (
                format!("{base}/services/aigc/multimodal-generation/generation"),
                json!({"model":seat.model,"input":{"messages":[{"role":"user","content":contents}]},"parameters":{"n":n,"watermark":seat.watermark}}),
            )
        }
        _ => {
            let mut body = json!({"model":seat.model,"prompt":prompt,"n":n});
            if let Some(size)=seat.gpt_size(){body["size"]=json!(size);}
            if let Some(quality)=seat.gpt_quality(){body["quality"]=json!(quality);}
            if !seat.model.starts_with("gpt-image") {
                body["response_format"] = json!("b64_json");
            }
            (format!("{base}/images/generations"), body)
        }
    }
}
fn multipart(seat: &Seat, prompt: &str, inputs: &[Arc<Vec<u8>>], guide: Option<(&str, &[u8])>, size: Option<&str>) -> Result<(String, Vec<u8>), String> {
    let boundary = "----PhotoCraftStudioBoundary2898ccebfc84";
    let mut data = Vec::new();
    let count = seat.quantity.clamp(1, 4).to_string();
    let mut fields = vec![("model", seat.model.as_str()), ("prompt", prompt), ("n", &count)];
    if let Some(s) = size.or_else(|| seat.gpt_size()) {
        fields.push(("size", s));
    }
    if size.is_some() && seat.model.starts_with("gpt-image") {
        fields.extend([("quality","high"), ("background","opaque")]);
        if seat.model.starts_with("gpt-image-2.6-") || seat.model.starts_with("gpt-image-2.5-") {
            fields.push(("complexity","low"));
        }
    } else if let Some(q) = seat.gpt_quality() { fields.push(("quality",q)); }
    if !seat.model.starts_with("gpt-image") {
        fields.push(("response_format", "b64_json"));
    }
    for (name, value) in fields {
        if value.contains(boundary) {
            return Err("提示词包含请求分隔符".into());
        }
        data.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes());
    }
    let mut add = |name: &str, i: usize, bytes: &[u8]| {
        data.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"input{i}.png\"\r\nContent-Type: image/png\r\n\r\n").as_bytes(),
        );
        data.extend_from_slice(bytes);
        data.extend_from_slice(b"\r\n");
    };
    for (i, pic) in inputs.iter().enumerate() {
        add(if seat.model.starts_with("gpt-image") || inputs.len() > 1 { "image[]" } else { "image" }, i, pic);
    }
    if let Some((field, m)) = guide {
        add(field, inputs.len(), m);
    }
    data.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Ok((format!("multipart/form-data; boundary={boundary}"), data))
}
fn read_image(item: &Value) -> Result<Vec<u8>, String> {
    let data = item["b64_json"].as_str().or_else(||item["image_url"]["url"].as_str()).or_else(|| item["image"].as_str()).or_else(|| item["url"].as_str()).ok_or("缺少图像")?;
    if let Some(path) = data.strip_prefix("https://") {
        // Signed output URLs are accepted only on the providers' delivery domains.
        let host = path.split('/').next().unwrap_or_default();
        if host.contains(['@', ':', '\\'])
            || ![".aliyuncs.com", ".volces.com", ".volccdn.com", ".openai.com", ".blob.core.windows.net", ".x.ai"].iter().any(|suffix| host.ends_with(suffix))
        {
            return Err("请将中转站配置为返回 b64_json 图像".into());
        }
        let mut response = agent().get(data).call().map_err(error)?;
        if !response.status().is_success() {
            return Err("图像下载未完成".into());
        }
        return response.body_mut().with_config().limit(32 * 1024 * 1024).read_to_vec().map_err(error);
    }
    STANDARD.decode(data.split_once(";base64,").map_or(data, |v| v.1)).map_err(|_| "图像数据无效".to_owned())
}
fn store_image(bytes: &[u8], name: &str, seq: usize, studio: bool) -> Result<PathBuf, String> {
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|_| "图像格式错误")?;
    let ext = match reader.format() {
        Some(image::ImageFormat::Png) => "png",
        Some(image::ImageFormat::Jpeg) => "jpg",
        Some(image::ImageFormat::WebP) => "webp",
        _ => return Err("不支持此图像格式".into()),
    };
    let (w, h) = reader.into_dimensions().map_err(|_| "图像尺寸无效")?;
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 36_000_000 {
        return Err("返回图像尺寸超限".into());
    }
    let root = config().join(if studio { "StudioCandidates" } else { "Candidates" });
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let prefix: String = name.chars().filter(|c| c.is_alphanumeric() || *c == '-').take(26).collect();
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let path = unused_export_path(&root, &format!("{prefix}-{stamp}-{seq}"), ext, |_| false);
    std::fs::File::create_new(&path).and_then(|mut f| f.write_all(bytes)).map_err(|_| "无法保存候选图")?;
    Ok(path)
}
pub(super) fn send(seat: &Seat, key: &str, prompt: &str, inputs: &[Arc<Vec<u8>>], mask: Option<&[u8]>, describe: bool, gpt_edit: Option<(bool,bool)>, studio: bool) -> Result<Reply, String> {
    if !seat.valid() || (key.trim().is_empty() && !seat.is_local()) {
        return Err("请先配置接口和密钥".into());
    }
    if inputs.iter().map(|v| v.len()).sum::<usize>() > 48 * 1024 * 1024 {
        return Err("发送图片过大，请缩小参考范围".into());
    }
    let base = seat.base.trim_end_matches('/');
    if base == super::ARK_PLAN && !super::SEED_PLAN_MODELS.contains(&seat.model.as_str()) {
        return Err("请在接口预设中选择 Agent Plan 支持的豆包模型".into());
    }
    let mut frame = None;
    let requested;
    let (url, mime, data) = if base!="https://openrouter.ai/api/v1" && seat.protocol == 0 && !inputs.is_empty() && seat.image && !describe {
        let mut prepared = inputs.to_vec();
        let mut instructions = prompt.to_owned();
        let mut size = None;
        let mut annotation = None;
        if let Some((remove,exact)) = gpt_edit {
            let src = image::load_from_memory(&inputs[0]).map_err(|_|"无法读取编辑区域")?.to_rgba8();
            let markup = seat.model.starts_with("gpt-image-2.6-") || seat.model.starts_with("gpt-image-2.5-");
            let (geometry, data, guide) = gpt::prepare(&src, mask, remove || !markup, exact)?;
            prepared[0] = Arc::new(data);
            size = Some(format!("{}x{}",geometry.size.0,geometry.size.1));
            frame = Some(geometry);
            instructions.push_str("\n第一张图是待编辑的原图。保持整幅画面的尺寸比例、构图和未修改部分的位置不变。");
            if prepared.len()>1 { instructions.push_str("其余图片仅供参考。"); }
            if matches!(&guide, Some(("markup",_))) {
                instructions.push_str("只编辑红色轮廓内的区域。返回完整画面，不保留红色标注。");
            }
            annotation = guide;
        }
        let guide = if gpt_edit.is_some() {
            annotation.as_ref().map(|(name, data)| (*name, data.as_slice()))
        } else { mask.map(|m| ("mask",m)) };
        let (kind, bytes) = multipart(seat, &instructions, &prepared, guide, size.as_deref())?;
        requested = size.or_else(|| seat.gpt_size().map(str::to_owned));
        (format!("{base}/images/edits"), kind, bytes)
    } else {
        let (url, v) = json_request(seat, base, prompt, inputs, describe);
        requested = v.get("size").or_else(|| v.pointer("/parameters/size"))
            .and_then(Value::as_str).map(str::to_owned);
        (url, "application/json".to_owned(), v.to_string().into_bytes())
    };
    let request = agent().post(url).header("Content-Type", mime);
    let request = if key.trim().is_empty() { request } else { request.header("Authorization", format!("Bearer {}", key.trim())) };
    let mut response = request.config().http_status_as_error(false).build().send(data.as_slice()).map_err(error)?;
    drop(data);
    let status = response.status().as_u16();
    if status == 404 {
        let raw = response.body_mut().with_config().limit(64 * 1024).read_to_vec().unwrap_or_default();
        if String::from_utf8_lossy(&raw).to_ascii_lowercase().contains("has not activated the model") {
            return Err("当前账号尚未开通所选模型。请用此密钥所属账号登录火山方舟控制台，开通该模型后重试，或切换到已开通的模型。".into());
        }
    }
    if status >= 400 {
        return Err(error(ureq::Error::StatusCode(status)));
    }
    if !response.status().is_success() {
        return Err("请使用最终服务地址，未跟随重定向".into());
    }
    let data = response.body_mut().with_config().limit(LIMIT).read_to_vec().map_err(error)?;
    let v: Value = serde_json::from_slice(&data).map_err(|_| "回复格式错误")?;
    let usage = v["usage"]["total_tokens"].as_u64().or_else(|| v["usage"]["output_tokens"].as_u64());
    if describe || !seat.image {
        let text = v["choices"][0]["message"]["content"].as_str().ok_or("缺少文本")?.chars().take(24000).collect();
        return Ok(Reply { images: vec![], text, usage, dimensions: None, cost: None });
    }
    let items = v["data"].as_array().or_else(||v["choices"][0]["message"]["images"].as_array()).or_else(|| v["output"]["choices"][0]["message"]["content"].as_array()).ok_or("服务未返回图像")?;
    let mut images = Vec::new();
    let mut sizes = Vec::new();
    for (n, item) in items
        .iter()
        .filter(|p| p.get("image_url").is_some() || p.get("image").is_some() || p.get("url").is_some() || p.get("b64_json").is_some())
        .take(seat.quantity.clamp(1, 4) as usize)
        .enumerate()
    {
        let mut bytes = read_image(item)?;
        let dims=image::ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format().map_err(|_|"图像格式错误")?.into_dimensions().map_err(|_|"图像尺寸无效")?;
        if dims.0==0 || dims.1==0 || u64::from(dims.0)*u64::from(dims.1)>36_000_000 {return Err("返回图像尺寸超限".into());}
        sizes.push(dims);
        if let Some(geometry) = &frame {
            let pic = image::load_from_memory(&bytes).map_err(|_|"无法读取返图")?.to_rgba8();
            bytes = pixels::png(&geometry.restore(&pic)?)?;
        }
        images.push(store_image(&bytes, if studio { &seat.model } else { &seat.name }, n, studio)?);
    }
    if images.is_empty() {
        return Err("服务未返回可用图像".into());
    }
    let dimensions = Some(output_dimensions(requested.as_deref(), &sizes));
    Ok(Reply { images, text: String::new(), usage, dimensions, cost: price::estimate(seat, &v, inputs, &sizes) })
}

#[cfg(test)]
mod station_tests{
    use super::*;
    #[test]
    fn plan_endpoint_and_ids() {
        let mut seat=Seat::preset(1);
        seat.base=format!("{ARK_PLAN}/images/generations/");
        seat.normalize_image_endpoint();
        assert_ne!(seat.account(1),Seat::preset(1).account(1));
        assert_eq!(seat.model,SEED_PLAN_MODELS[0]);
        assert_eq!(seat.alternatives.len(),3);
        for id in SEED_PLAN_MODELS {
            seat.model=id.into();
            let (url,body)=json_request(&seat,&seat.base,"test",&[],false);
            assert_eq!(url,format!("{ARK_PLAN}/images/generations"));
            assert_eq!(body["model"],id);
            assert_eq!(body["watermark"],false);
        }
    }
    #[test]
    fn generation_and_edit_watermark_flags(){
        for i in [1,2]{
            let seat=Seat::preset(i);
            for pics in [vec![],vec![Arc::new(vec![1,2,3])]]{
                let (_,body)=json_request(&seat,&seat.base,"test",&pics,false);
                let flag=if i==1 {&body["watermark"]}else{&body["parameters"]["watermark"]};
                assert_eq!(flag.as_bool(),Some(false));
            }
        }
    }
}

// Keep provider presets such as 2K distinct from decoded pixel dimensions.
fn output_dimensions(request: Option<&str>, sizes: &[(u32, u32)]) -> String {
    let request = request.unwrap_or("自动").replace('x', "×");
    let returned = sizes.iter().map(|(w, h)| format!("{w}×{h}")).collect::<Vec<_>>();
    format!("请求 {request} · 返图 {}", returned.join("、"))
}

#[test]
fn task_dimensions_preserve_provider_choices() {
    assert_eq!(output_dimensions(Some("2K"), &[(2048, 1536), (1536, 2048)]),
        "请求 2K · 返图 2048×1536、1536×2048");
    assert_eq!(output_dimensions(None, &[(640, 480)]), "请求 自动 · 返图 640×480");
    assert_eq!(output_dimensions(Some("1024x1024"), &[(512, 512)]),
        "请求 1024×1024 · 返图 512×512");
}
