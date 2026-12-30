//! By itself, because it looks at the memory of the whole program.
#![cfg(windows)]

use seekling_native::{memory, watch};

#[test]
fn opening_and_closing_eyes_leaves_nothing_behind() {
    let top = std::env::temp_dir().join(format!("seekling-eyes-{}", std::process::id()));
    std::fs::create_dir(&top).unwrap();
    let round = |n: usize| {
        for i in 0..n {
            let mut e = watch(top.to_str().unwrap()).unwrap();
            if i % 2 == 0 {
                std::fs::write(top.join("f"), "x").unwrap();
            }
            e.look();
        }
        memory().1
    };
    let before = round(20);
    let after = round(300);
    std::fs::remove_dir_all(&top).unwrap();
    // Each has a megabyte.
    assert!(after < before + 8_000_000, "{before} bytes became {after}");
}
