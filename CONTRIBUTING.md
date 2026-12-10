# CONTRIBUTING

Thank you for your interest in contributing to **MoonSage Desktop**, a GPL-3.0 fork of [Clash Verge Rev](https://github.com/clash-verge-rev/clash-verge-rev) built for [MoonSage](https://github.com/je00/moonsage). Upstream modifications are recorded in [MOONSAGE-CHANGES.md](MOONSAGE-CHANGES.md).

## Internationalization (i18n)

We welcome translations and improvements to existing locales. For details on contributing translations, please see [CONTRIBUTING_i18n.md](docs/CONTRIBUTING_i18n.md).

## Contribution Expectations

We welcome AI-assisted contributions — AI assistance itself is not a problem. What we require is **ownership**: every pull request must show that the stated problem is understood and that the change deliberately solves it. Incoming pull requests from contributors without write access are screened by an automated review ([`pr-ai-slop-review`](.github/workflows/pr-ai-slop-review.md)) that evaluates this ownership evidence and may label high-risk submissions `ai-slop:med` or `ai-slop:high`. The policy is maintained in that file and compiled into `pr-ai-slop-review.lock.yml` (`gh aw compile`); never edit the lock file by hand. If you want to adjust the review policy, the easiest path is directing an AI coding agent to make the change — the workflow is documented in [AGENTS.md](AGENTS.md).

To make sure your contribution is assessed fairly:

- **Link a pre-existing issue.** Non-trivial changes should fix or implement something already reported in an issue. An issue created after the pull request is a much weaker signal than a genuine problem report.
- **Keep the diff mapped to the issue.** Every changed area should be explainable from the linked issue. Unrelated refactors, formatting churn, or dependency bumps belong in separate pull requests with their own motivation.
- **Describe the problem in your own words.** A short statement of what breaks or what is needed, and why this approach fixes it, is worth more than a long generated report.
- **Validate against the reported behavior.** Show how the reported problem was reproduced and confirmed fixed. Generic checklists and raw tool output are not verification.
- **Do not pad with tests or defensive code.** New tests are not expected by default. Add them only when the linked issue calls for them, keep them minimal, and explain in the pull request why each is necessary; speculative error handling and coverage of hypothetical failure modes inflate the diff without adding value.
- **Disclose AI automation.** If an AI agent produced or co-produced the change, end the pull request body with the model and effort level (for example, `Assisted by: GPT-5.6 High`; effort is optional when your tool does not report it). The PR template intentionally omits this footer; agents add it themselves. Disclosure is transparency only — it does not affect how the change is assessed.

## Development Setup

### Prerequisites

1. **Install Rust and Node.js**: Follow the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your OS. Match the Node.js version in [`.tool-versions`](.tool-versions); [`rust-toolchain.toml`](rust-toolchain.toml) selects the Rust toolchain automatically.
2. **Enable pnpm** (matching `packageManager` in [`package.json`](package.json)):
   ```bash
   npm install --global corepack
   corepack enable
   ```
3. **Ubuntu/Debian system packages** (Linux only):
   ```bash
   sudo apt-get install -y libxslt1.1 libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev patchelf
   ```
4. **Windows**: Ensure Rust (`x86_64-pc-windows-msvc`), Node.js, and GNU `patch` are in `PATH`.

### Install Dependencies & Prebuild

```bash
HUSKY=0 pnpm install --frozen-lockfile
pnpm run prebuild
```

`pnpm dev` builds the vendored privileged service from [`crates/clash-verge-service-ipc`](crates/clash-verge-service-ipc) and starts the desktop app. For frontend-only work, use `pnpm web:dev`.

## Running Checks & Tests

Public CI (`.github/workflows/ci.yml`) runs the following entrypoints directly on a clean checkout:

```bash
# Frontend lint, typecheck, format, vitest (including GPL & release checks), arch/i18n/knip,
# plus Rust fmt/clippy/tests and frontend contract bindings (macOS / local):
scripts/moonsage-check.sh --all

# Individual frontend checks:
pnpm lint
pnpm typecheck
pnpm format:check
pnpm test
pnpm gen:contract --check
```

On Linux (`ubuntu-24.04` / `debian-13`), you can run the Linux Rust clippy & test suite against an archived tree copy:

```bash
tree="$(mktemp -d)"
git archive HEAD | tar -x -C "$tree"
bash "$tree/scripts/moonsage-check-linux.sh" "$tree" 1
```

### GPL Attribution Rules

- Every newly added code file (`.rs`, `.ts`, `.tsx`, `.mjs`) outside `testdata/` and `crates/clash-verge-service-ipc/` must include `SPDX-License-Identifier: GPL-3.0-only` within its first 3 lines.
- Whenever you modify, rename, or delete an upstream Clash Verge Rev or `clash-verge-service-ipc` file, regenerate the GPL change notices before committing:
  ```bash
  node scripts/moonsage-changes.mjs
  ```
- `pnpm test` (`tests/moonsage/gpl.test.ts`) verifies both SPDX headers and `MOONSAGE-CHANGES.md` accuracy.

## Submitting Your Changes

1. Fork the repository and create a feature or bug-fix branch.
2. Run the relevant checks above and ensure no private keys, tokens, or personal hostnames are committed.
3. Submit a pull request under the **GPL-3.0** license.
