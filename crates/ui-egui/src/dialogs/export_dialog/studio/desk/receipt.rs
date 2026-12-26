//! One local receipt per candidate. Never persist the prompt, credentials or provider response.
use super::*;

#[derive(Serialize, Deserialize, Default, Clone, Copy)]
pub(super) struct Tokens {
    input: Option<u64>,
    output: Option<u64>,
    pub total: Option<u64>,
}

impl Tokens {
    pub fn read(v: &Value) -> Self {
        let usage = &v["usage"];
        let meta = &v["usageMetadata"];
        let input = usage["input_tokens"].as_u64().or_else(|| usage["prompt_tokens"].as_u64()).or_else(|| meta["promptTokenCount"].as_u64());
        let output = usage["output_tokens"].as_u64().or_else(|| usage["completion_tokens"].as_u64()).or_else(|| meta["candidatesTokenCount"].as_u64());
        let total = meta["totalTokenCount"].as_u64().or_else(|| usage["total_tokens"].as_u64()).or_else(|| input?.checked_add(output?));
        Self { input, output, total }
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Receipt {
    #[serde(default)]
    pub avatar: Option<usize>,
    #[serde(default)]
    pub provider: String,
    pub submitted: String,
    pub seconds: f32,
    pub model: String,
    pub inputs: Vec<Option<(u32, u32)>>,
    pub requested: Option<String>,
    pub returned: (u32, u32),
    pub bytes: usize,
    pub count: usize,
    pub tokens: Tokens,
    pub cost: Option<String>,
}

fn location(path: &Path) -> Option<PathBuf> {
    let mut name = path.file_name()?.to_owned();
    name.push(".json");
    Some(config().join("ImageReceipts").join(name))
}

impl Receipt {
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let Some(file) = location(path) else { return Ok(()) };
        std::fs::create_dir_all(config().join("ImageReceipts"))?;
        std::fs::write(file, serde_json::to_vec(self)?)
    }

    pub fn load(path: &Path) -> Option<Self> {
        serde_json::from_slice(&std::fs::read(location(path)?).ok()?).ok()
    }

    pub fn describe(&self, zh: bool) -> String {
        let missing = if zh { "未提供" } else { "N/A" };
        let num = |n: Option<u64>| n.map_or_else(|| missing.to_owned(), |n| n.to_string());
        let dims = |(w, h): (u32, u32)| format!("{w}×{h} px");
        let inputs = if self.inputs.is_empty() {
            if zh { "无输入图" } else { "No image" }.to_owned()
        } else {
            self.inputs.iter().map(|d| d.map_or_else(|| missing.to_owned(), dims)).collect::<Vec<_>>().join(" + ")
        };
        let requested = self.requested.as_deref().unwrap_or(if zh { "自动" } else { "Auto" });
        let size = super::output::file_size(self.bytes as u64);
        let cost = self.cost.as_deref().unwrap_or(if zh { "参考费用未提供" } else { "Cost unavailable" });
        let t = self.tokens;
        if zh {
            format!(
                "提交时间 {}  ·  耗时 {:.1} 秒  ·  {}\n提交 {}  ·  请求 {}  ·  原始返图 {}（{}）\n本次请求共 {} 张  ·  Token 合计 {}（输入 {}，输出 {}）  ·  {}",
                self.submitted,
                self.seconds,
                self.model,
                inputs,
                requested,
                dims(self.returned),
                size,
                self.count,
                num(t.total),
                num(t.input),
                num(t.output),
                cost
            )
        } else {
            format!(
                "Submitted {}  ·  {:.1} s  ·  {}\nInput {}  ·  Requested {}  ·  Response {} ({})\nRequest total · {} image(s)  ·  {} tokens ({} in, {} out)  ·  {}",
                self.submitted,
                self.seconds,
                self.model,
                inputs,
                requested,
                dims(self.returned),
                size,
                self.count,
                num(t.total),
                num(t.input),
                num(t.output),
                cost.replace("参考费用约 ", "Est. ")
            )
        }
    }
}

#[test]
fn token_counts_preserve_missing_and_provider_totals() {
    assert_eq!(Tokens::read(&json!({"usage":{"output_tokens":5}})).total, None);
    assert_eq!(Tokens::read(&json!({"usage":{"input_tokens":7,"output_tokens":5}})).total, Some(12));
    assert_eq!(Tokens::read(&json!({"usageMetadata":{"promptTokenCount":7,"candidatesTokenCount":5,"totalTokenCount":20}})).total, Some(20));
}
