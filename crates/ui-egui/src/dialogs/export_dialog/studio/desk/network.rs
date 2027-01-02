//! Provider adapters. Keys are never persisted with account JSON. Authenticated
//! requests reject redirects. Image downloads use a fresh unauthenticated request.
use super::*;
mod tasks;
mod upload;
pub(super) use upload::{SUBMITTING, RECEIVING};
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
        ureq::Error::StatusCode(413)=>"上传内容过大（HTTP 413），请缩小选区或参考图".into(),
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
// Never echo free-form provider messages, which may contain keys, data URLs or prompt text.
fn invalid_request(status:u16,raw:&[u8])->String{
    let body:Value=serde_json::from_slice(raw).unwrap_or_default();
    let e=body.get("error").unwrap_or(&body);
    let code=e["code"].as_str().or_else(||e["type"].as_str()).unwrap_or_default();
    let param=e["param"].as_str().unwrap_or_default();
    let msg=e["message"].as_str().unwrap_or_default().to_lowercase();
    let reason=match code{
        "content_policy_violation"|"moderation_blocked"|"safety_violations"=>"服务商内容审核未通过",
        "invalid_image"|"invalid_image_format"|"image_parse_error"=>"无法解析输入图片，请检查图片格式",
        "image_too_large"|"invalid_image_size"=>"输入图片尺寸或体积超限",
        "unsupported_parameter"|"unsupported_value"=>"该模型不支持这个参数或取值",
        "model_not_found"=>"模型不可用，请检查模型 ID 和权限",
        _ if msg.contains("safety system")||msg.contains("content policy")=>"服务商内容审核未通过",
        _=>"服务商拒绝了请求"
    };
    let mut out=format!("{reason} · HTTP {status}");
    for s in [code,param] {
        if !s.is_empty() && s.len()<=52 && s.bytes().all(|b|b.is_ascii_alphanumeric()||b"._[]".contains(&b)) {out.push_str(" · ");out.push_str(s);}
    }
    out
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
pub(super) fn models(base: &str, key: &str, gemini: bool) -> Result<Vec<String>, String> {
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
    let base=base.trim_end_matches('/');
    let base = if base == "https://dashscope.aliyuncs.com/compatible-mode/v1" {
        "https://dashscope.aliyuncs.com/api/v1"
    } else { base };
    let google = gemini || base == GEMINI;
    let dash = base.ends_with(".aliyuncs.com/api/v1");
    let client = agent();
    let mut ids = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut token = String::new();
    for page in 1..=64 {
        let mut req = client.get(format!("{base}/models"));
        if base == BFL {
            req = client.get("https://api.bfl.ai/openapi.json");
        } else if google {
            req = req.header("x-goog-api-key", key).query("pageSize", "100");
            if !token.is_empty() { req = req.query("pageToken", &token); }
        } else {
            req = req.header("Authorization", format!("Bearer {key}"));
            if dash {
                req = req.query("name", "qwen-image").query("page_size", "100").query("page_no", page.to_string());
            }
        }
        let mut response = req.call().map_err(error)?;
        let raw = response.body_mut().with_config().limit(16 * 1024 * 1024).read_to_vec().map_err(error)?;
        let json: Value = serde_json::from_slice(&raw).map_err(|_| "模型列表无法读取")?;
        let list = parse_model_list(if google { GEMINI } else { base }, &json)?;
        ids.extend(list.into_iter().filter(|id| seen.insert(id.clone())));
        let next = json["nextPageToken"].as_str().unwrap_or("");
        if google && !next.is_empty() {
            if next == token { return Err("模型列表分页异常，请稍后重试".into()); }
            token = next.to_owned();
        } else if !(dash && more_dash_models(&json, page)) {
            return if ids.is_empty() { Err("未获取到在线模型列表，仍可使用已配置的模型。".into()) } else { Ok(ids) };
        }
    }
    Err("模型列表分页异常，请稍后重试".into())
}

fn more_dash_models(json: &Value, page: u64) -> bool {
    let out = &json["output"];
    let size = out["page_size"].as_u64().unwrap_or(100);
    size > 0 && out["page_no"].as_u64().unwrap_or(page) == page
        && page.saturating_mul(size) < out["total"].as_u64().unwrap_or(0)
}

fn parse_model_list(base: &str, json: &Value) -> Result<Vec<String>, String> {
    if base == BFL {
        let paths = json["paths"].as_object().ok_or("未获取到 FLUX 公开模型目录")?;
        return Ok(paths.iter().filter_map(|(path, spec)| {
            let id = path.strip_prefix("/v1/")?;
            (spec["post"].is_object() && id.starts_with("flux-") && !id.contains("video")
                && !id.contains('/') && !id.contains("finetuned") && !id.ends_with("-fill")
                && !id.ends_with("-expand")).then(|| id.to_owned())
        }).collect());
    }
    let dash = json["output"]["models"].as_array();
    let rows = dash.or_else(|| json["data"].as_array()).or_else(|| json["models"].as_array())
        .or_else(|| json.as_array()).ok_or("未获取到在线模型列表，仍可使用已配置的模型。")?;
    Ok(rows.iter().filter_map(|row| {
        let raw = row.as_str().or_else(|| row["model"].as_str()).or_else(|| row["id"].as_str())
            .or_else(|| row["name"].as_str())?.trim();
        let id = raw.strip_prefix("models/").unwrap_or(raw);
        if id.is_empty() || id.len() > 255 || suspect_key(id) || id.contains(char::is_whitespace) { return None; }
        let lower = id.to_ascii_lowercase();
        if lower.contains("claude") { return None; }
        if dash.is_some() && !lower.starts_with("qwen-image") { return None; }
        if matches!(base, GEMINI | HY) && !lower.contains("image") && !lower.contains("banana")
            && !row["outputModalities"].as_array().is_some_and(|m| m.iter().any(|v| v=="IMAGE")) { return None; }
        Some(id.to_owned())
    }).collect())
}
fn json_request(seat:&Seat,base:&str,prompt:&str,inputs:&[Arc<Vec<u8>>],describe:bool)->(String,Value){
    let (url,mut body)=request_body(seat,base,prompt,inputs,describe);
    if !describe && seat.image && let Some(size)=seat.size_for(&seat.model){
        match base {
            GEMINI=>body["generationConfig"]["imageConfig"]=json!({"imageSize":size}),
            BFL=>if let Some((w,h))=size.split_once('x'){
                body["width"]=json!(w.parse::<u32>().unwrap());
                body["height"]=json!(h.parse::<u32>().unwrap());
            },
            HY=>body["size"]=json!(size),
            GROK|XAI=>body["resolution"]=json!(size),
            _ if seat.protocol==1=>body["size"]=json!(size),
            _ if seat.protocol==2=>body["parameters"]["size"]=json!(size.replace('x',"*")),
            _=>{}
        }
    }
    (url,body)
}
fn request_body(seat: &Seat, base: &str, prompt: &str, inputs: &[Arc<Vec<u8>>], describe: bool) -> (String, Value) {
    let optimize = base == "https://api.openai.com/v1" && seat.model.starts_with("gpt-image") && seat.image && !describe;
    let pictures: Vec<_> = inputs.iter().map(|b| {
        if optimize && let Some((mime, data)) = upload::part(b, true) {
            return format!("data:image/{mime};base64,{}", STANDARD.encode(data));
        }
        format!("data:image/png;base64,{}", STANDARD.encode(b.as_slice()))
    }).collect();
    let n = seat.quantity.clamp(1, 4);
    if seat.image && !describe {
        match base {
            "https://api.openai.com/v1" if !inputs.is_empty() && seat.model.starts_with("gpt-image")=>{
                let images:Vec<_>=pictures.into_iter().map(|data|json!({"image_url":data})).collect();
                let mut body=json!({"model":seat.model,"prompt":prompt,"images":images});
                if n>1 {body["n"]=json!(n);}
                if let Some(size)=seat.gpt_size(){body["size"]=json!(size);}
                if let Some(q)=seat.gpt_quality(){body["quality"]=json!(q);}
                return (format!("{base}/images/edits"),body);
            }
            _ if base==GEMINI || seat.protocol==5=>{
                let mut parts=vec![json!({"text":prompt})];
                parts.extend(inputs.iter().map(|im|json!({"inlineData":{"mimeType":"image/png","data":STANDARD.encode(im.as_slice())}})));
                return (format!("{base}/models/{}:generateContent",seat.model),json!({"contents":[{"role":"user","parts":parts}],"generationConfig":{"responseModalities":["TEXT","IMAGE"]}}));
            }
            BFL=>{
                let mut body=json!({"prompt":prompt,"output_format":"png"});
                for (i,pic) in inputs.iter().enumerate(){
                    let name=if i==0{"input_image".to_owned()}else{format!("input_image_{}",i+1)};
                    body[name]=json!(STANDARD.encode(pic.as_slice()));
                }
                return (format!("{base}/{}",seat.model),body);
            }
            HY=>{
                let mut content=vec![json!({"type":"text","text":prompt})];
                content.extend(pictures.into_iter().map(|p|json!({"type":"image_url","image_url":{"url":p}})));
                return (format!("{base}/wand/hunyuan-image/generation"),json!({"model":seat.model,"task_type":if inputs.is_empty(){"text2image"}else{"image2image"},"messages":[{"role":"user","content":content}]}));
            }
            GROK|XAI if !pictures.is_empty()=>{
                let mut body=json!({"model":seat.model,"prompt":prompt,"n":n,"response_format":"b64_json"});
                let mut images:Vec<_>=pictures.into_iter().map(|url|json!({"type":"image_url","url":url})).collect();
                if images.len()==1{body["image"]=images.remove(0);}else{body["images"]=json!(images);}
                return (format!("{base}/images/edits"),body);
            }
            _=>{}
        }
    }
    if !describe && seat.image && (base=="https://openrouter.ai/api/v1" || seat.protocol==4){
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
            let base = if base == "https://dashscope.aliyuncs.com/compatible-mode/v1" {
                "https://dashscope.aliyuncs.com/api/v1"
            } else { base };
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
    let optimize = seat.base.trim_end_matches('/') == "https://api.openai.com/v1" && seat.model.starts_with("gpt-image");
    let mut add = |name: &str, i: usize, bytes: &[u8], allow_jpeg: bool| -> Result<(), String> {
        let encoded = if optimize { upload::part(bytes, allow_jpeg) } else { None };
        let (mime, bytes) = encoded.as_ref().map_or(("png", bytes), |(mime, data)| (*mime, data.as_slice()));
        let ext = if mime == "jpeg" { "jpg" } else { "png" };
        if optimize && data.len() + bytes.len() > upload::MAX_BODY {
            return Err("压缩后上传仍超过 48 MiB，请减少参考图或缩小选区（未提交）".into());
        }
        data.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"input{i}.{ext}\"\r\nContent-Type: image/{mime}\r\n\r\n").as_bytes(),
        );
        data.extend_from_slice(bytes);
        data.extend_from_slice(b"\r\n");
        Ok(())
    };
    for (i, pic) in inputs.iter().enumerate() {
        add(if seat.model.starts_with("gpt-image") || inputs.len() > 1 { "image[]" } else { "image" }, i, pic, i != 0 || !matches!(guide, Some(("mask", _))))?;
    }
    if let Some((field, m)) = guide {
        add(field, inputs.len(), m, false)?;
    }
    data.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Ok((format!("multipart/form-data; boundary={boundary}"), data))
}
fn read_image(item: &Value, origin:&str) -> Result<Vec<u8>, String> {
    let data = item["image_url"].as_str().or_else(||item["b64_json"].as_str()).or_else(||item["image_url"]["url"].as_str()).or_else(|| item["image"].as_str()).or_else(|| item["url"].as_str()).ok_or("缺少图像")?;
    if let Some(path) = data.strip_prefix("https://") {
        // Signed output URLs are accepted only on the providers' delivery domains.
        let host = path.split('/').next().unwrap_or_default();
        if host.contains(['@', ':', '\\', '?', '#']) || host.is_empty()
            || (origin.strip_prefix("https://").and_then(|s| s.split('/').next()) != Some(host)
            && !(origin==HY && host.starts_with("aigc-output-image-file-") && host.ends_with(".cos.ap-guangzhou.myqcloud.com"))
            && !(matches!(origin,"https://api.hiapi.sh/v1"|"https://api.hiapi.ai/v1") && (host.ends_with(".hiapi.ai") || host.ends_with(".hiapi.sh")))
            && !(origin==BFL && (host.ends_with(".bfl.ai")||host.ends_with(".bfl.delivery")))
            && ![".aliyuncs.com", ".volces.com", ".volccdn.com", ".openai.com", ".blob.core.windows.net", ".x.ai"].iter().any(|suffix| host.ends_with(suffix)))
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
fn gemini_images(v:&Value)->Vec<Value>{
    v["candidates"].as_array().into_iter().flatten()
        .flat_map(|c|c["content"]["parts"].as_array().into_iter().flatten())
        .filter(|p|p["thought"]!=true)
        .filter_map(|p|p["inlineData"]["data"].as_str().or_else(||p["inline_data"]["data"].as_str()))
        .map(|b|json!({"b64_json":b})).collect()
}

fn poll_flux(v:&Value,key:&str)->Result<Value,String>{
    let url=v["polling_url"].as_str().ok_or("FLUX 未返回任务地址")?;
    let (host,path)=url.strip_prefix("https://").and_then(|u|u.split_once('/')).ok_or("无效的 FLUX 任务地址")?;
    if !host.ends_with(".bfl.ai")||!host.bytes().all(|b|b.is_ascii_alphanumeric()||b".-".contains(&b))||!path.starts_with("v1/get_result?"){
        return Err("已拒绝非官方 FLUX 任务地址".into());
    }
    let client=agent();
    for _ in 0..120 {
        std::thread::sleep(Duration::from_secs(2));
        let mut r=client.get(url).header("x-key",key).call().map_err(error)?;
        let bytes=r.body_mut().with_config().limit(1024*1024).read_to_vec().map_err(error)?;
        let item:Value=serde_json::from_slice(&bytes).map_err(|_|"FLUX 任务格式错误")?;
        match item["status"].as_str(){
            Some("Ready")=>return Ok(json!({"url":item["result"]["sample"]})),
            Some("Pending"|"Processing")=>continue,
            _=>return Err("FLUX 未能完成任务，请检查任务状态".into()),
        }
    }
    Err("FLUX 等待超时".into())
}
pub(super) fn send(seat: &Seat, key: &str, prompt: &str, inputs: &[Arc<Vec<u8>>], mask: Option<&[u8]>, describe: bool, gpt_edit: Option<(bool,bool)>, studio: bool, state:&std::sync::atomic::AtomicU8) -> Result<Reply, String> {
    if !seat.valid() || (key.trim().is_empty() && !seat.is_local()) {
        return Err("请先配置接口和密钥".into());
    }
    if suspect_key(&seat.model) || (!key.trim().is_empty() && seat.model.trim()==key.trim()) {
        return Err("模型 ID 疑似密钥，请先移除或修改".into());
    }
    let openai = seat.base.trim_end_matches('/') == "https://api.openai.com/v1"
        && seat.model.starts_with("gpt-image") && seat.image && !describe && !seat.tasks_api();
    if !openai && inputs.iter().map(|v| v.len()).sum::<usize>() > upload::MAX_BODY {
        return Err("发送图片过大，请缩小参考范围".into());
    }
    let base = seat.base.trim_end_matches('/');
    if base == super::ARK_PLAN && !super::SEED_PLAN_MODELS.contains(&seat.model.as_str()) {
        return Err("请在接口预设中选择 Agent Plan 支持的豆包模型".into());
    }
    if matches!(base,GEMINI|BFL|HY) && describe{return Err("该官方图像接口不支持此分析操作".into());}
    if (matches!(base,GEMINI|BFL)||seat.protocol==5) && (seat.model.is_empty()||!seat.model.bytes().all(|b|b.is_ascii_alphanumeric()||b"-_.".contains(&b))||seat.model.starts_with('.')){
        return Err("请使用官方模型 ID，不含路径前缀".into());
    }
    let mut frame = None;
    let requested;
    // Masked canvas edits keep the geometry-aware multipart path.
    let reference_json=studio && base=="https://api.openai.com/v1" && seat.model.starts_with("gpt-image") && mask.is_none() && gpt_edit.is_none();
    if suspect_key(&seat.model)||seat.model.trim().is_empty(){return Err("请先填写正确的模型 ID".into())}
    let submitted = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let started = Instant::now();
    let v:Value=if seat.tasks_api() && seat.image && !describe {
        requested=None;
        if !seat.visible_model(&seat.model,None){return Err("请选择图像模型".into())}
        tasks::run(seat,key,prompt,inputs,state)?
    }else{
    let (url, mime, data) = if !reference_json && !matches!(base,"https://openrouter.ai/api/v1"|GEMINI|BFL|HY|GROK|XAI) && matches!(seat.protocol,0|6) && !inputs.is_empty() && seat.image && !describe {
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
        requested = v.get("size").or_else(||v.get("resolution")).or_else(||v.pointer("/generationConfig/imageConfig/imageSize")).or_else(|| v.pointer("/parameters/size"))
            .and_then(Value::as_str).map(|s|s.replace('*',"x")).or_else(||Some(format!("{}x{}",v["width"].as_u64()?,v["height"].as_u64()?)));
        (url, "application/json".to_owned(), v.to_string().into_bytes())
    };
    let request = agent().post(url).header("Content-Type", mime);
    let request = if base==GEMINI || seat.protocol==5{request.header("x-goog-api-key",key.trim())}else if base==BFL{request.header("x-key",key.trim())}else if key.trim().is_empty() { request } else { request.header("Authorization", format!("Bearer {}", key.trim())) };
    use std::sync::atomic::Ordering;
    let mib = data.len() as f64 / 1048576.;
    if openai {
        if data.len() > upload::MAX_BODY {
            return Err(format!("上传内容 {mib:.1} MiB 超过上限，请减少参考图（未提交）"));
        }
        if state.compare_exchange(0, SUBMITTING, Ordering::Relaxed, Ordering::Relaxed).is_err() {
            return Err("已停止提交".into());
        }
    }
    let mut response = request.config().http_status_as_error(false).build().send(data.as_slice())
        .map_err(|e| if openai {format!("提交或等待响应失败（{mib:.1} MiB）· {}",error(e))} else {error(e)})?;
    drop(data);
    let status = response.status().as_u16();
    if openai {
        let phase = upload::phase_after_headers(status);
        let _ = state.compare_exchange(SUBMITTING, phase, Ordering::Relaxed, Ordering::Relaxed);
    }
    if status == 404 {
        let raw = response.body_mut().with_config().limit(64 * 1024).read_to_vec().unwrap_or_default();
        if String::from_utf8_lossy(&raw).to_ascii_lowercase().contains("has not activated the model") {
            return Err("当前账号尚未开通所选模型。请用此密钥所属账号登录火山方舟控制台，开通该模型后重试，或切换到已开通的模型。".into());
        }
    }
    if matches!(status,400|422){
        let raw=response.body_mut().with_config().limit(64*1024).read_to_vec().unwrap_or_default();
        return Err(invalid_request(status,&raw));
    }
    if status >= 400 {
        return Err(error(ureq::Error::StatusCode(status)));
    }
    if !response.status().is_success() {
        return Err("请使用最终服务地址，未跟随重定向".into());
    }
    let data = response.body_mut().with_config().limit(LIMIT).read_to_vec().map_err(|e| if openai {format!("读取返图失败 · {}", error(e))} else {error(e)})?;
    serde_json::from_slice(&data).map_err(|_| "回复格式错误")?
    };
    let tokens = receipt::Tokens::read(&v);
    let usage = tokens.total;
    if describe || !seat.image {
        let text = v["choices"][0]["message"]["content"].as_str().ok_or("缺少文本")?.chars().take(24000).collect();
        return Ok(Reply { images: vec![], text, usage, dimensions: None, cost: None });
    }
    let normalized=match base {
        _ if base==GEMINI || seat.protocol==5=>Some(gemini_images(&v)),
        HY=>Some(vec![json!({"url":v.pointer("/choices/0/delta/image/url").ok_or("混元未返回最终图片")?})]),
        BFL=>Some(vec![poll_flux(&v,key)?]),
        _=>None,
    };
    let items = normalized.as_ref().or_else(||v["data"].as_array()).or_else(||v["choices"][0]["message"]["images"].as_array()).or_else(||v["choices"][0]["message"]["content"].as_array()).or_else(|| v["output"]["choices"][0]["message"]["content"].as_array()).ok_or("服务未返回图像")?;
    let mut images = Vec::new();
    let mut sizes = Vec::new();
    let mut returned_bytes = Vec::new();
    for (n, item) in items
        .iter()
        .filter(|p| p.get("image_url").is_some() || p.get("image").is_some() || p.get("url").is_some() || p.get("b64_json").is_some())
        .take(seat.quantity.clamp(1, 4) as usize)
        .enumerate()
    {
        let mut bytes = read_image(item,base)?;
        let dims=image::ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format().map_err(|_|"图像格式错误")?.into_dimensions().map_err(|_|"图像尺寸无效")?;
        if dims.0==0 || dims.1==0 || u64::from(dims.0)*u64::from(dims.1)>36_000_000 {return Err("返回图像尺寸超限".into());}
        sizes.push(dims);
        returned_bytes.push(bytes.len());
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
    let seconds = started.elapsed().as_secs_f32();
    let cost = price::estimate(seat, &v, inputs, &sizes);
    let mut sent: Vec<_> = inputs.iter().map(|bytes| {
        image::ImageReader::new(std::io::Cursor::new(bytes.as_slice())).with_guessed_format().ok()?.into_dimensions().ok()
    }).collect();
    if let (Some(first), Some(geometry)) = (sent.first_mut(), &frame) {
        *first = Some(geometry.size);
    }
    for ((path, &returned), bytes) in images.iter().zip(&sizes).zip(returned_bytes) {
        let info = receipt::Receipt {
            avatar: seat.avatar, provider: seat.name.clone(),
            submitted: submitted.clone(), seconds, model: seat.model.clone(), inputs: sent.clone(),
            requested: requested.clone(), returned, bytes, count: images.len(), tokens, cost: cost.clone(),
        };
        if let Err(error) = info.save(path) {
            log::warn!("Could not save generation details: {error}");
        }
    }
    Ok(Reply { images, text: String::new(), usage, dimensions, cost })
}

#[cfg(test)]
mod station_tests{
    use super::*;
    #[test]
    fn missing_catalog_is_not_a_save_error() {
        let base = "https://dashscope.aliyuncs.com/api/v1";
        assert_eq!(parse_model_list(base, &json!({"output":{}})).unwrap_err(), "未获取到在线模型列表，仍可使用已配置的模型。");
        assert_eq!(parse_model_list(base, &json!({"data":[{"id":"qwen-image"}]})).unwrap(), ["qwen-image"]);
    }
    #[test]
    fn catalog_formats() {
        let body = json!({"output":{"page_no":1,"page_size":2,"total":3,"models":[{"model":"qwen-image-3.5"},{"model":"qwen3.5"}]}});
        assert_eq!(parse_model_list(BFL, &json!({"paths":{"/v1/flux-new":{"post":{}},"/v1/flux-video":{"post":{}}}})).unwrap(), ["flux-new"]);
        let mut seat = Seat::preset(2);
        seat.normalize_image_endpoint();
        seat.normalize_image_endpoint();
        assert_eq!(seat.model, "qwen-image-3.5");
        let presets = ["qwen-image-3.5", "qwen-image-3.0-pro", "qwen-image-2.1-turbo"];
        assert_eq!(seat.model_choices(2), presets);
        seat.alternatives = presets[..2].iter().map(|s| s.to_string()).collect();
        for id in presets {
            seat.model = id.into();
            assert_eq!(seat.model_choices(2), presets);
        }
        seat.alternatives.push("qwen-image-future".into());
        assert_eq!(seat.model_choices(2).len(), 4);
        seat.base = QWEN_PLAN.into();
        seat.model = QWEN_DEFAULT.into();
        assert!(!seat.model_choices(2).contains(&"qwen-image-2.1-turbo".into()));
        assert!(more_dash_models(&body, 1));
        assert!(!more_dash_models(&body, 2));
        assert_eq!(parse_model_list("", &body).unwrap(), ["qwen-image-3.5"]);
        assert_eq!(parse_model_list(GEMINI, &json!({"models":[{"name":"models/gemini-future-image"}]})).unwrap(), ["gemini-future-image"]);
        let rows: Vec<_> = (0..350).map(|i|json!({"id":format!("future-{i}")})).collect();
        assert_eq!(parse_model_list("", &json!({"data":rows})).unwrap().len(), 350);
        assert_eq!(parse_model_list("", &json!({"models":["flux-new",{"id":"doubao-seedream-new"}]})).unwrap(), ["flux-new","doubao-seedream-new"]);
    }
    #[test]
    fn native_image_routes(){
        for (id,suffix) in [(0,"/images/generations"),(1,"/images/generations"),(2,"/services/aigc/multimodal-generation/generation"),(4,"/images/edits"),(5,"/models/gemini-3.1-flash-image:generateContent"),(6,"/flux-2-pro"),(7,"/wand/hunyuan-image/generation")]{
            let s=Seat::preset(id);
            let pics=if id==0{vec![]}else{vec![Arc::new(vec![1,2,3])]};
            let (url,b)=json_request(&s,&s.base,"test",&pics,false);
            assert_eq!(url,format!("{}{suffix}",s.base));
            match id {
                4=>assert_eq!(b["image"]["type"],"image_url"),
                5=>assert_eq!(b["contents"][0]["parts"][1]["inlineData"]["data"],"AQID"),
                6=>assert_eq!(b["input_image"],"AQID"),
                7=>assert_eq!(b["task_type"],"image2image"),
                _=>assert_eq!(b["model"],s.model),
            }
        }
        let reply=json!({"candidates":[{"content":{"parts":[{"text":"hello"},{"inlineData":{"data":"AQID"}}]}}]});
        assert_eq!(gemini_images(&reply),[json!({"b64_json":"AQID"})]);
        assert!(poll_flux(&json!({"polling_url":"https://api.bfl.ai@invalid.example/v1/get_result?id=1"}),"").is_err());
    }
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

#[test]
fn creator_model_sizes_and_reference(){
    for (id,size,path,value) in [
      (0,"3840x2160","/size","3840x2160"),(1,"3840x2160","/size","3840x2160"),
      (2,"2048x2048","/parameters/size","2048*2048"),(4,"2k","/resolution","2k"),
      (5,"4K","/generationConfig/imageConfig/imageSize","4K"),(6,"1536x1024","/width","1536"),
      (7,"2048x2048","/size","2048x2048")]{
        let mut s=Seat::preset(id);
        if id==0 {s.model="gpt-image-2.5-sunburst".into();}
        let index=s.choices(&s.model).iter().position(|v|*v==size).unwrap();
        s.model_sizes.insert(s.model.clone(),index as u8+1);
        for images in [vec![],vec![Arc::new(vec![1,2,3])]] {
            let (url,body)=json_request(&s,&s.base,"test",&images,false);
            assert_eq!(body.pointer(path).unwrap().to_string().trim_matches('"'),value);
            if id==0 && !images.is_empty(){
                assert!(url.ends_with("/images/edits"));
                assert_eq!(body["images"][0]["image_url"],"data:image/png;base64,AQID");
                for field in ["mask","markup","quality","response_format","n"] {assert!(body.get(field).is_none());}
            }
        }
    }
    let err=invalid_request(400,br#"{"error":{"code":"content_policy_violation","message":"private","param":"images[0]"}}"#);
    assert!(err.contains("审核") && err.contains("images[0]") && !err.contains("private"));
}
