//! Small dense solver for the generalised symmetric eigenproblem
//! `G c = mu K c` with `K` symmetric positive definite. Matrices are square,
//! row-major.

use crate::PanelError;

/// Largest eigenvalue `mu`, its eigenvector, and the largest `|mu|`.
pub(crate) struct Extreme {
    pub mu: f64,
    pub largest_magnitude: f64,
    pub vector: Vec<f64>,
}

/// Solves `G c = mu K c` for the algebraically largest `mu`.
///
/// `K = L L^T` (Cholesky, after scaling `K` to a unit diagonal), then the
/// symmetric matrix `L^-1 G L^-T` is diagonalised by cyclic Jacobi rotations.
pub(crate) fn largest_generalised(
    n: usize,
    mut k: Vec<f64>,
    mut g: Vec<f64>,
) -> Result<Extreme, PanelError> {
    let singular = || {
        PanelError::Unsolvable(
            "the stiffness matrix is not positive definite: the edge conditions leave a rigid \
             body motion, the stiffnesses are not positive definite, or there are too many \
             polynomial terms for the arithmetic"
                .to_string(),
        )
    };
    let mut scale = vec![0.0; n];
    for i in 0..n {
        let d = k[i * n + i];
        if !(d.is_finite() && d > 0.0) {
            return Err(singular());
        }
        scale[i] = 1.0 / d.sqrt();
    }
    for i in 0..n {
        for j in 0..n {
            k[i * n + j] *= scale[i] * scale[j];
            g[i * n + j] *= scale[i] * scale[j];
        }
    }
    // Cholesky, lower triangle of k becomes L.
    for j in 0..n {
        let mut d = k[j * n + j];
        for p in 0..j {
            d -= k[j * n + p] * k[j * n + p];
        }
        if !(d.is_finite() && d > 1e-13) {
            return Err(singular());
        }
        let d = d.sqrt();
        k[j * n + j] = d;
        for i in j + 1..n {
            let mut s = k[i * n + j];
            for p in 0..j {
                s -= k[i * n + p] * k[j * n + p];
            }
            k[i * n + j] = s / d;
        }
    }
    // g := L^-1 g, then g := g L^-T.
    for c in 0..n {
        for i in 0..n {
            let mut s = g[i * n + c];
            for p in 0..i {
                s -= k[i * n + p] * g[p * n + c];
            }
            g[i * n + c] = s / k[i * n + i];
        }
    }
    for r in 0..n {
        for i in 0..n {
            let mut s = g[r * n + i];
            for p in 0..i {
                s -= k[i * n + p] * g[r * n + p];
            }
            g[r * n + i] = s / k[i * n + i];
        }
    }
    for i in 0..n {
        for j in i + 1..n {
            let m = 0.5 * (g[i * n + j] + g[j * n + i]);
            g[i * n + j] = m;
            g[j * n + i] = m;
        }
    }
    let (values, vectors) = jacobi(n, g);
    let mut best = 0;
    let mut largest_magnitude: f64 = 0.0;
    for (i, v) in values.iter().enumerate() {
        largest_magnitude = largest_magnitude.max(v.abs());
        if *v > values[best] {
            best = i;
        }
    }
    // c = L^-T y, then undo the scaling.
    let mut c: Vec<f64> = (0..n).map(|i| vectors[i * n + best]).collect();
    for i in (0..n).rev() {
        let mut s = c[i];
        for p in i + 1..n {
            s -= k[p * n + i] * c[p];
        }
        c[i] = s / k[i * n + i];
    }
    for i in 0..n {
        c[i] *= scale[i];
    }
    Ok(Extreme {
        mu: values[best],
        largest_magnitude,
        vector: c,
    })
}

/// Eigenvalues and eigenvectors (columns) of a symmetric matrix.
fn jacobi(n: usize, mut a: Vec<f64>) -> (Vec<f64>, Vec<f64>) {
    let mut v = vec![0.0; n * n];
    for i in 0..n {
        v[i * n + i] = 1.0;
    }
    let norm: f64 = a.iter().map(|x| x * x).sum::<f64>().sqrt();
    let tiny = 1e-15 * norm / (n.max(1) as f64);
    for _sweep in 0..60 {
        let mut rotated = false;
        for p in 0..n {
            for q in p + 1..n {
                let apq = a[p * n + q];
                if apq.abs() <= tiny {
                    continue;
                }
                rotated = true;
                let theta = (a[q * n + q] - a[p * n + p]) / (2.0 * apq);
                let t = theta.signum() / (theta.abs() + theta.hypot(1.0));
                let c = 1.0 / t.hypot(1.0);
                let s = t * c;
                for i in 0..n {
                    let (x, y) = (a[i * n + p], a[i * n + q]);
                    a[i * n + p] = c * x - s * y;
                    a[i * n + q] = s * x + c * y;
                }
                for i in 0..n {
                    let (x, y) = (a[p * n + i], a[q * n + i]);
                    a[p * n + i] = c * x - s * y;
                    a[q * n + i] = s * x + c * y;
                }
                for i in 0..n {
                    let (x, y) = (v[i * n + p], v[i * n + q]);
                    v[i * n + p] = c * x - s * y;
                    v[i * n + q] = s * x + c * y;
                }
            }
        }
        if !rotated {
            break;
        }
    }
    ((0..n).map(|i| a[i * n + i]).collect(), v)
}
