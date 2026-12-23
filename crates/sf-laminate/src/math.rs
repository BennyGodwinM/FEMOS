//! Small dense linear algebra: Gauss-Jordan inversion with partial pivoting.

use crate::LamError;

pub(crate) type M3 = [[f64; 3]; 3];
pub(crate) type V3 = [f64; 3];

pub(crate) fn mul(m: &M3, v: &V3) -> V3 {
    std::array::from_fn(|i| (0..3).map(|j| m[i][j] * v[j]).sum())
}

pub(crate) fn add(a: &V3, b: &V3) -> V3 {
    std::array::from_fn(|i| a[i] + b[i])
}

pub(crate) fn sub(a: &V3, b: &V3) -> V3 {
    std::array::from_fn(|i| a[i] - b[i])
}

/// Inverse of an N x N matrix. The matrix is first equilibrated by its
/// diagonal so that blocks of very different magnitude (A and D) pivot well.
pub(crate) fn invert<const N: usize>(
    m: &[[f64; N]; N],
    what: &str,
) -> Result<[[f64; N]; N], LamError> {
    let singular = || LamError::Singular(what.to_string());
    let mut scale = [0.0; N];
    for i in 0..N {
        let d = m[i][i].abs();
        if !(d.is_finite() && d > 0.0) {
            return Err(singular());
        }
        scale[i] = 1.0 / d.sqrt();
    }
    let mut a: [[f64; N]; N] =
        std::array::from_fn(|i| std::array::from_fn(|j| m[i][j] * scale[i] * scale[j]));
    let mut inv: [[f64; N]; N] =
        std::array::from_fn(|i| std::array::from_fn(|j| if i == j { 1.0 } else { 0.0 }));
    for col in 0..N {
        let mut pivot = col;
        for row in col + 1..N {
            if a[row][col].abs() > a[pivot][col].abs() {
                pivot = row;
            }
        }
        if !(a[pivot][col].is_finite() && a[pivot][col].abs() > 1e-12) {
            return Err(singular());
        }
        a.swap(col, pivot);
        inv.swap(col, pivot);
        let p = a[col][col];
        for j in 0..N {
            a[col][j] /= p;
            inv[col][j] /= p;
        }
        for row in 0..N {
            if row == col {
                continue;
            }
            let factor = a[row][col];
            for j in 0..N {
                a[row][j] -= factor * a[col][j];
                inv[row][j] -= factor * inv[col][j];
            }
        }
    }
    Ok(std::array::from_fn(|i| {
        std::array::from_fn(|j| inv[i][j] * scale[i] * scale[j])
    }))
}
