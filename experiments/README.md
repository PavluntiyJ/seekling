# Experiments

An archive of early prototypes, kept for reference. It is not part of the workspace, and CI does not build or test it, so it may no longer compile with the
pinned Blood. The program itself is in `src/`.

`parity` is not one of them. It asks the Blood engine and its Rust port the same questions and compares the answers:
`experiments\parity\run.ps1`. It goes when `src/engine` goes. `linux.py` beside it does the same for the two `sf` for Linux, and CI runs it.
