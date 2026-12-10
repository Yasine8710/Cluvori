# Cluvori agent rules

- Product rules: knowledge/spec.md. How it is built and the milestones: knowledge/architecture.md. Read the relevant section, not the whole file.
- Work one GitHub issue at a time, branch per issue from main, PR ends with `Closes #N`.
- Gate: `scripts/check.ps1` must pass before each commit. Show its output.
- Privacy (spec section 7) is a hard requirement. Never weaken it to make a test pass.
- Never send input to the owner's live desktop from tests. Live checks go in tests/live-checklist.md.
- Logic without Windows calls goes in cluvori-core with unit tests.
- Teko is a reference only: read it, do not copy files from it.
- Edit Rust/JS with the Edit tool or Python, never PowerShell Set-Content.
- Commits: one line, past tense, `<Action>: <What> (<Metrics>). <Details>.`
- Repo is PRIVATE until the owner says otherwise. MIT.
