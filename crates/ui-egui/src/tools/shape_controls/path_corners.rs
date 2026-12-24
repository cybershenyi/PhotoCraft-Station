//! Recover tangent arcs from converted rectangles and editable polygon paths.
use super::{CornerKind, CornerPoint, CornerTarget, Path, Point};
use photocraft_doc::vector::Knot;
use photocraft_geom::Point as P;

fn vertices(path: &Path) -> Option<Vec<(P, f64)>> {
    let [sub] = path.subpaths.as_slice() else { return None };
    if !sub.closed {
        return None;
    }
    // A closed path may start on the end of the last arc.
    let start = sub.knots.iter().position(|k| k.in_ctrl == k.anchor)?;
    let mut it = sub.knots[start..].iter().chain(&sub.knots[..start]);
    let mut out = Vec::new();
    while let Some(a) = it.next() {
        if a.in_ctrl != a.anchor {
            return None;
        }
        if a.out_ctrl == a.anchor {
            out.push((a.anchor, 0.));
            continue;
        }
        let b = it.next()?;
        if b.out_ctrl != b.anchor {
            return None;
        }
        let u = (a.out_ctrl.x - a.anchor.x, a.out_ctrl.y - a.anchor.y);
        let v = (b.in_ctrl.x - b.anchor.x, b.in_ctrl.y - b.anchor.y);
        let det = u.0 * v.1 - u.1 * v.0;
        if det.abs() < 1e-10 {
            return None;
        }
        let t = ((b.anchor.x - a.anchor.x) * v.1 - (b.anchor.y - a.anchor.y) * v.0) / det;
        let p = P::new(a.anchor.x + t * u.0, a.anchor.y + t * u.1);
        let d = t * u.0.hypot(u.1);
        let c = (-(u.0 * v.0 + u.1 * v.1) / (u.0.hypot(u.1) * v.0.hypot(v.1))).clamp(-1., 1.);
        let turn = c.acos();
        if t <= 1. || (d - (p.x - b.anchor.x).hypot(p.y - b.anchor.y)).abs() > 0.01 || (u.0.hypot(u.1) - v.0.hypot(v.1)).abs() > 0.01 {
            return None;
        }
        let r = d / (turn / 2.).tan();
        if !r.is_finite() || (4. / 3. * r * (turn / 4.).tan() - u.0.hypot(u.1)).abs() > 0.01 {
            return None;
        }
        out.push((p, r));
    }
    (out.len() >= 3).then_some(out)
}

pub(super) fn target(id: u64, path: &Path) -> Option<CornerTarget> {
    let vs = vertices(path)?;
    let n = vs.len();
    let at = |i: usize| Point::new(vs[i % n].0.x, vs[i % n].0.y);
    Some(CornerTarget::new(id, (0..n).map(|i| CornerPoint::new(at(i), at(i + n - 1), at(i + 1), vs[i].1, CornerKind::Round)).collect(), true))
}

pub(super) fn round(path: &Path, radii: &[f64]) -> Option<Path> {
    let vs = vertices(path)?;
    let n = vs.len();
    if radii.len() != n {
        return None;
    }
    let mut knots = Vec::new();
    for (i, &(p, _)) in vs.iter().enumerate() {
        let a = vs[(i + n - 1) % n].0;
        let b = vs[(i + 1) % n].0;
        let x = (p.x - a.x).hypot(p.y - a.y);
        let y = (p.x - b.x).hypot(p.y - b.y);
        if x.min(y) < 1e-6 || radii[i] <= 0. {
            knots.push(Knot::corner(p.x, p.y));
            continue;
        }
        let turn = (((p.x - a.x) * (b.x - p.x) + (p.y - a.y) * (b.y - p.y)) / (x * y)).clamp(-1., 1.).acos();
        if turn.sin().abs() < 1e-6 {
            knots.push(Knot::corner(p.x, p.y));
            continue;
        }
        let d = (radii[i] * (turn / 2.).tan()).min(x.min(y) / 2.);
        let h = 4. / 3. * d * (turn / 4.).tan() / (turn / 2.).tan();
        let at = |q: P, t: f64| P::new(p.x + (q.x - p.x) * t, p.y + (q.y - p.y) * t);
        let start = at(a, d / x);
        let end = at(b, d / y);
        knots.push(Knot { anchor: start, in_ctrl: start, out_ctrl: at(a, (d - h) / x), smooth: false });
        knots.push(Knot { anchor: end, in_ctrl: at(b, (d - h) / y), out_ctrl: end, smooth: false });
    }
    let mut result = path.clone();
    result.subpaths[0].knots = knots;
    Some(result)
}

#[test]
fn edited_path_roundtrip() {
    let mut path = super::shapes::rect(0., 0., 140., 100.);
    path.subpaths[0].knots[0] = Knot::corner(12., 3.);
    let first = round(&path, &[12.; 4]).unwrap();
    let second = round(&first, &[6.; 4]).unwrap();
    for ((p, r), k) in vertices(&second).unwrap().iter().zip(&path.subpaths[0].knots) {
        assert!((p.x - k.anchor.x).abs() + (p.y - k.anchor.y).abs() < 1e-5 && (r - 6.).abs() < 1e-5);
    }
    assert_eq!(vertices(&super::shapes::rounded_rect(0., 0., 140., 100., [12.; 4])).unwrap().len(), 4);
}
