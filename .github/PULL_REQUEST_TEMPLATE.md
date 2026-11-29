## Summary
<!-- Describe what changed and why. -->

## Scope
<!-- Check all areas touched by this PR. -->
- [ ] `core` (`ta-core` engine / data / i18n / bridge protocol)
- [ ] `backend` (`ta-backend` fmsave / plugin / TCP / storage)
- [ ] `app` (`ta-app` GPUI screens / widgets / theme)
- [ ] `bridge` (`TacticalBibleBridge` C# plugin or `ta-bridge` `fmb` CLI)
- [ ] `ci` / `workflow` / `docs`

## Target Branch
- Feature / fix / chore PRs target **`rc`**.
- Release promotion PRs go from **`rc` → `main`** (or emergency **`hotfix/*` → `main`**).

## Verification Checklist
- [ ] PR title follows Conventional Commits (`<type>(<scope>): <summary>`).
- [ ] `cargo test --workspace` (or CI `Rust tests & checks`) passes.
- [ ] New UI text has both EN and PT translations and fits a 1000×680 window (if applicable).
- [ ] Bridge write commands enforce `--yes` and refusal tests (if applicable).
- [ ] `README.md` / `bridge/README.md` / `.github/RELEASE_NOTES.md` updated as needed.
