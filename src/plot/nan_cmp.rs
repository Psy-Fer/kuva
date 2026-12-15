//! NaN-safe float ordering for sort comparators.

/// A total order on `f64` (and `f32`) for sort comparators: numbers compare as usual
/// (`-0.0 == 0.0`, unlike `f64::total_cmp`), NaN sorts above every number,
/// and NaNs are equal to each other.
///
/// `partial_cmp(..).unwrap_or(Equal)` is not a total order once a key is NaN
/// (NaN "equals" both 1 and 2), and the std sorts may panic on such a
/// comparator; `partial_cmp(..).unwrap()` panics outright. Use `a.nan_cmp(&b)`
/// instead, and `b.nan_cmp(&a)` for descending.
pub(crate) trait NanCmp {
    fn nan_cmp(&self, other: &Self) -> std::cmp::Ordering;
}

macro_rules! impl_nan_cmp {
    ($($t:ty),*) => {$(
        impl NanCmp for $t {
            #[inline]
            fn nan_cmp(&self, other: &Self) -> std::cmp::Ordering {
                self.partial_cmp(other)
                    .unwrap_or_else(|| self.is_nan().cmp(&other.is_nan()))
            }
        }
    )*};
}
impl_nan_cmp!(f64, f32);

#[cfg(test)]
mod tests {
    use super::NanCmp;
    use std::cmp::Ordering;

    const VALUES: [f64; 9] = [
        f64::NAN,
        f64::NEG_INFINITY,
        -1.0,
        -0.0,
        0.0,
        f64::MIN_POSITIVE,
        1.0,
        f64::MAX,
        f64::INFINITY,
    ];

    /// The laws a sort comparator needs (the std sorts may panic without
    /// them): antisymmetry, transitivity, and equality being an equivalence.
    /// Checked over every triple of the special values, both NaN payload
    /// signs included.
    #[test]
    fn nan_cmp_is_a_total_order() {
        let mut vals = VALUES.to_vec();
        vals.push(-f64::NAN);
        for &a in &vals {
            assert_eq!(a.nan_cmp(&a), Ordering::Equal, "{a} reflexive");
            for &b in &vals {
                assert_eq!(a.nan_cmp(&b), b.nan_cmp(&a).reverse(), "{a} {b}");
                for &c in &vals {
                    let ab = a.nan_cmp(&b);
                    if ab == b.nan_cmp(&c) {
                        assert_eq!(a.nan_cmp(&c), ab, "{a} {b} {c} transitive");
                    }
                }
            }
        }
        assert_eq!(f64::NAN.nan_cmp(&f64::INFINITY), Ordering::Greater);
        assert_eq!((-0.0f64).nan_cmp(&0.0), Ordering::Equal);
        assert_eq!(f32::NAN.nan_cmp(&f32::MAX), Ordering::Greater);
    }

    fn permutations(v: &[f64]) -> Vec<Vec<f64>> {
        if v.len() <= 1 {
            return vec![v.to_vec()];
        }
        let mut out = Vec::new();
        for i in 0..v.len() {
            let mut rest = v.to_vec();
            let x = rest.remove(i);
            for mut p in permutations(&rest) {
                p.insert(0, x);
                out.push(p);
            }
        }
        out
    }

    /// Every ordering of a slice with NaNs sorts to the same sequence, with the
    /// NaNs last, ascending and descending.
    #[test]
    fn every_permutation_sorts_the_same() {
        let v = [3.0, f64::NAN, -1.0, f64::NAN, 2.0, f64::INFINITY, 0.0];
        let key = |s: &[f64]| {
            s.iter()
                .map(|x| x.to_bits() & !(1 << 63))
                .collect::<Vec<_>>()
        };
        let mut want_up: Option<Vec<u64>> = None;
        let mut want_down: Option<Vec<u64>> = None;
        for mut p in permutations(&v) {
            let mut q = p.clone();
            p.sort_by(|a, b| a.nan_cmp(b));
            q.sort_by(|a, b| b.nan_cmp(a));
            assert!(p[5].is_nan() && p[6].is_nan(), "{p:?}");
            assert!(q[0].is_nan() && q[1].is_nan(), "{q:?}");
            let (kp, kq) = (key(&p), key(&q));
            assert_eq!(want_up.get_or_insert_with(|| kp.clone()), &kp);
            assert_eq!(want_down.get_or_insert_with(|| kq.clone()), &kq);
        }
    }
}
