//! Compile authored per-frame colliders and sprite alpha silhouettes.

use crate::art::Art;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    Rectangle,
    Circle,
    Pill,
}

#[derive(Deserialize)]
pub struct DrawnShape {
    pub kind: Shape,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Collider {
    Polygon { points: Vec<[f64; 2]> },
    Circle { center: [f64; 2], radius: f64 },
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Colliders {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub collider: Vec<Collider>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub frame_colliders: BTreeMap<String, Vec<Collider>>,
}

pub fn compile_colliders(
    entity: &str,
    art: &Art,
    size: [f64; 2],
    first_frame: usize,
    use_silhouette: bool,
    drawn: &BTreeMap<usize, Vec<DrawnShape>>,
) -> Result<Colliders, String> {
    let (width, height) = (f64::from(art.width), f64::from(art.height));
    let (sx, sy) = (size[0] / width, size[1] / height);
    let local = |[x, y]: [f64; 2]| [(x - width / 2.0) * sx, (y - height / 2.0) * sy];
    let polygon = |points: Vec<[f64; 2]>| Collider::Polygon {
        points: points.into_iter().map(local).collect(),
    };
    let mut result = Colliders::default();

    for (&index, shapes) in drawn {
        if index >= art.frames.len() || shapes.len() > 8 {
            return Err("Each collider frame can have up to eight shapes".into());
        }
        if shapes.is_empty() {
            continue;
        }
        let mut colliders = Vec::new();
        for DrawnShape { kind, x, y, w, h } in shapes {
            let (x, y, w, h) = (*x, *y, *w, *h);
            if ![x, y, w, h].into_iter().all(f64::is_finite)
                || x < 0.0
                || y < 0.0
                || w < 1.0
                || h < 1.0
                || x + w > width + 0.001
                || y + h > height + 0.001
            {
                return Err("Draw collider shapes inside the sprite frame".into());
            }
            let value = if matches!(kind, Shape::Rectangle) {
                polygon(vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]])
            } else if matches!(kind, Shape::Circle) || w == h {
                if (w * sx - h * sy).abs() < 0.001 {
                    Collider::Circle {
                        center: local([x + w / 2.0, y + h / 2.0]),
                        radius: w * sx / 2.0,
                    }
                } else {
                    polygon(
                        (0..8)
                            .map(|corner| {
                                let angle = f64::from(corner) * std::f64::consts::FRAC_PI_4;
                                [
                                    x + w / 2.0 * (1.0 + angle.cos()),
                                    y + h / 2.0 * (1.0 + angle.sin()),
                                ]
                            })
                            .collect(),
                    )
                }
            } else {
                let horizontal = w >= h;
                let radius = w.min(h) / 2.0;
                let long = w.max(h);
                polygon(
                    (0..8)
                        .map(|corner| {
                            let angle = (if corner < 4 { -90.0 } else { 90.0 })
                                + f64::from(corner % 4) * 60.0;
                            let center = if corner < 4 { long - radius } else { radius };
                            let a = center + radius * angle.to_radians().cos();
                            let b = radius + radius * angle.to_radians().sin();
                            if horizontal {
                                [x + a, y + b]
                            } else {
                                [x + b, y + a]
                            }
                        })
                        .collect(),
                )
            };
            colliders.push(value);
        }
        result
            .frame_colliders
            .insert(format!("sprite/{entity}/{index}"), colliders);
    }

