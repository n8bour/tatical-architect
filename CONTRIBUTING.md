# Contributing & Development Workflow

FM27 Tactical Architect uses a two-branch release-candidate workflow with Conventional Commits, automated CI checks, and protected branches on GitHub.

## Branching Model

```text
feat/* | fix/* | chore/* | docs/*
        │
        ▼  (Pull Request — squash merge)
       rc  ──► builds Windows RC artifacts & v<version>-rc pre-release
        │
        ▼  (Pull Request — review + CI required)
      main ──► publishes official GitHub Release v<version>
```

- **`main`** — Production-ready code only. Protected on GitHub: direct pushes, force pushes, and deletion are blocked; merges require a Pull Request from `rc` (or `hotfix/*`), passing CI checks, and an approving review from a code owner (see `.github/CODEOWNERS`).
- **`rc`** — Long-lived Release Candidate & integration branch. Protected on GitHub: all changes land via Pull Request with passing CI checks. Pushing to `rc` builds downloadable Windows artifacts (and publishes/updates pre-release `v<version>-rc` whenever `Cargo.toml` contains an unreleased version).
- **Topic branches** — Branch off `rc` using descriptive prefixes:
  - `feat/<short-name>` — new feature
  - `fix/<short-name>` — bug fix
  - `refactor/<short-name>` — refactoring without behavior change
  - `chore/<short-name>` — tooling, dependencies, maintenance
  - `docs/<short-name>` — documentation updates
  - `hotfix/<short-name>` — urgent production fix branched from `main` (merge to `main`, then sync back into `rc`)

## Commit Convention

All commit messages and PR titles follow [Conventional Commits](https://www.conventionalcommits.org/):

```text
<type>(<scope>): <concise imperative summary>
```

- **Types:** `feat`, `fix`, `chore`, `docs`, `refactor`, `perf`, `test`, `ci`, `build`, `style`, `revert`, `release`
- **Scopes:** `core`, `backend`, `app`, `bridge`, `ci`, `docs`, `workflow`, `release`
- **Examples:**
  - `feat(app): add set-piece zone highlights on animated pitch`
  - `fix(bridge): handle empty squad reply without panic`
  - `ci: cache Linux GPUI dependencies across runners`
  - `release: v5.4.0`

Feature PRs into `rc` should be **squash-merged** so `rc` and `main` maintain a clean, scoped history.

## Enable Local Git Hooks

This repository includes version-controlled hooks in `.githooks/` that enforce Conventional Commits (`commit-msg`) and prevent accidental direct pushes to `main` or `rc` (`pre-push`). Enable them once per clone:

```bash
git config core.hooksPath .githooks
```

## Day-to-Day Workflow

1. Sync `rc` and branch off it:
   ```bash
   git checkout rc
   git pull origin rc
   git checkout -b feat/my-change
   ```
2. Make focused commits and run tests locally:
   ```bash
   cargo test --workspace
   ```
   *(On Windows without MSVC build tools, run `cargo test -p ta-core -p ta-backend -p ta-bridge`.)*
3. Push your branch and open a Pull Request targeting **`rc`**.
4. Wait for CI (`Rust tests & checks`, `Conventional PR title`, `Branch flow check`) to pass, then squash-merge into `rc`.

## Cutting a Release

1. Open a branch off `rc` (e.g. `chore/release-5.4.0`), bump `[workspace.package] version` in `Cargo.toml`, and update `.github/RELEASE_NOTES.md`.
2. Merge that PR into `rc`. GitHub Actions will build Windows packages and publish/update the **`v<version>-rc`** pre-release for smoke testing.
3. Once verified, open a Pull Request from **`rc` → `main`** titled `release: v<version>`.
4. After review and CI pass, merge the PR into `main` (use a regular merge commit so `rc` and `main` stay aligned). GitHub Actions automatically builds and publishes the official **`v<version>`** GitHub Release.
