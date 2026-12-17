//! Rare fallbacks for uncertain floating-point determinants and comparisons.
//! Finite binary floats are integers times a common power of two. Choose the
//! exponent from the inputs so ordinary coordinates need only a few limbs.
use crate::{Point, math::scale_by};
use num_bigint::BigInt;
use num_traits::{Float, ToPrimitive};

fn exponent(values: impl Iterator<Item = f64>) -> i32 {
    values
        .filter(|&x| x != 0.)
        .map(|x| i32::from(x.integer_decode().1))
        .min()
        .unwrap_or(0)
}

fn integer(x: f64, e: i32) -> BigInt {
    if x == 0. {
        return BigInt::ZERO;
    }
    let (m, power, sign) = x.integer_decode();
    BigInt::from(m as i64 * i64::from(sign)) << (i32::from(power) - e)
}

pub(crate) fn turn(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    let e = exponent([a, b, c].into_iter().flatten());
    let [a, b, c] = [a, b, c].map(|p| p.map(|x| integer(x, e)));
    let det = (&b[0] - &a[0]) * (&c[1] - &a[1]) - (&b[1] - &a[1]) * (&c[0] - &a[0]);
    f64::from(det.cmp(&BigInt::ZERO) as i8)
}

pub(crate) fn closer(a: Point, b: Point, distance: f64) -> bool {
    let e = exponent(a.into_iter().chain(b).chain([distance]));
    let squared: BigInt = a
        .into_iter()
        .zip(b)
        .map(|(x, y)| (integer(x, e) - integer(y, e)).pow(2))
        .sum();
    squared < integer(distance, e).pow(2)
}

// Sum edge cross products. Translation cancels exactly for a closed ring.
fn twice_area(face: &[u32], p: impl Fn(u32) -> [BigInt; 3]) -> [BigInt; 3] {
    let mut sum = [const { BigInt::ZERO }; 3];
    let mut a = p(face[face.len() - 1]);
    for &index in face {
        let b = p(index);
        for (i, value) in sum.iter_mut().enumerate() {
            let (j, k) = ((i + 1) % 3, (i + 2) % 3);
            *value += &a[j] * &b[k] - &a[k] * &b[j];
        }
        a = b;
    }
    sum
}

// Keep a common binary scale even when the magnitude cannot fit in an f64.
pub(crate) fn area(face: &[u32], p: impl Fn(u32) -> Point) -> (Point, i32) {
    let e = exponent(face.iter().flat_map(|&i| p(i)));
    let sum = twice_area(face, |i| p(i).map(|x| integer(x, e)));
    let bits = sum.iter().map(BigInt::bits).max().unwrap() as i32;
    let vector = sum.map(|v| {
        let shift = (v.bits() as i32 - 512).max(0);
        let sign = f64::from(v.cmp(&BigInt::ZERO) as i8);
        scale_by(
            sign * (v.magnitude() >> shift).to_f64().unwrap(),
            shift - bits,
        )
    });
    (vector, 2 * e + bits - 1)
}

pub(crate) fn volume(faces: &[&[u32]], positions: &[Point]) -> f64 {
    let e = exponent(
        faces
            .iter()
            .flat_map(|f| f.iter())
            .flat_map(|&i| positions[i as usize]),
    );
    let p = |i: u32| positions[i as usize].map(|x| integer(x, e));
    // A closed shell permits the world origin. No rounded vertex differences
    // enter either the triangle determinants or their sum.
    let mut sum = BigInt::ZERO;
    for face in faces {
        for (x, y) in p(face[0]).into_iter().zip(twice_area(face, p)) {
            sum += x * y;
        }
    }
    let shift = (sum.bits() as i32 - 512).max(0);
    scale_by(
        (sum.magnitude() >> shift).to_f64().unwrap() / 6.,
        3 * e + shift,
    )
}
