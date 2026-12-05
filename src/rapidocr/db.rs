// Pixel and model geometry is bounded by the captured image (far below 2^31);
// the integer pixel casts are intentional and clamped by the caller.
#![allow(clippy::cast_possible_truncation)]

// RapidOCR DB postprocessing, ported from the reference implementation.
use clipper2_rust::{EndType, JoinType, Point64, inflate_paths_64};
use image::{GrayImage, Luma};
use imageproc::{
    contours::find_contours, drawing::draw_polygon_mut, geometry::convex_hull, point::Point,
};

pub type Quad = [(f64, f64); 4];

pub fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn clockwise(mut q: Quad) -> Quad {
    q.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    if q[0].1 > q[1].1 {
        q.swap(0, 1);
    }
    if q[2].1 > q[3].1 {
        q.swap(2, 3);
    }
    [q[0], q[2], q[3], q[1]]
}

// A minimum-area rectangle has an edge parallel to an edge of the convex hull.
// Keep fractional coordinates until the same quantization steps as DB postprocess.
fn min_rect(points: Vec<Point<i32>>) -> Option<(Quad, f64, f64)> {
    let hull = convex_hull(points);
    if hull.len() < 3 {
        return None;
    }
    let mut best = None;
    let mut area = f64::INFINITY;
    for (a, b) in hull.iter().zip(hull.iter().cycle().skip(1)) {
        let (dx, dy) = (f64::from(b.x - a.x), f64::from(b.y - a.y));
        let length = dx.hypot(dy);
        if length == 0.0 {
            continue;
        }
        let (c, s) = (dx / length, dy / length);
        let (mut l, mut t, mut r, mut b) = (
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        );
        for p in &hull {
            let (x, y) = (f64::from(p.x), f64::from(p.y));
            let (u, v) = (x * c + y * s, y * c - x * s);
            l = l.min(u);
            t = t.min(v);
            r = r.max(u);
            b = b.max(v);
        }
        let (w, h) = (r - l, b - t);
        if w * h < area - 1e-8 {
            area = w * h;
            let q = [(l, t), (r, t), (r, b), (l, b)].map(|(u, v)| (u * c - v * s, u * s + v * c));
            best = Some((clockwise(q), w, h));
        }
    }
    best
}

fn fast_score(q: Quad, data: &[f32], w: usize, h: usize) -> f64 {
    let x0 = q.iter().map(|p| p.0 as i32).min().unwrap().max(0);
    let y0 = q.iter().map(|p| p.1 as i32).min().unwrap().max(0);
    let x1 = q
        .iter()
        .map(|p| p.0.ceil() as i32)
        .max()
        .unwrap()
        .min(w as i32 - 1);
    let y1 = q
        .iter()
        .map(|p| p.1.ceil() as i32)
        .max()
        .unwrap()
        .min(h as i32 - 1);
    if x0 > x1 || y0 > y1 {
        return 0.0;
    }
    let polygon = q.map(|(x, y)| Point::new((x - f64::from(x0)) as i32, (y - f64::from(y0)) as i32));
    let mut mask = GrayImage::new((x1 - x0 + 1) as u32, (y1 - y0 + 1) as u32);
    draw_polygon_mut(&mut mask, &polygon, Luma([1]));
    let mut sum = 0.0;
    let mut count = 0;
    for (x, y, p) in mask.enumerate_pixels() {
        if p[0] != 0 {
            sum += f64::from(data[(y as usize + y0 as usize) * w + x as usize + x0 as usize]);
            count += 1;
        }
    }
    if count == 0 { 0.0 } else { sum / f64::from(count) }
}

pub fn boxes(data: &[f32], w: usize, h: usize, img_w: u32, img_h: u32) -> Vec<Quad> {
    // DB: threshold, 2x2 dilation with lower-right anchor, and RETR_LIST contours.
    let mask = GrayImage::from_fn(w as u32, h as u32, |x, y| {
        let (x, y) = (x as usize, y as usize);
        let i = y * w + x;
        let active = data[i] > 0.3
            || (x > 0 && data[i - 1] > 0.3)
            || (y > 0 && data[i - w] > 0.3)
            || (x > 0 && y > 0 && data[i - w - 1] > 0.3);
        Luma([u8::from(active)])
    });
    let mut boxes = Vec::new();
    for contour in find_contours::<i32>(&mask).into_iter().rev().take(1000) {
        let Some((q, bw, bh)) = min_rect(contour.points) else {
            continue;
        };
        if bw.min(bh) < 3.0 || fast_score(q, data, w, h) < 0.5 {
            continue;
        }
        let path = q.map(|(x, y)| Point64::new(x as i64, y as i64)).to_vec();
        let offset = bw * bh * 1.6 / (2.0 * (bw + bh));
        let expanded = inflate_paths_64(
            &vec![path],
            offset,
            JoinType::Round,
            EndType::Polygon,
            2.0,
            0.25,
        );
        let points = expanded
            .into_iter()
            .flatten()
            .map(|p| Point::new(p.x as i32, p.y as i32))
            .collect();
        let Some((q, bw, bh)) = min_rect(points) else {
            continue;
        };
        if bw.min(bh) < 5.0 {
            continue;
        }
        let q = clockwise(q.map(|(x, y)| {
            (
                (x / w as f64 * f64::from(img_w)).round_ties_even(),
                (y / h as f64 * f64::from(img_h)).round_ties_even(),
            )
        }))
        .map(|(x, y)| {
            (
                x.clamp(0.0, f64::from(img_w - 1)),
                y.clamp(0.0, f64::from(img_h - 1)),
            )
        });
        if distance(q[0], q[1]) as u32 > 3 && distance(q[0], q[3]) as u32 > 3 {
            boxes.push(q);
        }
    }
    boxes
}
