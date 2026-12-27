use serde_json::{Map, Value, json};
use std::{fs, path::Path};
const LIMIT: u64 = 16 * 1024 * 1024;

pub(super) fn path() -> std::path::PathBuf {
    super::super::config().join("quick-fields.json")
}

fn read(path: &Path) -> Result<Value, String> {
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > LIMIT {
        return Err("请选择不超过 16 MB 的训练库 JSON 文件".into());
    }
    serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?).map_err(|_| "训练库 JSON 无效".into())
}

fn profiles(src: &Value) -> Result<Map<String, Value>, String> {
    let raw = match src.get("format") {
        Some(v) if v == "glyphdesk-training-v1" => &src["profiles"],
        None => src,
        _ => return Err("不支持的训练库版本".into()),
    };
    let mut out = Map::new();
    for (id, profile) in raw.as_object().filter(|m| !m.is_empty()).ok_or("训练库为空")? {
        if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("样本标识无效".into());
        }
        let rows = profile.get("fields").unwrap_or(profile).as_array().filter(|a| !a.is_empty()).ok_or("训练样本缺少字段")?;
        let mut fields = vec![];
        for f in rows {
            // Never persist the sample's original text or images.
            let mut item = json!({});
            for name in ["x", "y", "w", "h"] {
                let min = if matches!(name, "w" | "h") { 0.001 } else { 0. };
                let n = f[name].as_f64().filter(|v| (min..=1e6).contains(v)).ok_or("字段坐标无效")?;
                item[name] = json!(n);
            }
            for name in ["font", "color"] {
                if !f[name].is_null() {
                    let s = f[name].as_str().filter(|s| s.len() <= 256).ok_or("字体或颜色无效")?;
                    item[name] = json!(s);
                }
            }
            if let Some(a) = f.get("defaultAlign").filter(|a| !a.is_null()).or_else(|| f.get("textAlign")).filter(|v| !v.is_null()) {
                if !matches!(a.as_str(), Some("left" | "center" | "right")) {
                    return Err("对齐方式无效".into());
                }
                item["defaultAlign"] = a.clone();
            }
            fields.push(item);
        }
        out.insert(id.to_ascii_lowercase(), Value::Array(fields));
    }
    Ok(out)
}
pub(super) fn import(src: &Value, dest: &Path) -> Result<Value, String> {
    let incoming = profiles(src)?;
    let count = incoming.len();
    let fields: usize = incoming.values().filter_map(Value::as_array).map(Vec::len).sum();
    let mut merged = if dest.try_exists().map_err(|e| e.to_string())? { profiles(&read(dest)?)? } else { Map::new() };
    let before = merged.len();
    merged.extend(incoming);
    let bytes = serde_json::to_vec(&merged).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err("合并后的训练库超过 16 MB".into());
    }
    fs::create_dir_all(dest.parent().ok_or("目录不可用")?).map_err(|e| e.to_string())?;
    let tmp = dest.with_extension("json.tmp");
    fs::write(&tmp, bytes).and_then(|_| fs::rename(tmp, dest)).map_err(|e| e.to_string())?;
    Ok(json!({"profiles":count,"fields":fields,"added":merged.len()-before,"total":merged.len(),"rescan":true}))
}
pub(super) fn choose() -> Option<Result<Value, String>> {
    let file = rfd::FileDialog::new().add_filter("训练库", &["json"]).pick_file()?;
    Some(read(&file).and_then(|v| import(&v, &path())))
}

#[test]
fn import_preserves_other_samples_and_rejects_invalid_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fields.json");
    for key in ["0", "1", "1"] {
        let src = json!({"format":"glyphdesk-training-v1","profiles":{(key.repeat(64)):{"fields":[{"x":10,"y":20,"w":50,"h":30,"font":"Inter","original":"Private","textAlign":"center"}]}}});
        import(&src, &path).unwrap();
    }
    let data = read(&path).unwrap();
    assert_eq!(data.as_object().unwrap().len(), 2);
    assert_eq!(data["0".repeat(64)][0]["defaultAlign"], "center");
    assert!(!data.to_string().contains("Private"));
    assert!(import(&json!({"bad":[]}), &path).is_err());
    assert_eq!(data, read(&path).unwrap());
}
