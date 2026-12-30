# Fuzzing

Everything the engine reads from outside has a target: `index` (`.sfidx`), `pdf`, `zip` (Office, OpenDocument and EPUB), `efu`,
`ntfs` (journal, folder reports, cluster runs and file records) and `release` (GitHub's answer about the newest release).

First make the samples to start from, out of what the tests use. `corpus` is not committed.

    SEEKLING_CORPUS=$PWD/fuzz/corpus cargo test -p seekling-engine write_corpus -- --ignored

In PowerShell:

    $env:SEEKLING_CORPUS = "$PWD\fuzz\corpus"; cargo test -p seekling-engine write_corpus -- --ignored

On Linux, with a nightly compiler and [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz):

    cargo +nightly fuzz run pdf

cargo-fuzz doesn't run on Windows. There, this damages the samples blindly, for so many seconds each. `--cfg fuzzing` lets it see panics
that the program catches where it reads documents.

    $env:RUSTFLAGS = '--cfg fuzzing'; cargo run --release --no-default-features --manifest-path fuzz/Cargo.toml -- 10

After the seconds can come a number to start from and the name of one target.

What made a target panic is kept in `fuzz/artifacts`.
