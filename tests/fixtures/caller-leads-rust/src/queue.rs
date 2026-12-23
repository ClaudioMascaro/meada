pub fn all(drain: fn() -> u8) -> Vec<u8> {
    let first = drain();
    vec![first, crate::job::flush()]
}
