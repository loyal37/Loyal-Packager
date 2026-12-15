//! Silver Palace stores the smooth outline normal in tangent space in vertex B/A.

type Vec3 = [f64; 3];
const FLAT: [u8; 2] = [128, 128];

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross([x, y, z]: Vec3, [a, b, c]: Vec3) -> Vec3 {
    [y * c - z * b, z * a - x * c, x * b - y * a]
}

fn unit(v: Vec3) -> Option<Vec3> {
    let length = dot(v, v).sqrt();
    (length > 1e-10).then(|| v.map(|x| x / length))
}

fn normal(frame: &[i16; 8]) -> Option<Vec3> {
    unit([frame[4] as f64, frame[5] as f64, frame[6] as f64])
}

fn project(frame: &[i16; 8], smooth: Vec3) -> Option<[u8; 2]> {
    let t = unit([frame[0] as f64, frame[1] as f64, frame[2] as f64])?;
    let n = normal(frame)?;
    let sign = frame[7].signum() as f64;
    let b = unit(cross(n, t))?.map(|x| x * sign);
    let alignment = dot(n, smooth);
    if sign == 0.0 || alignment < 0.0872 {
        return None; // More than 85 degrees from a surface normal.
    }
    if alignment > 0.99999 {
        return Some(FLAT);
    }

    // Packed T and N can be slightly non-orthogonal. Solve TBN using Cramer's
    // rule. Octahedral normalization cancels the determinant's magnitude.
    let x = dot(smooth, cross(b, n)) * sign;
    let y = dot(smooth, cross(n, t)) * sign;
    let z = dot(smooth, cross(t, b)) * sign;
    if z <= 0.0 {
        return None;
    }
    let sum = x.abs() + y.abs() + z;
    Some([x, y].map(|c| ((c / sum + 1.0) * 127.5).round_ties_even() as u8))
}

/// Process one material at a time. Coincident vertices across a UV or shading
/// seam share a direction, but each split retains its own tangent frame.
pub(super) fn encode(positions: &[[f32; 3]], tangents: &[[i16; 8]]) -> Option<Vec<[u8; 2]>> {
    if positions.len() != tangents.len() || positions.iter().flatten().any(|x| !x.is_finite()) {
        return None;
    }
    let mut order = Vec::new();
    order.try_reserve_exact(positions.len()).ok()?;
    order.extend(0..positions.len());
    // Use the original index to keep normal summation deterministic. Treat
    // +0.0 and -0.0 as one position without merging nearby surfaces.
    order.sort_unstable_by_key(|&i| {
        (
            positions[i].map(|x| if x == 0.0 { 0 } else { x.to_bits() }),
            i,
        )
    });
    let mut result = Vec::new();
    result.try_reserve_exact(positions.len()).ok()?;
    result.resize(positions.len(), FLAT);
    for group in order.chunk_by(|&a, &b| positions[a] == positions[b]) {
        if group.len() == 1 {
            continue;
        }
        let sum = group.iter().try_fold([0.0; 3], |acc, &i| {
            let n = normal(&tangents[i])?;
            Some(std::array::from_fn(|j| acc[j] + n[j]))
        });
        let Some(smooth) = sum.and_then(unit) else {
            continue;
        };
        for &i in group {
            let Some(ba) = project(&tangents[i], smooth) else {
                // A degenerate frame or an opposing face invalidates the
                // entire seam, including any splits already processed.
                for &split in group {
                    result[split] = FLAT;
                }
                break;
            };
            result[i] = ba;
        }
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    const UP: [i16; 8] = [127, 0, 0, 127, 0, 0, 127, 127];
    const SIDE: [i16; 8] = [127, 0, 0, 127, 0, 127, 0, 127];

    #[test]
    fn split_vertices_share_a_normal_in_their_own_frames() {
        let positions = [[0.0; 3], [0.0, 0.0, 0.001], [-0.0; 3]];
        let mut frames = [UP, UP, SIDE];
        assert_eq!(
            encode(&positions, &frames).unwrap(),
            [[128, 191], FLAT, [128, 64]]
        );
        frames[0][7] = -127;
        frames[2][7] = -127;
        assert_eq!(
            encode(&positions, &frames).unwrap(),
            [[128, 64], FLAT, [128, 191]]
        );
    }

    #[test]
    fn solves_a_quantized_nonorthogonal_frame() {
        let frames = [
            [30000, 0, 10000, 0, 0, 0, 32767, 32767],
            [0, 127, 0, 0, 127, 0, 0, 127],
        ];
        assert_eq!(
            encode(&[[0.0; 3]; 2], &frames).unwrap(),
            [[206, 128], [128, 191]]
        );
    }

    #[test]
    fn bad_frames_or_opposed_faces_fall_back_for_the_whole_seam() {
        let mut parallel = UP;
        parallel[0] = 0;
        parallel[2] = 127;
        let mut down = UP;
        down[6] = -127;
        for last in [parallel, down, [0; 8]] {
            assert_eq!(
                encode(&[[0.0; 3]; 3], &[UP, SIDE, last]).unwrap(),
                [FLAT; 3]
            );
        }
        assert!(encode(&[[f32::NAN; 3]], &[UP]).is_none());
        assert!(encode(&[], &[UP]).is_none());
    }
}
