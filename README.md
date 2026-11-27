<div align="right">

**English** | [Русский](README_RU.md)

</div>

<div align="center">

<img src="assets/icon.png" alt="FastWU icon" width="72" />

# FastWU

[![Release](https://img.shields.io/github/v/release/OutLaid/FastWU?include_prereleases&style=flat-square)](https://github.com/OutLaid/FastWU/releases)
[![License: GPL-3.0](https://img.shields.io/github/license/OutLaid/FastWU?style=flat-square)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D4?style=flat-square)](https://github.com/OutLaid/FastWU/releases)
[![Sponsor](https://img.shields.io/badge/sponsor-GitHub-ea4aaa?logo=githubsponsors&logoColor=white)](https://github.com/sponsors/OutLaid)

</div>

FastWU is a lightweight Windows Update manager and OS recovery utility built in Rust (`eframe`/`egui`). It pairs Windows Update Agent (WUA) discovery with accelerated multi-threaded downloads from the Microsoft Update Catalog, direct `DISM` installation, in-place ISO repair, and system maintenance tools under strict manual user control.

---

## Screenshots

<table>
  <tr>
    <td width="50%">
      <img src="docs/screenshots/updates-dark-en.png" alt="FastWU Updates view (Dark, English)" />
    </td>
    <td width="50%">
      <img src="docs/screenshots/updates-light-ru.png" alt="FastWU Updates view (Light, Russian)" />
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/screenshots/iso-dark-en.png" alt="FastWU ISO Recovery view (Dark, English)" />
    </td>
    <td width="50%">
      <img src="docs/screenshots/maintenance-light-en.png" alt="FastWU Maintenance view (Light, English)" />
    </td>
  </tr>
</table>

---

## Features

* **Manual-First Control:** Nothing downloads, installs, hides, or reboots without explicit user action.
* **Accelerated Catalog Downloads:** Queries the Microsoft Update Catalog for Security, Cumulative, Optional/Preview, Driver, and Defender updates using a native Rust multi-threaded HTTP Range engine (1–16 threads, `.part` resume, bandwidth cap, HTTP/HTTPS/SOCKS5 proxy) or optional SHA-256 verified `aria2c`.
* **Checkpoint & DISM Handling:** Automatically resolves and orders multi-file Checkpoint cumulative update bundles, supports **Download Only** mode, installs or uninstalls `.msu`/`.cab` packages via `DISM`, and decodes common WU/DISM error codes with one-click repair actions.
* **In-Place ISO Recovery:** Matches your Windows edition, architecture, and language for official repair ISOs (or uses a direct ISO URL / local `.iso` file), verifies `setup.exe`, and handles mounting and dismounting cleanly.
* **WinSxS & System Maintenance:** Built-in actions to reset the Windows Update cache (`SoftwareDistribution` / `catroot2`), run `DISM /RestoreHealth`, clean superseded `WinSxS` components (`/StartComponentCleanup`), run `sfc /scannow`, and pause automatic updates for 1–5 weeks.
* **Fluent UI & Localization:** Native Windows 11 Light/Dark/System themes, instant **English** and **Russian** switching, optional system tray minimize, and GitHub Releases update checks.

---

## Download & Installation

Grab the latest build from [GitHub Releases](https://github.com/OutLaid/FastWU/releases):

| Package | Best for | Storage Location |
| :--- | :--- | :--- |
| **`FastWU-v*-x64-setup.exe`** | Standard installation | Installs to `Program Files\FastWU`; stores `config.toml`, `fastwu.log`, and update cache in `%LOCALAPPDATA%\FastWU\` |
| **`FastWU-v*-x64-portable.zip`** | USB drives / no-install use | Includes `portable.flag` next to `FastWU.exe`; stores `config.toml`, `fastwu.log`, and `cache\` in the executable's directory |

> **Storage Mode Rule:** FastWU checks for `portable.flag` in the same folder as `FastWU.exe`. When `portable.flag` is present (and the folder is writable), all configuration, logs, and cached packages stay portable beside the executable; otherwise, FastWU uses `%LOCALAPPDATA%\FastWU\`.

### System Requirements

* Windows 10 (1903+) or Windows 11 (`x64`)
* Administrator privileges (requested via embedded UAC manifest for `DISM`, `sfc`, and WUA operations)

---

## Security & SmartScreen

* **Official Microsoft Sources Only:** Update packages and ISOs are fetched from official Microsoft download domains (`catalog.update.microsoft.com`, `download.windowsupdate.com`, `microsoft.com`).
* **Integrity & Signature Verification:** Downloaded `.msu`/`.cab` files are verified against Catalog SHA-1 hashes and Microsoft Authenticode signatures (`WinVerifyTrust` / `X509Chain`) before `DISM` or ISO `setup.exe` is invoked.
* **Transparent CI Builds:** Release binaries, installers, and `SHA256SUMS.txt` checksums are built directly from public source on GitHub Actions (`windows-latest`). You can verify any download with:
  ```powershell
  Get-FileHash .\FastWU-v0.1.0-beta.1-x64-setup.exe -Algorithm SHA256
  ```
* **About Windows SmartScreen:** Because FastWU is an independent open-source project without an expensive commercial Authenticode code-signing certificate, Windows SmartScreen may display *"Windows protected your PC"* on new releases. Verify the file hash against `SHA256SUMS.txt` on the release page, click **More info**, and choose **Run anyway**.

---

## Building from Source

Requires the [Rust toolchain](https://rustup.rs/) (`stable-x86_64-pc-windows-msvc`) and Visual Studio Build Tools / Windows SDK:

```powershell
cargo build --release
```

The release binary is written to `target\release\FastWU.exe`.

---

## Support

If FastWU saves you time fixing stubborn Windows updates, you can support ongoing development via [GitHub Sponsors](https://github.com/sponsors/OutLaid).

---

## License & Disclaimer

Licensed under the **GNU General Public License v3.0** — see [`LICENSE`](LICENSE).

FastWU is an independent open-source utility and is not affiliated with, endorsed by, or sponsored by Microsoft Corporation. Installing OS updates and running repair tools modifies system state; back up important data before making system changes.
