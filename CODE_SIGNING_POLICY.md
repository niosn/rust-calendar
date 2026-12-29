# Code Signing Policy / 代码签名政策

Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

---

## Signing Scope

All official Windows release binaries (`rust-calendar.exe`) published on the [GitHub Releases](https://github.com/niosn/rust-calendar/releases) page are built exclusively from source code in this public repository using GitHub-hosted runners (`windows-latest`) via [`.github/workflows/release.yml`](.github/workflows/release.yml), and signed through SignPath.io before packaging and checksum generation.

## Team Roles

- **Committers & Reviewers**: Repository maintainers with 2FA/MFA enabled on GitHub (`@niosn`).
- **Approvers**: Designated SignPath organization approvers who review release tags and signing requests before release publication.

## Privacy Policy

This program does **not** collect, store, or transmit any user telemetry, analytics, or personal tracking data.

Network requests are made strictly for user-facing calendar features:
- China statutory holiday schedules from public `holiday-cn` mirrors (only the year number is requested).
- Weather forecasts and city geocoding from the public Open-Meteo API (using the city selected by the user; default is Beijing).

All settings and caches are stored locally under `%APPDATA%\rust-calendar\`.
