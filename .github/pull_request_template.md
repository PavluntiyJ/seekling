## Summary

What this changes, and why:

## Verification

- [ ] `scripts\ci.ps1 -Quick` passes (or docs-only change)
- [ ] `scripts\mutants.ps1` was run, if tests of the engine or code they cover changed
- [ ] `scripts\headless.ps1 ui.ps1` and `scripts\headless.ps1 actions.ps1` pass, if the window changed
- [ ] `CHANGELOG.md` updated (for user-visible changes)
- [ ] No real file names, no `.sfidx` files, no personal data
