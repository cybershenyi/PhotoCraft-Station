//! Adjust only affected boundaries in wrapped horizontal paragraphs. Keep the
//! original shaped clusters, so byte offsets, selection and the PSD text agree.
use super::RunBrush;
use parley::Layout;
use photocraft_doc::text::ParagraphStyle;

const OPEN: &str = "（〔［｛〈《「『【〖〘〚“‘";
const CLOSE: &str = "、。，．：；！？）〕］｝〉》」』】〗〙〛”’";
const STRICT: &str = "…—·～々ーぁぃぅぇぉっゃゅょァィゥェォッャュョヵヶ％‰℃°";

pub(super) fn compression(a: char, b: char, mode: u8) -> f32 {
    let left = CLOSE.contains(a);
    let right = OPEN.contains(b);
    if mode > 0 && (left || OPEN.contains(a)) && (right || CLOSE.contains(b)) {
        0.5
    } else if mode == 2 && (left || right) && !a.is_whitespace() && !b.is_whitespace() {
        0.25
    } else {
        0.
    }
}

fn forbidden(a: char, b: char, rules: u8) -> bool {
    rules != 0
        && (OPEN.contains(a)
            || CLOSE.contains(b)
            || (rules == 2 && (STRICT.contains(b) || matches!(a, '￥' | '＄' | '＃') || matches!((a, b), ('—', '—') | ('…', '…')))))
}

// Preserve the normal word breaker until a mark needs moving. When a line
// borrows a character, let the following lines use the space it freed.
fn lengths(chars: &[(char, f32)], ends: &[usize], width: f32, indent: f32, rules: u8, hanging: u8) -> Vec<usize> {
    let mut start = 0;
    let mut result = Vec::new();
    let mut natural = 0;
    while start < chars.len() {
        while ends.get(natural).is_some_and(|&end| end <= start) {
            natural += 1;
        }
        let limit = width - if start == 0 { indent } else { 0. };
        let mut end = ends.get(natural).copied().unwrap_or(chars.len());
        let mut used: f32 = chars[start..end].iter().map(|x| x.1).sum();
        while end > start + 1 && used > limit + 0.01 && start != 0 {
            end -= 1;
            used -= chars[end].1;
        }
        let mut trial = end;
        while let Some(&(ch, advance)) = chars.get(trial) {
            used += advance;
            let mark = "、。，．：；！？".contains(ch);
            let extra = if mark { advance * 0.5 * f32::from(hanging.min(2)) } else { 0. };
            if used > limit + extra + 0.01 {
                break;
            }
            trial += 1;
            if mark && hanging > 0 {
                end = trial;
                break;
            }
            if !matches!(ch, '\u{3400}'..='\u{9fff}' | '\u{3040}'..='\u{30ff}') && !STRICT.contains(ch) && !CLOSE.contains(ch) && !OPEN.contains(ch) {
                break;
            }
            if start > 0 && ends.get(natural.wrapping_sub(1)) != Some(&start) {
                end = trial;
            }
        }
        while end > start + 1 && end < chars.len() && forbidden(chars[end - 1].0, chars[end].0, rules) {
            end -= 1;
        }
        result.push(end - start);
        start = end;
    }
    result
}

pub(super) fn adjust(layout: &mut Layout<RunBrush>, text: &str, style: &ParagraphStyle, width: f32, indent: f32) {
    if layout.len() < 2 || layout.is_rtl() || text.contains(['\n', '\r', '\t']) {
        return;
    }
    let mut chars = Vec::new();
    let mut ends = Vec::new();
    let mut cursor = 0;
    for line in layout.lines() {
        for run in line.runs() {
            for cluster in run.clusters() {
                let range = cluster.text_range();
                if range.start != cursor {
                    return;
                }
                cursor = range.end;
                let Some(ch) = text.get(range).and_then(|s| s.chars().next()) else { return };
                chars.push((ch, cluster.advance()));
            }
        }
        ends.push(chars.len());
    }
    if cursor != text.len() || !chars.iter().any(|&(c, _)| OPEN.contains(c) || CLOSE.contains(c) || STRICT.contains(c)) {
        return;
    }
    let counts = lengths(&chars, &ends, width, indent, style.kinsoku, style.hanging_punctuation);
    if counts
        .iter()
        .scan(0, |pos, n| {
            *pos += n;
            Some(*pos)
        })
        .eq(ends)
    {
        return;
    }
    let mut br = layout.break_lines();
    br.state_mut().set_layout_max_advance(width);
    for n in counts {
        if br.break_next_with_length(n as u32).is_none() {
            break;
        }
        br.set_prior_line_width(width);
    }
    br.finish();
}

#[test]
fn punctuation_boundaries() {
    let chars = |s: &str| s.chars().map(|c| (c, 10.)).collect::<Vec<_>>();
    assert_eq!(lengths(&chars("甲乙，丙"), &[1, 4], 20., 0., 1, 2), [3, 1]);
    assert_eq!(lengths(&chars("甲乙，丙"), &[1, 4], 25., 0., 1, 1), [3, 1]);
    assert_eq!(lengths(&chars("甲（乙丙"), &[2, 4], 20., 0., 1, 0), [1, 2, 1]);
    assert_eq!(lengths(&chars("甲乙％丙"), &[2, 4], 20., 0., 2, 0), [1, 2, 1]);
    assert_eq!(compression('！', '？', 1), 0.5);
    assert_eq!(compression('。', '乙', 2), 0.25);
}
