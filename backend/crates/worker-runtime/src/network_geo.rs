pub fn haversine_km(a: (f64, f64), b: (f64, f64)) -> f64 {
    const EARTH_RADIUS_KM: f64 = 6371.0088;
    let lat1 = a.1.to_radians();
    let lat2 = b.1.to_radians();
    let delta_lat = (b.1 - a.1).to_radians();
    let delta_lon = (b.0 - a.0).to_radians();
    let h =
        (delta_lat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (delta_lon / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS_KM * h.clamp(0.0, 1.0).sqrt().asin()
}

pub fn line_length_km(points: &[(f64, f64)]) -> f64 {
    points
        .windows(2)
        .map(|pair| haversine_km(pair[0], pair[1]))
        .sum()
}

pub const MAX_DENSIFY_SEGMENTS: usize = 100_000;
pub const MAX_DENSIFIED_VERTICES: usize = 100_000;

pub fn valid_longitude(lon: f64) -> bool {
    lon.is_finite() && (-180.0..=180.0).contains(&lon)
}

pub fn valid_latitude(lat: f64) -> bool {
    lat.is_finite() && (-90.0..=90.0).contains(&lat)
}

pub fn validate_longitude(lon: f64) -> Result<(), String> {
    if valid_longitude(lon) {
        Ok(())
    } else {
        Err("longitude must be finite and within [-180, 180]".to_string())
    }
}

pub fn validate_latitude(lat: f64) -> Result<(), String> {
    if valid_latitude(lat) {
        Ok(())
    } else {
        Err("latitude must be finite and within [-90, 90]".to_string())
    }
}

pub fn validate_coordinate_pair(lon: f64, lat: f64) -> Result<(), String> {
    validate_longitude(lon)?;
    validate_latitude(lat)
}

pub fn validate_coordinates(points: &[(f64, f64)]) -> Result<(), String> {
    if points.len() < 2 {
        return Err("line must contain at least 2 points".to_string());
    }
    for &(lon, lat) in points {
        validate_coordinate_pair(lon, lat)?;
    }
    Ok(())
}

pub fn simplify_line(points: &[(f64, f64)], tolerance_deg: f64) -> Vec<(f64, f64)> {
    let length = points.len();
    if length <= 2 || !tolerance_deg.is_finite() || tolerance_deg <= 0.0 {
        return points.to_vec();
    }
    let mut keep = vec![false; length];
    keep[0] = true;
    keep[length - 1] = true;
    let mut stack = vec![(0usize, length - 1)];
    let tolerance_sq = tolerance_deg * tolerance_deg;
    while let Some((start, end)) = stack.pop() {
        if end <= start + 1 {
            continue;
        }
        let (ax, ay) = points[start];
        let (bx, by) = points[end];
        let dx = bx - ax;
        let dy = by - ay;
        let segment_sq = dx * dx + dy * dy;
        let mut max_distance_sq = -1.0;
        let mut max_index = None;
        for (offset, &(px, py)) in points[start + 1..end].iter().enumerate() {
            let distance_sq = if segment_sq == 0.0 {
                let ex = px - ax;
                let ey = py - ay;
                ex * ex + ey * ey
            } else {
                let t = (((px - ax) * dx + (py - ay) * dy) / segment_sq).clamp(0.0, 1.0);
                let ex = px - (ax + t * dx);
                let ey = py - (ay + t * dy);
                ex * ex + ey * ey
            };
            if distance_sq > max_distance_sq {
                max_distance_sq = distance_sq;
                max_index = Some(start + 1 + offset);
            }
        }
        if max_distance_sq > tolerance_sq
            && let Some(index) = max_index
        {
            keep[index] = true;
            stack.push((start, index));
            stack.push((index, end));
        }
    }
    points
        .iter()
        .enumerate()
        .filter_map(|(index, point)| keep[index].then_some(*point))
        .collect()
}

pub fn straight_approximation(from: (f64, f64), to: (f64, f64)) -> Vec<(f64, f64)> {
    vec![from, to]
}

pub fn curved_approximation(from: (f64, f64), to: (f64, f64)) -> Vec<(f64, f64)> {
    const STEPS: usize = 16;
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    let length_deg = (dx * dx + dy * dy).sqrt();
    let midpoint = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
    let perpendicular = if length_deg > 0.0 {
        (-dy / length_deg, dx / length_deg)
    } else {
        (0.0, 0.0)
    };
    let control = (
        midpoint.0 + perpendicular.0 * 0.08 * length_deg,
        midpoint.1 + perpendicular.1 * 0.08 * length_deg,
    );
    let mut points = Vec::with_capacity(STEPS + 1);
    for index in 0..=STEPS {
        let t = index as f64 / STEPS as f64;
        let one_minus = 1.0 - t;
        let lon = one_minus * one_minus * from.0 + 2.0 * one_minus * t * control.0 + t * t * to.0;
        let lat = one_minus * one_minus * from.1 + 2.0 * one_minus * t * control.1 + t * t * to.1;
        let mut normalized_lon = lon;
        if normalized_lon.is_finite() {
            while normalized_lon > 180.0 {
                normalized_lon -= 360.0;
            }
            while normalized_lon < -180.0 {
                normalized_lon += 360.0;
            }
        }
        points.push((normalized_lon, lat.clamp(-85.0, 85.0)));
    }
    points
}

/// Densifies a line so every segment is at most `max_segment_deg` degrees.
/// Fails with an explicit error when a segment would exceed
/// `MAX_DENSIFY_SEGMENTS` or the result would exceed
/// `MAX_DENSIFIED_VERTICES`, so hostile/oversized input cannot trigger
/// unbounded allocation from `ceil` rounding.
pub fn densify_line(
    points: &[(f64, f64)],
    max_segment_deg: f64,
) -> Result<Vec<(f64, f64)>, String> {
    if points.len() < 2 {
        return Ok(points.to_vec());
    }
    let max_segment = if max_segment_deg.is_finite() && max_segment_deg > 0.0 {
        max_segment_deg
    } else {
        1.0
    };
    let mut result = Vec::with_capacity(points.len());
    result.push(points[0]);
    for (index, pair) in points.windows(2).enumerate() {
        let (ax, ay) = pair[0];
        let (bx, by) = pair[1];
        let dx = bx - ax;
        let dy = by - ay;
        let length = (dx * dx + dy * dy).sqrt();
        if !length.is_finite() {
            return Err(format!(
                "segment {index} has a non-finite length and cannot be densified"
            ));
        }
        let step_count = (length / max_segment).ceil();
        if !step_count.is_finite() || step_count > MAX_DENSIFY_SEGMENTS as f64 {
            return Err(format!(
                "segment {index} requires {step_count} segments, exceeding the maximum of \
                 {MAX_DENSIFY_SEGMENTS}"
            ));
        }
        let steps = (step_count as usize).max(1);
        if result.len().saturating_add(steps) > MAX_DENSIFIED_VERTICES {
            return Err(format!(
                "densify_line would exceed the maximum of {MAX_DENSIFIED_VERTICES} vertices"
            ));
        }
        for step in 1..=steps {
            if step == steps {
                result.push((bx, by));
            } else {
                let t = step as f64 / steps as f64;
                result.push((ax + dx * t, ay + dy * t));
            }
        }
    }
    Ok(result)
}

pub fn simplify_for_import(points: &[(f64, f64)]) -> (Vec<(f64, f64)>, String) {
    if points.len() <= 5000 {
        return (points.to_vec(), "SOURCE_GEOMETRY".to_string());
    }
    let mut simplified = simplify_line(points, 0.002);
    if simplified.len() > 5000 {
        simplified = simplify_line(&simplified, 0.02);
    }
    (simplified, "SIMPLIFIED_GEOMETRY".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f64, b: f64, epsilon: f64) -> bool {
        (a - b).abs() <= epsilon
    }

    fn assert_points_close(actual: &[(f64, f64)], expected: &[(f64, f64)]) {
        assert_eq!(actual.len(), expected.len());
        for (left, right) in actual.iter().zip(expected.iter()) {
            assert!(
                approx(left.0, right.0, 1e-9),
                "lon mismatch: {left:?} vs {right:?}"
            );
            assert!(
                approx(left.1, right.1, 1e-9),
                "lat mismatch: {left:?} vs {right:?}"
            );
        }
    }

    #[test]
    fn haversine_warsaw_krakow_and_same_point() {
        let warsaw = (21.0122, 52.2297);
        let krakow = (19.9445, 50.0647);
        let distance = haversine_km(warsaw, krakow);
        assert!(
            (250.0..=260.0).contains(&distance),
            "unexpected Warsaw-Krakow distance: {distance}"
        );
        assert_eq!(haversine_km(warsaw, warsaw), 0.0);
    }

    #[test]
    fn line_length_sums_segments() {
        assert_eq!(line_length_km(&[]), 0.0);
        assert_eq!(line_length_km(&[(0.0, 0.0)]), 0.0);
        let a = (21.0122, 52.2297);
        let b = (19.9445, 50.0647);
        let c = (16.9252, 52.4064);
        assert!(approx(line_length_km(&[a, b]), haversine_km(a, b), 1e-9));
        let total = line_length_km(&[a, b, c]);
        assert!(approx(total, haversine_km(a, b) + haversine_km(b, c), 1e-9));
    }

    #[test]
    fn validate_coordinates_rejects_invalid_lines() {
        assert!(validate_coordinates(&[]).is_err());
        assert!(validate_coordinates(&[(0.0, 0.0)]).is_err());
        assert!(validate_coordinates(&[(0.0, 0.0), (1.0, 1.0)]).is_ok());
        assert!(validate_coordinates(&[(-180.0, -90.0), (180.0, 90.0)]).is_ok());
        assert!(validate_coordinates(&[(f64::NAN, 0.0), (1.0, 1.0)]).is_err());
        assert!(validate_coordinates(&[(0.0, 0.0), (1.0, f64::NAN)]).is_err());
        assert!(validate_coordinates(&[(181.0, 0.0), (1.0, 1.0)]).is_err());
        assert!(validate_coordinates(&[(-181.0, 0.0), (1.0, 1.0)]).is_err());
        assert!(validate_coordinates(&[(0.0, 0.0), (1.0, 91.0)]).is_err());
        assert!(validate_coordinates(&[(0.0, 0.0), (1.0, -91.0)]).is_err());
        assert!(validate_coordinates(&[(f64::INFINITY, 0.0), (1.0, 1.0)]).is_err());
    }

    #[test]
    fn simplify_line_douglas_peucker() {
        let straight = vec![(0.0, 0.0), (1.0, 0.0001), (2.0, 0.0)];
        let simplified = simplify_line(&straight, 0.01);
        assert_points_close(&simplified, &[(0.0, 0.0), (2.0, 0.0)]);

        let zigzag = vec![(0.0, 0.0), (1.0, 0.05), (2.0, 0.0)];
        let preserved = simplify_line(&zigzag, 0.01);
        assert_eq!(preserved.len(), 3);
        assert_eq!(preserved.first(), Some(&(0.0, 0.0)));
        assert_eq!(preserved.last(), Some(&(2.0, 0.0)));

        let smoothed = simplify_line(&zigzag, 0.1);
        assert_eq!(smoothed.len(), 2);
        assert_eq!(smoothed.first(), Some(&(0.0, 0.0)));
        assert_eq!(smoothed.last(), Some(&(2.0, 0.0)));

        let multiple = vec![(0.0, 0.0), (1.0, 0.5), (2.0, 0.0), (3.0, -0.5), (4.0, 0.0)];
        let simplified = simplify_line(&multiple, 0.01);
        assert_eq!(simplified.first(), Some(&(0.0, 0.0)));
        assert_eq!(simplified.last(), Some(&(4.0, 0.0)));
        assert!(simplified.contains(&(1.0, 0.5)));
        assert!(simplified.contains(&(3.0, -0.5)));

        let tiny = vec![(5.0, 5.0)];
        assert_eq!(simplify_line(&tiny, 0.01), tiny);
        let empty: Vec<(f64, f64)> = Vec::new();
        assert!(simplify_line(&empty, 0.01).is_empty());
    }

    #[test]
    fn straight_approximation_returns_endpoints() {
        let from = (21.0, 52.0);
        let to = (20.0, 51.0);
        assert_eq!(straight_approximation(from, to), vec![from, to]);
    }

    #[test]
    fn curved_approximation_is_deterministic_bezier() {
        let from = (0.0, 0.0);
        let to = (10.0, 0.0);
        let curve = curved_approximation(from, to);
        assert_eq!(curve.len(), 17);
        assert_eq!(curve.first(), Some(&from));
        assert_eq!(curve.last(), Some(&to));
        assert!(curve[8].1 > 0.0);
        assert!(approx(curve[8].0, 5.0, 1e-9));
        assert!(approx(curve[8].1, 0.4, 1e-9));
        assert_eq!(curve, curved_approximation(from, to));

        let high_lat = curved_approximation((0.0, 84.0), (0.0, 89.0));
        assert_eq!(high_lat.len(), 17);
        assert!(
            high_lat
                .iter()
                .all(|point| (-180.0..=180.0).contains(&point.0))
        );
        assert!(
            high_lat
                .iter()
                .all(|point| (-85.0..=85.0).contains(&point.1))
        );

        let dateline = curved_approximation((179.0, 10.0), (-179.0, 10.0));
        assert_eq!(dateline.len(), 17);
        assert!(
            dateline
                .iter()
                .all(|point| (-180.0..=180.0).contains(&point.0))
        );
        assert!(
            dateline
                .iter()
                .all(|point| (-85.0..=85.0).contains(&point.1))
        );
    }

    #[test]
    fn densify_line_splits_long_segments() {
        let densified = densify_line(&[(0.0, 0.0), (3.0, 0.0)], 1.0).unwrap();
        assert_eq!(densified.len(), 4);
        assert_eq!(densified.first(), Some(&(0.0, 0.0)));
        assert_eq!(densified.last(), Some(&(3.0, 0.0)));
        for pair in densified.windows(2) {
            let length = ((pair[1].0 - pair[0].0).powi(2) + (pair[1].1 - pair[0].1).powi(2)).sqrt();
            assert!(length <= 1.0 + 1e-9);
        }
        assert!(approx(densified[1].0, 1.0, 1e-9));
        assert!(approx(densified[2].0, 2.0, 1e-9));

        let existing = vec![(0.0, 0.0), (0.5, 0.0), (2.0, 0.0)];
        let densified = densify_line(&existing, 1.0).unwrap();
        assert!(densified.contains(&(0.5, 0.0)));
        assert!(densified.contains(&(2.0, 0.0)));
        assert_eq!(densified.first(), Some(&(0.0, 0.0)));
        assert_eq!(densified.last(), Some(&(2.0, 0.0)));
        for pair in densified.windows(2) {
            let length = ((pair[1].0 - pair[0].0).powi(2) + (pair[1].1 - pair[0].1).powi(2)).sqrt();
            assert!(length <= 1.0 + 1e-9);
        }

        let short = vec![(0.0, 0.0), (0.5, 0.5)];
        assert_eq!(densify_line(&short, 1.0).unwrap(), short);
        assert!(densify_line(&[], 1.0).unwrap().is_empty());
    }

    #[test]
    fn densify_line_rejects_excessive_segments_and_vertices() {
        let too_many_segments = densify_line(&[(0.0, 0.0), (1_000_000.0, 0.0)], 1.0)
            .expect_err("huge segment count must error");
        assert!(
            too_many_segments.contains("exceeding the maximum of"),
            "{too_many_segments}"
        );
        assert!(too_many_segments.contains(&MAX_DENSIFY_SEGMENTS.to_string()));

        let segments: Vec<(f64, f64)> = (0..=MAX_DENSIFY_SEGMENTS / 2)
            .map(|index| (index as f64, 0.0))
            .collect();
        let too_many_vertices =
            densify_line(&segments, 0.5).expect_err("too many result vertices must error");
        assert!(
            too_many_vertices.contains("maximum of"),
            "{too_many_vertices}"
        );

        let non_finite = densify_line(&[(f64::NAN, 0.0), (1.0, 1.0)], 1.0)
            .expect_err("non-finite segment must error");
        assert!(non_finite.contains("non-finite"), "{non_finite}");
    }

    #[test]
    fn simplify_for_import_threshold_and_kinds() {
        let short = vec![(21.0, 52.0), (20.0, 51.0)];
        let (points, kind) = simplify_for_import(&short);
        assert_eq!(kind, "SOURCE_GEOMETRY");
        assert_eq!(points, short);

        let long: Vec<(f64, f64)> = (0..=5000)
            .map(|index| (index as f64 * 0.001, index as f64 * 0.0005))
            .collect();
        let (simplified, kind) = simplify_for_import(&long);
        assert_eq!(kind, "SIMPLIFIED_GEOMETRY");
        assert!(simplified.len() <= 5000);
        assert_eq!(simplified.first(), Some(&long[0]));
        assert_eq!(simplified.last(), Some(&long[5000]));

        let at_limit: Vec<(f64, f64)> = (0..5000)
            .map(|index| (index as f64 * 0.001, index as f64 * 0.0005))
            .collect();
        let (points, kind) = simplify_for_import(&at_limit);
        assert_eq!(kind, "SOURCE_GEOMETRY");
        assert_eq!(points.len(), 5000);
    }
}
