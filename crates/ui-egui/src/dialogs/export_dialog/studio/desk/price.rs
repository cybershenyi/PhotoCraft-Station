// Reference amounts in the provider's currency, not an invoice. Use the raw
// output resolution before any local crop or resampling.
use super::*;

pub(super) fn estimate(seat: &Seat, response: &Value, inputs: &[Arc<Vec<u8>>], sizes: &[(u32, u32)]) -> Option<String> {
    let base = seat.base.trim_end_matches('/');
    let usage = &response["usage"];
    let n = sizes.len() as f64;
    if sizes.is_empty() {
        return None;
    }
    let money = |unit: &str, v: f64| {
        let digits = if v < 0.01 {
            4
        } else if unit == "¥" {
            2
        } else {
            3
        };
        Some(format!("参考费用约 {unit}{v:.digits$}"))
    };
    if base == "https://openrouter.ai/api/v1"
        && let Some(cost) = usage["cost"].as_f64().filter(|v| *v > 0.)
    {
        return money("US$", cost);
    }
    if seat.price > 0. {
        return money("¥", seat.price as f64 * n);
    }
    let model = seat.model.as_str();
    let pixels = |(w, h): &(u32, u32)| u64::from(*w) * u64::from(*h);
    if base == "https://ark.cn-beijing.volces.com/api/v3" && model.starts_with("doubao-seedream-5-5") {
        let mut total = inputs.len() as f64 * 0.05;
        for size in sizes {
            total += match pixels(size) {
                0..=2_610_000 => 0.13,
                2_610_001..=4_630_000 => 0.23,
                4_630_001..=8_300_000 => 0.52,
                _ => return None,
            };
        }
        return money("¥", total);
    }
    if base == "https://dashscope.aliyuncs.com/api/v1" && model == "qwen-image-2.1-turbo" {
        return money("¥", n * 0.1);
    }
    if base == "https://api.openai.com/v1"
        && matches!(model, "gpt-image-2.6-sunburst" | "gpt-image-2.6-flare" | "gpt-image-2.5-sunburst" | "gpt-image-2.5-flare")
    {
        let output = usage["output_tokens"].as_u64()?;
        let details = &usage["input_tokens_details"];
        let image = details["image_tokens"].as_u64().or_else(|| usage["input_tokens"].as_u64())?;
        let text = details["text_tokens"].as_u64().unwrap_or_default();
        return money("US$", (output as f64 * 30. + image as f64 * 8. + text as f64 * 5.) / 1_000_000.);
    }
    if base == "https://api.x.ai/v1" && model == "grok-imagine-image-2.0" {
        // The response need not indicate whether the provider chose low or medium.
        let mut low = inputs.len() as f64 * 0.01;
        for size in sizes {
            low += match pixels(size) {
                0..=1_600_000 => 0.04,
                1_600_001..=3_200_000 => 0.05,
                _ => 0.06,
            };
        }
        let high = low + 0.02 * n;
        return Some(format!("参考费用约 US${low:.2}–US${high:.2}"));
    }
    if base != "https://openrouter.ai/api/v1" {
        return None;
    }
    let sum = match model {
        "x-ai/grok-imagine-image-2.0" => inputs.len() as f64 * 0.01 + sizes.iter().map(|s| if pixels(s) <= 1_600_000 { 0.04 } else { 0.08 }).sum::<f64>(),
        "google/gemini-3.1-flash-image-preview" | "google/gemini-3.1-flash-image" => sizes
            .iter()
            .map(|s| match pixels(s) {
                0..=400_000 => 0.045,
                400_001..=1_600_000 => 0.067,
                1_600_001..=6_000_000 => 0.101,
                _ => 0.151,
            })
            .sum(),
        "black-forest-labs/flux.2-pro" => {
            let mp = |size: &(u32, u32)| (pixels(size) as f64 / 1_048_576.).ceil();
            let mut total = sizes.iter().map(|s| 0.03 + 0.015 * (mp(s) - 1.)).sum::<f64>();
            for bytes in inputs {
                let size = image::ImageReader::new(std::io::Cursor::new(bytes.as_slice())).with_guessed_format().ok()?.into_dimensions().ok()?;
                total += 0.015 * mp(&size);
            }
            total
        }
        _ => return None,
    };
    money("US$", sum)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn station_price_by_resolution_and_usage() {
        let s = Seat::preset(1);
        assert_eq!(estimate(&s, &Value::Null, &[Arc::new(vec![])], &[(2048, 1024), (2000, 2000), (3840, 2160)]).as_deref(), Some("参考费用约 ¥0.93"));
        assert_eq!(estimate(&Seat::preset(4), &Value::Null, &[], &[(2048,2048)]).as_deref(),Some("参考费用约 US$0.06–US$0.08"));
        let g = Seat::preset(0);
        assert_eq!(
            estimate(&g, &json!({"usage":{"input_tokens_details":{"image_tokens":1000,"text_tokens":400},"output_tokens":2000}}), &[], &[(1024, 1024)])
                .as_deref(),
            Some("参考费用约 US$0.070")
        );
        assert!(estimate(&g, &Value::Null, &[], &[(1024, 1024)]).is_none());
    }
}
