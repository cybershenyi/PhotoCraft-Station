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
}
fn error(e: ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(401 | 403) => "认证失败，请检查当前账户密钥及权限".into(),
        ureq::Error::StatusCode(429) => "请求过于频繁或额度不足".into(),
        ureq::Error::StatusCode(code) => format!("服务返回 HTTP {code}"),
        _ => "请求失败，请检查网络、模型和接口地址".into(),
    }
}
fn agent() -> ureq::Agent {
    ureq::Agent::new_with_config(ureq::Agent::config_builder().proxy(None).timeout_global(Some(Duration::from_secs(300))).max_redirects(0).build())
}
pub(super) fn models(base: &str, key: &str) -> Result<Vec<String>, String> {
    let mut response = agent().get(format!("{}/models", base.trim_end_matches('/'))).header("Authorization", format!("Bearer {key}")).call().map_err(error)?;
    let raw = response.body_mut().with_config().limit(2 * 1024 * 1024).read_to_vec().map_err(error)?;
    let json: Value = serde_json::from_slice(&raw).map_err(|_| "模型列表无法读取")?;
    let list: Vec<_> = json["data"]
        .as_array()
        .ok_or("缺少模型列表")?
        .iter()
        .filter_map(|v| v["id"].as_str())
        .filter(|s| s.len() <= 255)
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
    if describe || !seat.image {
        let mut contents = vec![json!({"type":"text","text":prompt})];
        contents.extend(pictures.into_iter().map(|s| json!({"type":"image_url","image_url":{"url":s}})));
        return (format!("{base}/chat/completions"), json!({"model":seat.model,"messages":[{"role":"user","content":contents}]}));
    }
    match seat.protocol {
        1 => {
            let mut body = json!({"model":seat.model,"prompt":prompt,"response_format":"b64_json","size":"2K"});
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
                json!({"model":seat.model,"input":{"messages":[{"role":"user","content":contents}]},"parameters":{"n":n}}),
            )
        }
        _ => {
            let mut body = json!({"model":seat.model,"prompt":prompt,"n":n});
            if !seat.model.starts_with("gpt-image") {
                body["response_format"] = json!("b64_json");
            }
            (format!("{base}/images/generations"), body)
        }
    }
}
fn multipart(seat: &Seat, prompt: &str, inputs: &[Arc<Vec<u8>>], mask: Option<&[u8]>) -> Result<(String, Vec<u8>), String> {
    let boundary = "----PhotoCraftStudioBoundary2898ccebfc84";
    let mut data = Vec::new();
    let count = seat.quantity.clamp(1, 4).to_string();
    let mut fields = vec![("model", seat.model.as_str()), ("prompt", prompt), ("n", &count)];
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
        add(if inputs.len() > 1 { "image[]" } else { "image" }, i, pic);
    }
    if let Some(m) = mask {
        add("mask", inputs.len(), m);
    }
    data.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Ok((format!("multipart/form-data; boundary={boundary}"), data))
}
fn read_image(item: &Value) -> Result<Vec<u8>, String> {
    let data = item["b64_json"].as_str().or_else(|| item["image"].as_str()).or_else(|| item["url"].as_str()).ok_or("缺少图像")?;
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
fn store_image(bytes: &[u8], name: &str, seq: usize) -> Result<PathBuf, String> {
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
    let root = config().join("Candidates");
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let prefix: String = name.chars().filter(|c| c.is_alphanumeric() || *c == '-').take(26).collect();
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let path = unused_export_path(&root, &format!("{prefix}-{stamp}-{seq}"), ext, |_| false);
    std::fs::File::create_new(&path).and_then(|mut f| f.write_all(bytes)).map_err(|_| "无法保存候选图")?;
    Ok(path)
}
pub(super) fn send(seat: &Seat, key: &str, prompt: &str, inputs: &[Arc<Vec<u8>>], mask: Option<&[u8]>, describe: bool) -> Result<Reply, String> {
    if !seat.valid() || (key.trim().is_empty() && !seat.is_local()) {
        return Err("请先配置接口和密钥".into());
    }
    if inputs.iter().map(|v| v.len()).sum::<usize>() > 48 * 1024 * 1024 {
        return Err("发送图片过大，请缩小参考范围".into());
    }
    let base = seat.base.trim_end_matches('/');
    let (url, mime, data) = if seat.protocol == 0 && !inputs.is_empty() && seat.image && !describe {
        let (kind, bytes) = multipart(seat, prompt, inputs, mask)?;
        (format!("{base}/images/edits"), kind, bytes)
    } else {
        let (url, v) = json_request(seat, base, prompt, inputs, describe);
        (url, "application/json".to_owned(), v.to_string().into_bytes())
    };
    let request = agent().post(url).header("Content-Type", mime);
    let request = if key.trim().is_empty() { request } else { request.header("Authorization", format!("Bearer {}", key.trim())) };
    let mut response = request.send(data.as_slice()).map_err(error)?;
    drop(data);
    if !response.status().is_success() {
        return Err("请使用最终服务地址，未跟随重定向".into());
    }
    let data = response.body_mut().with_config().limit(LIMIT).read_to_vec().map_err(error)?;
    let v: Value = serde_json::from_slice(&data).map_err(|_| "回复格式错误")?;
    let usage = v["usage"]["total_tokens"].as_u64().or_else(|| v["usage"]["output_tokens"].as_u64());
    if describe || !seat.image {
        let text = v["choices"][0]["message"]["content"].as_str().ok_or("缺少文本")?.chars().take(24000).collect();
        return Ok(Reply { images: vec![], text, usage });
    }
    let items = v["data"].as_array().or_else(|| v["output"]["choices"][0]["message"]["content"].as_array()).ok_or("服务未返回图像")?;
    let mut images = Vec::new();
    for (n, item) in items
        .iter()
        .filter(|p| p.get("image").is_some() || p.get("url").is_some() || p.get("b64_json").is_some())
        .take(seat.quantity.clamp(1, 4) as usize)
        .enumerate()
    {
        let bytes = read_image(item)?;
        images.push(store_image(&bytes, &seat.name, n)?);
    }
    if images.is_empty() {
        return Err("服务未返回可用图像".into());
    }
    Ok(Reply { images, text: String::new(), usage })
}
