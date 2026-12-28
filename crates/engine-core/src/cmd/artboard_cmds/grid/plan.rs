#[derive(Debug)]
pub(super) struct Plan {
    pub size: (u32, u32),
    pub origins: Vec<(i32, i32)>,
}

pub(super) fn layout(sizes: &[(u32, u32)], rows: usize, columns: usize, gap: u32, vertical: bool, limit: u32) -> Result<Plan, &'static str> {
    let n = sizes.len();
    if !(1..=n).contains(&rows) || !(1..=n).contains(&columns) || rows < n.div_ceil(columns) {
        return Err("请调整行列数，确保能放下全部画板");
    }
    let cell = |i: usize| if vertical { (i % rows, i / rows) } else { (i / columns, i % columns) };
    let mut widths = vec![0; columns];
    let mut heights = vec![0; rows];
    for (i, &(w, h)) in sizes.iter().enumerate() {
        let (r, c) = cell(i);
        widths[c] = widths[c].max(w);
        heights[r] = heights[r].max(h);
    }
    let offsets = |tracks: &mut [u32]| {
        let mut end = 0u64;
        for length in tracks.iter_mut().take_while(|v| **v > 0) {
            let start = if end == 0 { 0 } else { end + u64::from(gap) };
            end = start + u64::from(*length);
            if end > u64::from(limit) {
                return Err("排列后画布过大，请调整行列数或减小间距");
            }
            *length = start as u32;
        }
        Ok(end as u32)
    };
    let size = (offsets(&mut widths)?, offsets(&mut heights)?);
    let origins = (0..n)
        .map(|i| {
            let (r, c) = cell(i);
            (widths[c] as i32, heights[r] as i32)
        })
        .collect();
    Ok(Plan { size, origins })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn eight_pages() {
        let p = layout(&[(2480, 3508); 8], 2, 4, 80, false, 300000).unwrap();
        assert_eq!(p.size, (10160, 7096));
        assert_eq!(p.origins[4], (0, 3588));
        assert_eq!(p.origins[7], (7680, 3588));
    }
    #[test]
    fn mixed_portrait_landscape() {
        let p = layout(&[(100, 200), (200, 100), (150, 250)], 2, 2, 10, true, 300000).unwrap();
        assert_eq!(p.size, (360, 360));
        assert_eq!(p.origins, [(0, 0), (0, 260), (210, 0)]);
    }
    #[test]
    fn limits() {
        let a = [(3, 4); 5];
        assert!(layout(&a, 2, 2, 0, false, 50).is_err());
        assert!(layout(&a, 2, 3, u32::MAX, false, 50).is_err());
        assert_eq!(layout(&a, 1, 5, 0, false, 15).unwrap().size, (15, 4));
        assert!(layout(&a, 0, 5, 0, true, 15).is_err());
    }
}
