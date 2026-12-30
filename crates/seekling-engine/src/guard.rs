//! What a damaged document can't get past.

/// Runs a reader of untrusted data. The readers check what they read, but a mistake in one must cost the user the text of one
/// file and not the program. Tests and fuzzing are there to find such mistakes, so nothing is caught in them.
pub(crate) fn guarded<T>(read: impl FnOnce() -> Option<T>) -> Option<T> {
    if cfg!(any(test, fuzzing)) { read() } else { caught(read) }
}

fn caught<T>(read: impl FnOnce() -> Option<T>) -> Option<T> {
    // Nothing that `read` changed is looked at after a panic: all of it is thrown away with the result.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).unwrap_or(None)
}

#[test]
fn a_panic_ends_at_the_guard() {
    let empty: Vec<u8> = Vec::new();
    assert_eq!(caught(|| Some(empty[std::hint::black_box(3)])), None);
    assert_eq!(caught(|| Some(7)), Some(7));
}
