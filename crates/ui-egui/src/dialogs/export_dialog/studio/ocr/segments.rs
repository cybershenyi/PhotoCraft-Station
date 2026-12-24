// Byte ranges keep punctuation, localized units, prefixes and suffixes intact.
use std::ops::Range;
pub(super) struct Editor {
    source: String,
    ranges: Vec<Range<usize>>,
    values: Vec<String>,
    labels: &'static [&'static str],
    selected: usize,
    date: Option<[u32; 3]>,
}
#[derive(Default)]
pub(super) struct Action {
    pub changed: bool,
    pub cancel: bool,
    pub apply: bool,
    pub full: bool,
}

impl Editor {
    pub fn detect(s: &str, x: f32) -> Option<Self> {
        let mut parts = Vec::new();
        let mut start = None;
        for (i, c) in s.char_indices().chain(std::iter::once((s.len(), ' '))) {
            if c.is_ascii_digit() {
                start.get_or_insert(i);
            } else if let Some(a) = start.take() {
                parts.push(a..i);
            }
        }
        let unit = |t: &str| t.chars().map(|c| if c.is_ascii() { 0.56 } else { 1.0 }).sum::<f32>();
        let hit = unit(s) * x;
        let gap = |i: usize| s[parts[i].end..parts[i + 1].start].trim();
        for i in 0..parts.len().saturating_sub(1) {
            let n = parts.len() - i;
            let clock = matches!(gap(i), ":" | "：" | "时") && parts[i].len() <= 2;
            let date = n >= 3 && parts[i].len() == 4 && matches!(gap(i), "-" | "." | "/" | "年" | "–") && (gap(i + 1) == gap(i) || gap(i + 1) == "月");
            let pair = gap(i) == "月" && parts[i].len() <= 2;
            if !(date || clock || pair) {
                continue;
            }
            let count = if date || clock && n >= 3 && matches!(gap(i + 1), ":" | "：" | "分") { 3 } else { 2 };
            if parts[i + 1..i + count].iter().any(|p| p.len() > 2) {
                continue;
            }
            let min = unit(&s[..parts[i].start]);
            let max = unit(&s[..parts[i + count - 1].end]);
            if hit < min - 0.35 || hit > max + 0.35 {
                continue;
            }
            let year = date && hit < min + 2.52;
            let (offset, labels): (usize, &'static [&'static str]) = if year {
                (0, &["年"])
            } else if clock && count == 3 {
                (0, &["时", "分", "秒"])
            } else if clock {
                (0, &["时", "分"])
            } else {
                (usize::from(date), &["月", "日"])
            };
            let ranges = parts[i + offset..i + offset + labels.len()].to_vec();
            let selected = ranges.iter().position(|r| hit <= unit(&s[..r.end]) + 0.28).unwrap_or(ranges.len() - 1);
            let values = ranges.iter().map(|r| s[r.clone()].to_owned()).collect();
            let date = if date { Some([0, 1, 2].map(|j| s[parts[i + j].clone()].parse().unwrap_or(0))) } else { None };
            return Some(Self { source: s.into(), ranges, labels, values, selected, date });
        }
        None
    }
    // Byte offsets into the draft. Replacing an unpadded month can grow the
    // string, while all punctuation and the trailing units stay in place.
    pub fn span(&self, draft: &str) -> Range<usize> {
        let last = self.ranges.last().unwrap().end;
        let suffix = &self.source[last..];
        let unit = suffix.chars().next().filter(|c| matches!(c, '年' | '日' | '秒' | '分')).map_or(0, char::len_utf8);
        self.ranges[0].start..draft.len().saturating_sub(suffix.len() - unit)
    }
    pub fn highlight(&self, mut rect: egui::Rect) -> (egui::Rect, &'static str) {
        let units = |s: &str| s.chars().map(|c| if c.is_ascii() { 0.56 } else { 1. }).sum::<f32>();
        let scale = rect.width() / units(&self.source);
        let x = rect.left();
        rect.min.x = x + units(&self.source[..self.ranges[0].start]) * scale;
        rect.max.x = x + units(&self.source[..self.ranges.last().unwrap().end]) * scale;
        (
            rect,
            match self.labels[0] {
                "年" => "年份",
                "月" => "月与日",
                _ => "时间",
            },
        )
    }
    fn formatted(&self) -> Option<String> {
        let mut date = self.date.unwrap_or([2000, 1, 1]);
        let mut result = self.source.clone();
        for ((r, value), label) in self.ranges.iter().zip(&self.values).zip(self.labels).rev() {
            let n = value.parse::<u32>().ok()?;
            match *label {
                "年" if value.len() == 4 && n > 0 => date[0] = n,
                "月" => date[1] = n,
                "日" => date[2] = n,
                "时" if n < 24 => (),
                "分" | "秒" if n < 60 => (),
                _ => return None,
            }
            result.replace_range(r.clone(), &format!("{n:0width$}", width = r.len()));
        }
        chrono::NaiveDate::from_ymd_opt(date[0] as i32, date[1], date[2])?;
        Some(result)
    }
    fn step(&mut self, j: usize, delta: i32) {
        let num = |v: &str| v.parse::<i32>().unwrap_or(0);
        let next = num(&self.values[j]) + delta;
        let value = match self.labels[j] {
            "时" => next.rem_euclid(24),
            "分" | "秒" => next.rem_euclid(60),
            "年" => next.clamp(1, 9999),
            "月" => next.clamp(1, 12),
            _ => next.clamp(1, 31),
        };
        self.values[j] = format!("{value:0width$}", width = self.ranges[j].len());
        if self.labels[0] == "月" {
            let year = self.date.map_or(2000, |d| d[0] as i32);
            let month = num(&self.values[0]) as u32;
            let mut day = num(&self.values[1]).clamp(1, 31) as u32;
            while day > 28 && chrono::NaiveDate::from_ymd_opt(year, month, day).is_none() {
                day -= 1;
            }
            self.values[1] = format!("{day:0width$}", width = self.ranges[1].len());
        }
    }
    pub fn show(&mut self, ui: &mut egui::Ui, draft: &mut String, focus: &mut bool) -> Action {
        let mut a = Action::default();
        ui.set_width(if self.labels.len() == 3 { 217. } else { 180. });
        let enter = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        let mut step = None;
        ui.horizontal(|ui| {
            for (j, (v, label)) in self.values.iter_mut().zip(self.labels).enumerate() {
                let limit = if *label == "年" { 4 } else { 2 };
                let id = ui.make_persistent_id(("datetime", j));
                let input = ui.add(egui::TextEdit::singleline(v).desired_width(if limit == 4 { 62. } else { 36. }).char_limit(limit).id(id));
                if input.hovered() {
                    let delta = ui.input_mut(|i| {
                        if i.modifiers.command || i.modifiers.ctrl {
                            return 0.;
                        }
                        let mut y = 0.0f32;
                        i.events.retain(|event| match event {
                            egui::Event::MouseWheel { delta, .. } if delta.y != 0. => {
                                y += delta.y;
                                false
                            }
                            _ => true,
                        });
                        if y != 0. {
                            i.smooth_scroll_delta.y = 0.;
                        }
                        y
                    });
                    if delta != 0. {
                        step = Some((j, if delta > 0. { 1 } else { -1 }));
                    }
                }
                if input.has_focus() {
                    let up = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp));
                    let down = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown));
                    if up || down {
                        step = Some((j, if up { 1 } else { -1 }));
                    }
                }
                if (*focus && j == self.selected) || input.gained_focus() {
                    input.request_focus();
                    if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id) {
                        use egui::text::{CCursor, CCursorRange};
                        state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(v.len()))));
                        state.store(ui.ctx(), id);
                    }
                    *focus = false;
                }
                v.retain(|c| c.is_ascii_digit());
                if input.changed() && v.len() == limit && j + 1 < self.labels.len() {
                    self.selected = j + 1;
                    *focus = true;
                }
                ui.label(*label);
            }
        });
        if let Some((j, delta)) = step {
            self.step(j, delta);
            self.selected = j;
            *focus = true;
            ui.ctx().request_repaint();
        }
        let updated = self.formatted();
        if let Some(t) = &updated {
            a.changed = *draft != *t;
            draft.clone_from(t);
        } else {
            ui.colored_label(ui.visuals().warn_fg_color, "请检查日期或时间");
        }
        ui.horizontal(|ui| {
            a.full = ui.button("整行").clicked();
            a.cancel = ui.button("取消").clicked();
            a.apply = ui.add_enabled(updated.is_some(), egui::Button::new("写入图层")).clicked() || enter && updated.is_some();
        });
        a
    }
}

