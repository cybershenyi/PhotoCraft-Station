//! Old simplified Chinese TrueType faces sometimes ship only a Microsoft PRC
//! format-2 cmap. Give Unicode shapers an in-memory view of the same glyph IDs.
fn word(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(i..i + 2)?.try_into().ok()?))
}

fn table(data: &[u8], tag: &[u8; 4]) -> Option<(usize, usize, usize)> {
    let count = usize::from(word(data, 4)?);
    let at = 12 + 16 * data.get(12..12 + 16 * count)?.chunks_exact(16).position(|entry| &entry[..4] == tag)?;
    let start = u32::from_be_bytes(data[at + 8..at + 12].try_into().ok()?) as usize;
    let size = u32::from_be_bytes(data[at + 12..at + 16].try_into().ok()?) as usize;
    data.get(start..start.checked_add(size)?)?;
    Some((at, start, size))
}

fn checksum(bytes: &[u8]) -> u32 {
    bytes.chunks_exact(4).fold(0u32, |sum, c| sum.wrapping_add(u32::from_be_bytes([c[0], c[1], c[2], c[3]])))
}

pub(super) fn unicode_copy(data: &[u8]) -> Option<Vec<u8>> {
    if !data.starts_with(&[0, 1, 0, 0]) || data.len() > 32 * 1024 * 1024 {
        return None;
    }
    let (at, start, len) = table(data, b"cmap")?;
    let cmap = &data[start..start + len];
    if word(cmap, 2)? != 1 || word(cmap, 4)? != 3 || word(cmap, 6)? != 3 {
        return None;
    }
    let offset = u32::from_be_bytes(cmap.get(8..12)?.try_into().ok()?) as usize;
    let sub = cmap.get(offset..)?;
    if word(sub, 0)? != 2 {
        return None;
    }
    let sub = sub.get(..usize::from(word(sub, 2)?))?;
    let (_, head, hlen) = table(data, b"head")?;
    let (_, maxp, mlen) = table(data, b"maxp")?;
    if hlen < 54 || mlen < 6 || head < 12 + usize::from(word(data, 4)?) * 16 {
        return None;
    }
    let glyphs = word(data, maxp + 4)?;
    let mut entries = Vec::new();
    for high in 0..=255usize {
        let key = usize::from(word(sub, 6 + 2 * high)?);
        if high != 0 && key == 0 {
            continue;
        }
        if key % 8 != 0 {
            return None;
        }
        let p = 518 + key;
        let first = usize::from(word(sub, p)?);
        let count = usize::from(word(sub, p + 2)?);
        let delta = word(sub, p + 4)?;
        let base = p + 6 + usize::from(word(sub, p + 6)?);
        if first + count > 256 {
            return None;
        }
        for low in first..first + count {
            let raw = word(sub, base + 2 * (low - first))?;
            let gid = raw.wrapping_add(delta);
            if raw == 0 || gid == 0 || gid >= glyphs {
                continue;
            }
            let cp = if high == 0 {
                if low >= 128 {
                    continue;
                }
                low as u32
            } else {
                let bytes = [high as u8, low as u8];
                let Some(s) = encoding_rs::GBK.decode_without_bom_handling_and_without_replacement(&bytes) else { continue };
                let mut chars = s.chars();
                let ch = chars.next()?;
                if chars.next().is_some() {
                    continue;
                }
                ch as u32
            };
            entries.push((cp, u32::from(gid)));
        }
    }
    if entries.is_empty() {
        return None;
    }
    entries.sort_unstable();
    entries.dedup_by_key(|v| v.0);
    let mut out = data.to_vec();
    out.resize(out.len().next_multiple_of(4), 0);
    let begin = out.len();
    let n = entries.len() as u32;
    // One format 12 group per codepoint. Glyph outlines, metrics and names stay intact.
    for v in [1u32, 0x0003000a, 12, 0x000c0000, 16 + 12 * n, 0, n] {
        out.extend_from_slice(&v.to_be_bytes());
    }
    for (cp, gid) in entries {
        for v in [cp, cp, gid] {
            out.extend_from_slice(&v.to_be_bytes());
        }
    }
    let sum = checksum(&out[begin..]);
    for (pos, value) in [(at + 4, sum), (at + 8, begin as u32), (at + 12, 28 + 12 * n)] {
        out[pos..pos + 4].copy_from_slice(&value.to_be_bytes());
    }
    // Some CSEG faces have only zh-CN names, with copyright as the first
    // record. Fontique skips the remaining records unless a neutral or en-US
    // name exists. Expose the existing Unicode strings as language-neutral.
    if let Some((entry, pos, length)) = table(data, b"name")
        && length >= 6
        && word(data, pos)? == 0
        && let Some(records) = out[pos..pos + length].get_mut(6..6 + 12 * usize::from(word(data, pos + 2)?))
        && records.chunks_exact(12).all(|rec| rec[4..6] == [8, 4])
    {
        for rec in records.chunks_exact_mut(12) {
            if rec[..4] == [0, 3, 0, 1] {
                rec[4..6].fill(0);
            }
        }
        let sum = checksum(out.get(pos..pos + length.next_multiple_of(4))?);
        out[entry + 4..entry + 8].copy_from_slice(&sum.to_be_bytes());
    }
    out[head + 8..head + 12].fill(0);
    let adjust = 0xb1b0afbAu32.wrapping_sub(checksum(&out));
    out[head + 8..head + 12].copy_from_slice(&adjust.to_be_bytes());
    Some(out)
}
