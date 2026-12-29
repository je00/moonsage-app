<h1 align="center">
  <img src="./src-tauri/icons/icon.png" alt="MoonSage" width="128" />
  <br>
  MoonSage Desktop
  <br>
</h1>

<h3 align="center">
  The desktop client of <a href="https://github.com/je00/moonsage">MoonSage</a>, forked from <a href="https://github.com/clash-verge-rev/clash-verge-rev">Clash Verge Rev</a>.
</h3>

[简体中文](README.md) · [English](README.en.md) · [Releases](https://github.com/je00/moonsage-app/releases) · [Server Deployment Guide](https://github.com/je00/moonsage/blob/main/docs/deploy-guide.en.md)

## Features

MoonSage Desktop builds on Clash Verge Rev to provide the graphical client for the MoonSage self-hosted intranet and proxy suite. It talks over a local control socket to the bundled `moonsaged` daemon (from [je00/moonsage](https://github.com/je00/moonsage) `client/`):

- **AWG + P2P Low-Latency Direct Links**: Monitor tunnel transport (automatic UDP / TCP failover) and paired peers from the Intranet page and Home card. Paired devices establish direct **AWG P2P hole-punching** links whenever reachable and fall back to your VPS relay automatically otherwise.
- **Three-Tier Progressive Deployment**:
  1. **Tier 1 — Private Intranet & P2P Direct (Bare VPS, No Domain Needed)**: Pair devices via QR code, enrollment code, or offline profile import. Daily Internet traffic stays on the local network; the kill switch is disabled with an explanation until proxy routing is configured.
  2. **Tier 2 — Single-VPS Proxy**: Automatically configure split-routing subscriptions using your VPS's built-in VLESS REALITY exit — no third-party proxy provider required — and unlock the kill switch.
  3. **Tier 3 — Multi-hop & Frontdoor**: Optionally layer upstream proxy providers, custom exits, and custom DNS/routing rules managed from your MoonSage server.
- **Supported Platforms**:
  - **macOS**: Apple Silicon (`aarch64.dmg`) and Intel (`x64.dmg`)
  - **Linux**: x86_64 (`amd64.deb`) and ARM64 (`arm64.deb`), Ubuntu 24.04 / Debian 13+
  - **Windows**: x64 (`x64-setup.exe`)
- **Localization & Signed Auto-Updates**: Ships with 14 UI languages (MoonSage additions ship in Chinese and English, with English fallback for other locales). Signed updates verify minisign signatures and signed version tags (`requireSignedVersion`); auto-check is off by default and supports an optional custom mirror URL in Settings.

## Code signing policy

### Signing Status & OS Bypass Instructions

- **Windows (unsigned)**: Windows installers (`MoonSage_<version>_x64-setup.exe`) are **not code-signed**. Windows SmartScreen may show *"Windows protected your PC"*. Verify `SHA256SUMS` first, then click **"More info" → "Run anyway"**.
- **macOS (signed & notarized since 0.8.0)**: The `.dmg` and the app inside are signed with an Apple Developer ID (Team ID `AFN2B7QTQS`) and notarized by Apple. Download it in a browser, open the `.dmg`, drag `MoonSage` into Applications and double-click it; when macOS asks whether to open an app downloaded from the Internet, click **"Open"**. Nothing else needs to be allowed.
  - 0.7.0 is not signed or notarized, so macOS blocks its first launch: verify `SHA256SUMS`, double-click it once, then click **"Open Anyway"** next to the MoonSage message in **System Settings → Privacy & Security** (CLI: `xattr -dr com.apple.quarantine /Applications/MoonSage.app`).
- **Linux**: `.deb` packages ship with `SHA256SUMS` and GitHub build provenance attestations.

### Verifying `SHA256SUMS` & Build Attestations

Download the installer and `SHA256SUMS` from the same [Release](https://github.com/je00/moonsage-app/releases) into one directory:

```bash
# macOS
shasum -a 256 --ignore-missing -c SHA256SUMS

# Linux
sha256sum --ignore-missing -c SHA256SUMS
```

Windows (PowerShell — compare with the matching line in `SHA256SUMS`, case-insensitive):

```powershell
(Get-FileHash .\MoonSage_<version>_x64-setup.exe -Algorithm SHA256).Hash
```

Verify GitHub Actions build provenance:

```bash
gh attestation verify <installer-file> --repo je00/moonsage-app
```

### Team Roles

Author, code reviewer, and release approver roles are all currently held by maintainer **`je00`**.

### Privacy

MoonSage Desktop **collects no telemetry, analytics, or crash reports**. Configuration, keys, and logs remain on your device. Based on actual code behavior, the app connects only to:

- **Your own server & configured proxy endpoints**: your MoonSage server (via local `moonsaged`), configured proxy nodes, subscriptions, DNS resolvers, and optional WebDAV backup server;
- **Update checks**: auto-check is disabled by default; when triggered or enabled, it contacts GitHub Releases (`je00/moonsage-app`) and any optional mirror configured in Settings;
- **Home IP info card**: queries public IP echo services only while the Home page is visible (see [PRIVACY.md](./PRIVACY.md) Sections 4.5 and 6).

See [PRIVACY.md](./PRIVACY.md) for the complete list of local files and network connections.

## Development

After installing the [Tauri prerequisites](https://tauri.app/start/prerequisites/):

```shell
HUSKY=0 pnpm install --frozen-lockfile
pnpm run prebuild
pnpm dev
```

Run tests and checks (same entrypoints used by public CI):

```shell
pnpm test
scripts/moonsage-check.sh --all
```

See [CONTRIBUTING.md](./CONTRIBUTING.md) and [SECURITY.md](./SECURITY.md) for details. Upstream modifications are tracked in [MOONSAGE-CHANGES.md](./MOONSAGE-CHANGES.md) and [crates/clash-verge-service-ipc/MOONSAGE-CHANGES.md](./crates/clash-verge-service-ipc/MOONSAGE-CHANGES.md).

## Acknowledgement

MoonSage Desktop is forked from [Clash Verge Rev](https://github.com/clash-verge-rev/clash-verge-rev) (GPL-3.0), which builds on:

- [zzzgydi/clash-verge](https://github.com/zzzgydi/clash-verge)
- [tauri-apps/tauri](https://github.com/tauri-apps/tauri)
- [MetaCubeX/mihomo](https://github.com/MetaCubeX/mihomo)
- [vitejs/vite](https://github.com/vitejs/vite)

## License

Licensed under **GNU General Public License v3.0 (GPL-3.0)**. See [LICENSE](./LICENSE).