#[test]
fn keeps_other_segments() {
    let s = "2026-10-29 22:42:51";
    for (x, label, value, expected) in
        [(0.10, "年", "2024", "2024-10-29 22:42:51"), (0.33, "月", "3", "2026-03-29 22:42:51"), (0.73, "分", "5", "2026-10-29 22:05:51")]
    {
        let mut t = Editor::detect(s, x).unwrap();
        assert_eq!(t.labels[t.selected], label);
        t.values[t.selected] = value.into();
        assert_eq!(t.formatted().unwrap(), expected);
    }
    let mut t = Editor::detect("2026年02月28日", 0.55).unwrap();
    t.values[1] = "29".into();
    assert!(t.formatted().is_none());
    assert!(Editor::detect("123456-789", 0.5).is_none());
}

#[test]
fn step_calendar_and_wrap_clock() {
    let s = "2024-01-31 23:59:59";
    let mut month = Editor::detect(s, 0.32).unwrap();
    month.step(0, 1);
    assert_eq!(month.formatted().unwrap(), "2024-02-29 23:59:59");
    let mut clock = Editor::detect(s, 0.78).unwrap();
    clock.step(0, 1);
    clock.step(1, 1);
    assert_eq!(clock.formatted().unwrap(), "2024-01-31 00:00:59");
}

#[test]
fn segment_span_preserves_units_and_excludes_weekday() {
    let mut part = Editor::detect("9月18日 星期六", 0.12).unwrap();
    part.values[0] = "11".into();
    let draft = part.formatted().unwrap();
    assert_eq!(&draft[part.span(&draft)], "11月18日");
}
