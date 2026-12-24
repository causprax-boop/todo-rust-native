# Security Policy

## Supported Versions

| Version | Supported |
| ------- | --------- |
| `0.8.x` | Yes       |
| `< 0.8` | No        |

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities.

Instead, use **GitHub Private Vulnerability Reporting** under this repository's **Security** tab (once enabled on the public repo) to report issues privately, including reproduction steps and impact.

## Security Notes for Users

- **Local storage:** Tasks, settings, and optional sync credentials (Wi-Fi PIN or GitHub Personal Access Token) are stored locally in your OS app-data folder (`%LOCALAPPDATA%\RustTodo` on Windows, private app storage on Android with `allowBackup="false"`). Never share your `settings.json`.
- **Local Wi-Fi sync:** Runs a PIN-protected HTTP server on your local network (`48765` by default). Only enable it on trusted private Wi-Fi networks — traffic over LAN HTTP is not TLS-encrypted. Use **GitHub Gist** (HTTPS) or an encrypted **Shared Folder** when syncing over untrusted networks.
- **GitHub Gist sync:** Use a fine-grained or classic Personal Access Token scoped **only** to `gist`. Tasks creates a **private** gist and never prints or logs the token.
- **Android release builds:** Gradle signs release APKs using your private `mobile/android/key.properties` (see `key.properties.example`) when present, and falls back to the debug key for local contributor builds. Never commit `key.properties` or any `.jks` / `.keystore` file.
