/// Computes the sum of two 32-bit integers quickly.
pub fn add(a: i32, b: i32) -> i32 {
    a + b
}

/// Computes the saturating difference of two integers.
pub fn subtract(a: i32, b: i32) -> i32 {
    a.saturating_sub(b)
}