    if use_silhouette {
        let hulls: Vec<_> = art
            .frames
            .iter()
            .map(|frame| {
                let points =
                    alpha_hull(frame.pixels.rgba(), art.width as usize, art.height as usize);
                if points.len() < 3 {
                    return None;
                }
                let area: i64 = points
                    .iter()
                    .zip(points.iter().cycle().skip(1))
                    .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
                    .sum();
                if (area.unsigned_abs() as f64) * sx * sy <= 0.06 {
                    return None;
                }
                let points: Vec<_> = points
                    .into_iter()
                    .map(|[x, y]| local([x as f64, y as f64]))
                    .collect();
                if !points.iter().enumerate().all(|(i, a)| {
                    points[i + 1..]
                        .iter()
                        .all(|b| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) > 0.004)
                }) {
                    return None;
                }
                Some(points)
            })
            .collect();
        if let Some(initial) = hulls
            .get(first_frame)
            .and_then(Option::as_ref)
            .or_else(|| hulls.iter().flatten().next())
        {
            let bounds = [[0.0, 0.0], [width, 0.0], [width, height], [0.0, height]].map(local);
            if initial.as_slice() != bounds {
                result.collider.push(Collider::Polygon {
                    points: initial.clone(),
                });
            }
            for (index, points) in hulls.iter().enumerate() {
                if let Some(points) = points.as_ref().filter(|points| *points != initial) {
                    result
                        .frame_colliders
                        .entry(format!("sprite/{entity}/{index}"))
                        .or_insert_with(|| {
                            vec![Collider::Polygon {
                                points: points.clone(),
                            }]
                        });
                }
            }
        }
    }
    Ok(result)
}

fn cross(a: [i64; 2], b: [i64; 2], c: [i64; 2]) -> i64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn alpha_hull(rgba: &[u8], width: usize, height: usize) -> Vec<[i64; 2]> {
    if width == 0 {
        return Vec::new();
    }
    let mut points = Vec::with_capacity(height * 4);
    for (row, bytes) in rgba.chunks_exact(width * 4).enumerate() {
        let pixels = bytes.chunks_exact(4);
        let Some(left) = pixels.clone().position(|pixel| pixel[3] >= 128) else {
            continue;
        };
        let right = width - pixels.rev().position(|pixel| pixel[3] >= 128).unwrap_or(0);
        let (left, right, row) = (left as i64, right as i64, row as i64);
        points.extend([[left, row], [left, row + 1], [right, row], [right, row + 1]]);
    }
    points.sort_unstable();
    let chain = |points: &mut dyn Iterator<Item = [i64; 2]>| {
        let mut hull = Vec::new();
        for point in points {
            while hull.len() >= 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], point) <= 0 {
                hull.pop();
            }
            hull.push(point);
        }
        hull.pop();
        hull
    };
    let mut hull = chain(&mut points.iter().copied());
    hull.extend(chain(&mut points.into_iter().rev()));
    while hull.len() > 8 {
        let count = hull.len();
        let index = (0..count)
            .min_by_key(|&i| {
                cross(
                    hull[(i + count - 1) % count],
                    hull[i],
                    hull[(i + 1) % count],
                )
                .abs()
            })
            .expect("nonempty hull");
        hull.remove(index);
    }
    hull
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::read_art;

    #[test]
    fn uses_alpha_for_each_frame_and_preserves_manual_shapes() {
        let bytes =
            gamewaffle_asset_codec::encode_png(3, 1, &[0, 0, 0, 0, 255, 255, 255, 255, 0, 0, 0, 0])
                .unwrap();
        let art = read_art("png", &bytes, None).unwrap();
        let result =
            compile_colliders("block", &art, [3.0, 1.0], 0, true, &BTreeMap::new()).unwrap();
        let Collider::Polygon { points } = &result.collider[0] else {
            panic!("expected silhouette")
        };
        assert_eq!(
            points,
            &[[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]]
        );

        let manual = BTreeMap::from([(
            0,
            vec![DrawnShape {
                kind: Shape::Circle,
                x: 1.0,
                y: 0.0,
                w: 1.0,
                h: 1.0,
            }],
        )]);
        let result = compile_colliders("block", &art, [3.0, 1.0], 0, true, &manual).unwrap();
        assert!(matches!(
            result.frame_colliders["sprite/block/0"][0],
            Collider::Circle { radius: 0.5, .. }
        ));
    }
}
