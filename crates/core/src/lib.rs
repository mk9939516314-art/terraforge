//! Deterministic seeded terrain height (integer-only, identical on every ABI).

pub mod world;

fn hash(seed: u64, x: i64, z: i64) -> u64 {
    let mut h = seed ^ (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^= (z as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^ (h >> 31)
}

/// Surface height of a column, in 48..80.
pub fn height(seed: u64, x: i64, z: i64) -> i32 {
    const CELL: i64 = 16;
    let (cx, cz) = (x.div_euclid(CELL), z.div_euclid(CELL));
    let (fx, fz) = (x.rem_euclid(CELL), z.rem_euclid(CELL));
    let v = |dx, dz| (hash(seed, cx + dx, cz + dz) % 32) as i64;
    let top = v(0, 0) * (CELL - fx) + v(1, 0) * fx;
    let bottom = v(0, 1) * (CELL - fx) + v(1, 1) * fx;
    48 + ((top * (CELL - fz) + bottom * fz) / (CELL * CELL)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_bounded_and_seeded() {
        let mut differs = false;
        for x in -100..100 {
            for z in -100..100 {
                let h = height(7, x, z);
                assert_eq!(h, height(7, x, z));
                assert!((48..80).contains(&h));
                assert!((h - height(7, x + 1, z)).abs() <= 2);
                differs |= h != height(8, x, z);
            }
        }
        assert!(differs);
    }
}
