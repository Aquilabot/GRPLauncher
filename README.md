<div align="center">
  <img src="src-tauri/icons/icon.png" width="84" alt="GRPLauncher" />
  <h1>GRPLauncher</h1>
  <p><strong>Open-source launcher to play <em>Tom Clancy's Ghost Recon Phantoms</em> on a community-run server.</strong></p>
  <p>
    <a href="https://github.com/Aquilabot/GRPLauncher/releases/latest"><img src="https://img.shields.io/github/v/release/Aquilabot/GRPLauncher?label=Download&color=3ecf8e" alt="Latest release" /></a>
    <a href="https://github.com/Aquilabot/GRPLauncher/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/Aquilabot/GRPLauncher/release.yml?label=build" alt="Release build" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-MPL--2.0-blue" alt="MPL-2.0 License" /></a>
    <a href="https://ko-fi.com/aquilabot"><img src="https://img.shields.io/badge/Support%20on-Ko--fi-ff5e5b?logo=ko-fi&logoColor=white" alt="Support on Ko-fi" /></a>
  </p>
  <p>
    <a href="https://github.com/Aquilabot/GRPLauncher/releases/latest">Download</a> ·
    <a href="https://grp.limacashout.pro/status/">Server Status</a> ·
    <a href="LEEME.txt">Guía en español</a> ·
    <a href="https://ko-fi.com/aquilabot">Support on Ko-fi</a>
  </p>
</div>

---

## Quick start

1. Download **`GRPLauncher-Setup.exe`** (recommended) from the [latest GitHub release](https://github.com/Aquilabot/GRPLauncher/releases/latest) and run it.
   - Installs per-user into `%LOCALAPPDATA%\GRPLauncher` (no administrator rights needed), creates shortcuts, and installs Microsoft Edge WebView2 Runtime automatically if missing.
   - Prefer portable? Download **`GRPLauncher.zip`**, extract the entire folder anywhere on your PC (do not run it from inside the `.zip`), and open **`GRPLauncher.exe`**.
2. Open **GRP Launcher**, pick **New account** (the launcher is in Spanish and English: **ES / EN**, top right), choose a nickname and password, and click **CREATE ACCOUNT AND PLAY**.
   - Registration is free — no invitation code required.
   - On first launch, the launcher downloads the game (~4 GB) and installs DirectX 9 if missing.
   - Future updates to both the launcher and the game happen automatically.

> **¿Hablas español?** Dentro del `.zip` encontrarás [`LEEME.txt`](LEEME.txt) con las instrucciones completas de instalación, opciones y solución de problemas.

> **Windows SmartScreen / Antivirus note:** `GRPLauncher.exe` is not code-signed yet, so Windows SmartScreen or antivirus software may warn on first run. Every release binary is compiled publicly by GitHub Actions from this repository's source code (see [Code signing policy](#code-signing-policy)), and [`LEEME.txt`](LEEME.txt) explains how to allow or exclude the launcher folder.

---

## Features

- **Community server (60 Hz, LatAm / São Paulo):** Full lobby, store, weapon customization, mystery boxes, all 8 maps across Conquest, Onslaught, and Holdout, plus adaptive bots in Quick Play (*Basic Training*) and Team Deathmatch so you can play at any hour (and PvP-only Team Capture). Check live server status at [grp.limacashout.pro/status](https://grp.limacashout.pro/status/).
- **Modern client improvements:**
  - Unlocked frame rate (automatic monitor refresh rate up to 240 FPS) and resolutions above 1920×1200.
  - Configurable field of view (**FOV 70°–110°**).
  - Unthrottled mouse movement (removes the per-frame fast-turn cap), focal-length sensitivity scaling, and separate ADS / scope multipliers.
  - Exact mouse sensitivity input with a built-in converter from **cm/360° + DPI** or other shooters (*The Finals, CS2, Apex Legends, Valorant, Overwatch 2, Call of Duty, Fortnite, Rainbow Six Siege*).
- **Vulkan rendering via DXVK** *(Windows, optional, enabled by default)*: runs the game through DXVK after checking for Vulkan 1.3 support, with automatic fallback to DirectX 9 if your GPU or driver does not support it.
- **Voice chat in the game:** our `version.dll` connects the game's own voice chat to the community voice server; there is nothing to install or press in the launcher (since version 29 the separate Mumble button is gone).
- **Native Linux support:** Builds natively with Tauri 2 and launches the game through `umu-run` / Proton.
- **Simple and private:** Per-user Windows installer (with automatic WebView2 setup and clean uninstall that keeps the game folder) or zero-registry portable `.zip`, no telemetry or ads ([`PRIVACY.md`](PRIVACY.md)), encrypted HTTPS authentication, and automatic self-updates.

---

## Support the project

This server and launcher are **100% free and non-profit**. If you enjoy playing Ghost Recon Phantoms again and want to help keep the community server online, voluntary donations go directly toward monthly VPS hosting costs (São Paulo) and ongoing development.

[![Support on Ko-fi](https://img.shields.io/badge/Support%20this%20project%20on-Ko--fi-ff5e5b?style=for-the-badge&logo=ko-fi&logoColor=white)](https://ko-fi.com/aquilabot)

*¿Te gusta el proyecto? Puedes apoyar voluntariamente en [ko-fi.com/aquilabot](https://ko-fi.com/aquilabot) para ayudar a cubrir los costos mensuales del servidor (VPS) y el mantenimiento del juego.*

> Donations are strictly voluntary — no pay-to-win, paid access, or in-game advantages are sold.
> *Independent community preservation project, not affiliated with or endorsed by Ubisoft.*

---

## What it does

GRPLauncher is the program players use to play *Ghost Recon Phantoms* (a game whose official servers closed in 2016) on a community-run server: it creates or signs in to the player's account on that server, downloads the game files from it and keeps them identical for everybody, keeps itself up to date, sets the screen resolution and optional quality-of-life settings, and starts the game.

It does not modify the game's executable on disk and it is not a cheat, crack, or trainer. The game files are not part of this repository or of the program; they come from the server the player connects to.

- **Downloads:** [GitHub Releases](https://github.com/Aquilabot/GRPLauncher/releases)
- **Repositories:** primary at <https://git.limacashout.pro/aquilabot/GRPLauncher>, mirrored at <https://github.com/Aquilabot/GRPLauncher> where the automated release builds run. Push to the primary only: the Forgejo push mirror carries every commit to GitHub (workflow changes included), and the server's watcher (`grp-watch.py`, `mirror_check`) tells Discord when GitHub stays behind; the GRP repo's `docs/lobby.md` has the details.

---

## Technical documentation & building

Tauri 2 application: the window is plain HTML/JS in `ui/`, and the backend logic is Rust in `src-tauri/src/`. The game's own files stay as published; our `version.dll` next to them patches the game in memory.

### Architecture

- `core.rs`: settings, the account service (`POST /login`, `POST /register` with `recovery=1`, `POST /reset` with an admin code or the recovery key, `POST /password`, `POST /recovery`, `POST /history`; `POST /crash` in `crash.rs`), self-update (`/launcher/version.txt`, `/launcher/GRPLauncher.exe`), the game folder check and download against the vault (`/files/<key>/manifest.txt`; the key comes back from sign-in; from launcher 45 four files come down at a time over kept-alive connections, and a file of 64 MB or more, such as `Yeti.big`, in 32 MB ranges four at a time, written into `<file>.part` with the finished ranges listed in `<file>.part.segs`, so a launcher closed halfway keeps them; a server that ignores `Range` gets the file in one stream), client improvements, resolution (`GraphicSettings.ini`), mouse sensitivity (`KeyMappingsPC.ini`), and starting the game with `/ForceDefaultSandbox=true /Sandbox=<server> /Port=<port> /OnlineAccessKey=<key>` (`127.0.0.1` and the relay's port with the tunnel, below).
- `crash.rs`: the game's crash reports. After a sign-in and 5 s after the game exits, on a thread of its own (it never
  holds up the game, and failures only go to `launcher.log`), it looks for `BloombergReports/Exception_*.breport` in the
  game folder (and `Exception_*.txt` next to the game) younger than 14 days and not listed in `crash-sent.txt` (in the
  settings folder), and sends up to 3, newest first, to `POST /crash` with the session token: the report, its minidump
  (`Exception_*__.dmp.gz` or `.dmp`, left out over 2 MiB after compression), up to 200 lines of `grp-client.log` (or of
  `grp-client.prev.log` when that one was written closer to the report), the launcher's version and the first 8 hex of
  `version.dll`'s sha256, all in URL-safe base64. A report the server stored, or refused for good (`ERR name`, `size`,
  `data`, `empty`), goes into `crash-sent.txt`; anything else (`ERR slow`, network) is tried again on the next pass.
  Off with `crashreports=0` in `settings.txt` or `GRP_NO_CRASH_REPORTS` set. Server side: `QuazalWV/CrashReports2016.cs`.
  A game that closes without a report of its own still gets one (launcher 34): when the exit code is not 0, or when
  `version.dll` said at load that it logs its normal exit ("logs its normal exit") and `grp-client.log` has no "game
  exits normally" line, `play` writes `Exception_GRPExit_<code>_<UTC date>.txt` next to the game (exit code, seconds
  played, and the last 1 MB of the game's newest `Logs/main_*.dlog`) and it goes out on the same pass with the tail of
  `grp-client.log`. On Linux the Windows helper ends with the game's exit code, so `umu-run` passes it on.
  From version 47, the log can start with a module inventory from the same run. Its pending copy stays beside the
  report until delivery or expiry and is only sent for the original account. The launcher tries gzip for reports and
  raw dumps between 2 and 32 MiB. If the report still exceeds the limit, it sends the available context instead.
  When the game exits and a report written during that run carries three or more `Out of video memory` lines, `play` returns an error that says so and what to lower (textures, resolution; Proton or DXVK on Linux), and `launcher.log` notes it.
- `telemetry.rs`: anonymous usage data (launcher 28). `version.dll` (`telemetry.c`) writes each run of the game to
  `grp-telemetry/session-<unix>.json` in the game folder, every 30 s. 5 s after the game exits (and 8 s after a
  sign-in, only for files written before it), on a thread of its own, each one goes to `POST /telemetry` with the
  session token and is deleted: the DLL's JSON with a `launcher` object added (version, the DLL's hash, OS, DXVK,
  windowed, resolution, client improvements). `OK` and the answers for good (`ERR off`, `size`, `data`, `empty`)
  delete it; anything else is tried again on the next pass. Files older than 14 days are deleted unsent. "Datos de
  uso anónimos" (`telemetry` in `settings.txt`, on unless `0`) or `GRP_NO_TELEMETRY`: off, the DLL gets
  `Telemetry=0` in `grp-client.ini` and what is left is deleted. Server side: `QuazalWV/Telemetry2016.cs`.
- `pipe.rs`: the game's launcher protocol on `\\.\pipe\Ghost_Recon_Phantoms`. The game signs in as `<name>.<session token>`.
- `main.rs`: the Tauri commands for the window, and the headless CLI mode used in tests:
  `GRPLauncher.exe --user N --password P [--create] [--invite C] [--gamedir <folder>] [--nosync]`.
- `tools/make-vault.sh`: builds the vault (clean game files without logs, crash reports, or third-party launcher files) and its manifest (`<f|d> <sha256> <size> <path>`, plus `b <block_size> <sha>...` 4 MiB block hashes for `f` files over 64 MiB so the launcher can delta-patch `Yeti.big` via HTTP `Range` into a temp copy verified against the full SHA-256 before atomic swap), and uploads them.
- Server side: `GRPBackendWV` (`QuazalWV/Accounts2016.cs`, `GROBackendWV/Server/AccountServer.cs`); on the host, nginx fronts the account service and serves `/launcher/` and `/files/<key>/`.

**Keep me signed in** ("Mantener la sesión iniciada", since version 24, on by default; `remember` in `settings.txt`): signing in with it sends `remember=1`, and the server adds a remember key (64 hex) to its answer. The launcher keeps it in `session.txt` next to `settings.txt` (name and key, never the password). With a kept session for the nickname typed, Play needs no password: `POST /resume` trades the key for a game session and a new key, so a launcher opened at least once every 30 days stays signed in. "Cerrar sesión" (`POST /logout`) ends it; so does a password change or reset on any computer, and signing in to that account without the option. From the command line: `--remember`, no `--password` for the kept session, `--signout`.

The password never leaves the machine: what is sent is `PBKDF2-HMAC-SHA1(password, "grp2016:" + lowercase name)`, 50 000 rounds, 32 bytes, hex. Since version 4 the connection to the community server is HTTPS (`https://grp.limacashout.pro`, certificates checked against the system store); `accounturl` in `launcher.ini` points it somewhere else, and a server on your own machine is still reached in plain HTTP.

The program's version resource names the publisher and copyright (`bundle` in `tauri.conf.json`) and its manifest (`src-tauri/app.manifest`) asks to run as the user (`asInvoker`). Opened from inside a zip (WinRAR, 7-Zip, and Explorer run it from `%TEMP%`), it asks to extract the zip first and closes.

### Building

- **Windows (cross-compiled from Linux):** `./build.sh` (uses `cargo-xwin`, and builds `GRPLauncher-Setup.exe` when `makensis` or `MAKENSIS` is set); `./build.sh publish` also uploads the artifacts to the server, and every installed launcher replaces itself on its next start. Raise `VERSION` in `src-tauri/src/core.rs` for each release.

  How the launcher updates itself (from version 43): `launcher/version.txt` (`version-linux.txt` on Linux) is `<version> <sha256> <size>`; launchers up to 42 read only the first two fields. The window opens at once and the update runs behind it, with its progress in the status line and Play held until it ends. The download goes to `GRPLauncher.exe.new.part` and stops only after 30 s with no data (six tries); a launcher closed halfway resumes from where it stopped with an HTTP `Range` request on the next start. With the whole file and the right hash, it renames itself to `GRPLauncher.exe.old`, puts the new one in its place, starts it with `--after <pid>` (the new one waits for the old to close) and closes. A game in progress is never cut: the update waits for it to end. If the update fails, the status line gives the link to download the launcher by hand. Only one launcher window runs at a time (`tauri-plugin-single-instance`): opening it again brings the open one to the front. The command-line modes (`--user`, `--session`) still update before doing anything else, in the same resumable way. Launchers up to 42 download the whole file in 120 s before opening their window and start over every time: on a slow connection they never finish, and the player has to download version 43 by hand once.
- **GitHub Releases:** pushing a semver tag (`X.Y.Z`) triggers `.github/workflows/release.yml`: on `windows-latest` it builds `GRPLauncher.exe`, verifies Microsoft's official WebView2 Evergreen Bootstrapper signature, builds `GRPLauncher-Setup.exe` with NSIS (`installer/grplauncher.nsi`) and packages `GRPLauncher.zip`; on `ubuntu-22.04` it builds the Linux launcher (`GRPLauncher-linux` and `GRPLauncher-linux-x86_64.tar.gz` with `launcher.ini` and `LICENSE`); then it publishes the GitHub Release automatically. `./build.sh publish` makes and pushes that tag itself when run from a clean commit whose `Cargo.toml` has the version being published.
- **Windows runtime requirements:** the window needs the WebView2 runtime (part of Windows 11 and most Windows 10). `GRPLauncher-Setup.exe` checks the official WebView2 registry keys and runs Microsoft's Evergreen Bootstrapper automatically if missing; when using the portable `.zip` without WebView2, `GRPLauncher.exe` detects the missing runtime before opening the window and offers to open Microsoft's download (`GRP_WEBVIEW2_CHECK=present|missing` overrides the check for tests). The game needs the 32-bit DirectX 9 runtime of June 2010 (`d3dx9_43.dll`, `xinput1_3.dll`), which Windows 10 and 11 lack. Before starting the game, when either DLL is missing from `SysWOW64` (`System32` on 32-bit Windows), the launcher runs `DXRedist\DXSETUP.exe /silent` from the game folder elevated (one UAC prompt) and waits; a declined prompt or a failed setup stops there with instructions. `GRP_DX_CHECK=<folder>` looks for the DLLs in that folder instead (an empty one forces the install, for tests). Wine prefixes carry their own copies, so under Wine nothing runs. DXSETUP probes for .NET to decide about Managed DirectX, which makes Windows offer .NET Framework 3.5; the game does not need it.
- **Linux:** `cargo build --release` in `src-tauri/` gives a native launcher (needs `webkit2gtk-4.1`). It uses the `umu-run` on `PATH`; without one, from launcher 45 it downloads umu-launcher's zipapp release (version and sha256 pinned in `core.rs`) from GitHub into `~/.local/share/GRPLauncher/umu/` once, which needs `python3` and `tar`. On its first run umu-run itself downloads UMU-Proton and the Steam Runtime, which takes a few minutes. It signs in and prepares the game folder itself, then runs the game inside Wine through `umu-run`, with the Windows build (fetched from the server) as the helper that answers the game's pipe (`--session`). `launcher.ini` takes two more keys there: `prefix` (Wine prefix) and `proton` (`PROTONPATH`). Settings and log go to `~/.config/GRPLauncher`, the game to `~/.local/share/GRPLauncher`.
- **The Windows build inside plain Wine** (no Proton): when `ntdll` exports `wine_get_version`, the launcher writes `HKCU\Software\Wine\AppDefaults\GhostReconPhantoms.exe\DllOverrides` before starting the game: `version` = `native,builtin`, and `d3d9` the same when DXVK's `d3d9.dll` is in the folder (removed otherwise). Without it a prefix that prefers Wine's own DLLs loads Wine's `version.dll` and `d3d9.dll` over ours, and the game runs on WineD3D without our client. `WINEDLLOVERRIDES` set on the game process does not work: Wine reads it only from the environment `wine` itself started with (tested on 11.23). From launcher 46 it also takes Microsoft's shader compiler, as the game does on Windows: it extracts `d3dcompiler_43.dll` and `d3dx9_43.dll` from the vault's `DXRedist\Jun2010_D3DCompiler_43_x86.cab` and `DXRedist\Jun2010_d3dx9_43_x86.cab` into the game folder (each checked against its sha256, through a `.part` file, again only when the one there differs) and sets both to `native,builtin`. Wine's own compiler cannot build some of the shader variants the game asks for when its cache (`YetiShadersPC2.sat`/`.sdf`) lacks them, and draws them red; Microsoft's builds them in about 0.1 s each. When a cab is missing or a hash is wrong the log says so (`shader compiler not placed`), both values are removed, and the game runs with Wine's compiler as before. This runs in the Windows build, so it covers the Linux launcher too (its helper).

### Encrypted UDP tunnel (issue #34, on by default since launcher 39)

`tunnel/` is a crate of its own (standard library only): a client relay that the launcher runs while the game plays, a server relay for the VPS (`grp-tunnel-server`), and `grp-tunnel-client`, the client relay without the launcher (tests, trying it by hand). With "Encrypted tunnel" ("Túnel cifrado") on in Settings, the default since launcher 39 (kept in `settings.txt` as `tunnelon`; the older `tunnel` key, which every earlier launcher saved as `0`, is no longer read, so every player starts with it on; `tunnel=0` in `launcher.ini` makes off the default), the launcher makes a session with the server relay (`server`, UDP `tunnelport`, 21035 by default) before starting the game and tells the game its servers are at `127.0.0.1`. The relay listens there on the ports in `tunnelports` (`21030-21034`) and carries each datagram to the server relay, which hands it to the lobby or the match server from an address of the player's own (`127.N.0.1`). If the server relay does not answer within 5 s, or refuses, the game goes straight to the server as without the option (the log says which). Dropping the relay when the game exits says goodbye, so the server relay frees the player's address. On Linux the Windows helper inside Wine runs the relay (the launcher tells it with `GRP_TUNNEL=1`; it reads the port, ports and key from the same `launcher.ini`).

Step 1 carries the game's datagrams in clear; the frame (`tunnel/src/frame.rs`, 14-byte header, 16 bytes added per datagram), the cipher and handshake seam (`tunnel/src/suite.rs`) and the replay window are those of step 2 (Noise, ChaCha20-Poly1305: 32 bytes per datagram, the game's largest is 981). Tests: `cargo test` in `tunnel/` (frames, replay window, many players through both relays on the loopback, restarts, timeouts, injection, duplicates). The server side, what the lobby needs and the size budget: `docs/protocolo.md` in the GRP repository ("Túnel del launcher").

### Client improvements

The replay viewer is always available when you watch a replay. **Settings > Killcam** controls only what you see after a death in a live match. You can also change this account preference in chat with `/killcam on` or `/killcam off`.

The launcher installs `version.dll` in the game folder for replays, Killcam, in-game voice, match history, weapon stats, and connection fixes. See `client/grp-client-dll/` in the GRP repository for the source and patch list. On Linux, `WINEDLLOVERRIDES=version=n,b` gives the game's copy priority over Wine's. For diagnostics, set `GRP_NO_CLIENT_MODS` to disable client improvements. The launcher deletes `version.dll`, `grp-client.ini`, and `grp-weapon-stats.txt` and reverts `ui-profile.txt`.

The launcher writes the `[Client]` section of `grp-client.ini` next to the DLL with CRLF line endings. It sets `MaxFps` (empty for the monitor's refresh rate), `UnlockResolutions=1`, FOV, mouse options, and `Telemetry`. It saves the FPS limit and mouse side button assignments in `settings.txt` as `maxfps`, `sidebutton1`, and `sidebutton2`. Each button maps to a key name the DLL recognizes or stays empty. The launcher preserves other INI lines, including `Viewer*` settings and any old `ReplayUi=0` entry. The DLL ignores `ReplayUi`.

The DLL is not in the vault's manifest (that list is mirrored on every start). It sits in `/files/<key>/client/` (on the VPS `/srv/grp/vault/client/`): `version.txt` holds `<sha256> <size>` of `version.dll`. On each start, the launcher compares that hash with the file in the game folder and, when they differ, downloads to `version.dll.part` and moves it into place only when size and hash match. A failed check is logged and the game starts with the DLL it had, or none. Publishing a new DLL is uploading `version.dll`, then `version.txt`.

### Vulkan (DXVK)

"Class buttons" ("Botones de clase") in Settings, on by default: the deployment screen with ASSAULT, RECON and SUPPORT buttons (how it is made: `client/grp-ui/` in the GRP repository). It is one file of `Yeti.big`, edited and written in place over the original with the same length; the launcher does that itself after the game files are checked, so there is no new `Yeti.big` to download. The vault publishes it in `/files/<key>/client/ui/` (on the VPS `/srv/grp/vault/client/ui/`), out of the manifest:
- `ui.txt`: one line per patch, `<path> <offset> <length> <size of the file> <sha256 of the original bytes> <sha256 of the new bytes>`;
- `<sha256>.bin`: the bytes with that hash, both the new and the original ones (92 688 bytes each).

On each start with a vault key: when the bytes at that place are the original ones the launcher writes the new ones (on), when they are the new ones it writes the original ones back (off), and anything else (another game build, a damaged file, another size) is left alone and logged (`class buttons: Yeti.big left alone: ...`). A failed fetch of `client/ui/` is logged and the game starts as it is. The check of the game files counts a `Yeti.big` that differs only by our UI patches (`ui.txt` and `ui-profile.txt`) as the vault's (it hashes it with the original bytes in their place), so it is never downloaded again for them; after writing, the launcher updates `.grp-files` with the file's new time, so the next start does not hash it again. Kept in `settings.txt` as `classbuttons` (`0` = off). Unless `GRP_NO_CLIENT_MODS` is set, the launcher also applies `client/ui/ui-profile.txt` (`ProfilePage` MATCH HISTORY tab) and passes `GRP_HISTORY_URL` / `GRP_HISTORY_USER` / `GRP_HISTORY_TOKEN` to the game process in its environment (never written to disk). Publishing a new edit is uploading the `.bin` files, then the `.txt` listing. Our `version.dll` (`ClassButtons=1`, `MatchHistory=1` by default) opens the deployment screen again once the class is in, and bridges `ProfilePage` event 90 to `POST /history`.

Weapon numbers of the customize screen: the vault publishes `client/weapon-stats.txt` (on the VPS `/srv/grp/vault/client/`), a signed list like the others, with the match server's numbers for every weapon (range, damage, the targets of the shots-to-kill table). The launcher writes it next to the DLL as `grp-weapon-stats.txt` when it differs (through a `.part` file), and deletes it with the DLL when `GRP_NO_CLIENT_MODS` is set. Our `version.dll` (`WeaponStats=1`) reads it at start; without it the screen is the game's. A failed fetch is logged (`weapon stats file not updated: ...`) and the file stays as it was. It changes with every balance change; the DLL does not (GRP repository: `client/grp-client-dll/weapon-stats.c`, `research/tools/deploy/publish-weapon-stats.sh`).

`--prepare-only` with `--user`/`--password` signs in and does everything but start the game (tests: `research/tools/wku-launcher-test.sh` in the GRP repository).

"Vulkan (DXVK)" in Settings, on by default on Windows: DXVK's 32-bit `d3d9.dll` (the official release the vault carries; its tag is in the vault's `client/d3d9-version.txt`) in the game folder next to our `version.dll`, so the game draws through Vulkan, with DXVK's license beside it (`DXVK-LICENSE.txt`, from `third-party/`). Kept in `settings.txt` as `dxvk` (`0` = off). Switched off, or on a machine where DXVK cannot run, the launcher deletes both and the game uses DirectX 9.

- **Vulkan check, before each start:** the 32-bit Vulkan loader (`SysWOW64\vulkan-1.dll`) must exist, and `GRPLauncher.exe --vulkan-check`, run as a child process so a broken driver or layer cannot take the launcher down (killed after 20 s), must find a device DXVK would take: Vulkan 1.3, not a software renderer, with the extensions DXVK requires (unchanged from 3.1.1 through 3.2.1) (`VK_KHR_swapchain`, `VK_EXT_robustness2`, `VK_KHR_maintenance5`, `VK_KHR_maintenance6`, `VK_KHR_load_store_op_none`, `VK_EXT_depth_clip_enable`). It prints `ok <device>` or `no <why>`; the launcher logs either. `GRP_VULKAN_CHECK=pass|fail` skips it (tests).
- **After each game with DXVK:** DXVK writes `GhostReconPhantoms_d3d9.log` in the game folder (cleared before each start). Without its `"Presenter: Actual swapchain properties"` line, DXVK never showed a frame: the launcher deletes the DLL, saves `dxvk=0`, logs the first `err:` line, and tells the player to press JUGAR again (DirectX 9 then).
- The DLL is published like ours: `client/d3d9.dll` and `client/d3d9.txt` (`<sha256> <size>`) in the vault, fetched whole and checked; `make-vault.sh` keeps the DXVK files out of the manifest.
- **Linux:** nothing is placed. Proton already puts its DXVK in the prefix; the option shows as on and cannot be changed, and after each game the log says which `d3d9.dll` the prefix had (`DXVK (Vulkan)` or `WineD3D`, which means `PROTON_USE_WINED3D` or a broken prefix).

### Release notes

The home view shows what changed on the server, in the launcher, and in the game ("Novedades" / "What changed"), under the terrain. They come from `<base>/launcher/notes.json` (on the community server `https://grp.limacashout.pro/launcher/notes.json`, on the VPS `/srv/grp/launcher/notes.json`). `/launcher/` is public, like `version.txt`, so the notes show before signing in. One JSON list, newest first:

```json
[
  { "id": 2, "date": "2026-11-19", "tag": "servidor", "title": "Partidas más estables",
    "items": ["Ya no se cae la partida cuando un jugador sale.", "Reaparición de 10 s."] },
  { "id": 1, "date": "2026-11-18", "tag": "launcher", "title": "Conexión cifrada", "items": ["..."] }
]
```

- `id`: a whole number that grows with each note; the launcher shows the highest first.
- `tag`: `servidor`, `launcher`, or `juego` (anything else: no tag shown). `date`: `YYYY-MM-DD` (anything else: none shown).
- Limits (`src-tauri/src/notes.rs`): file up to 64 KB, the 50 highest ids, title up to 120 characters, up to 12 items of up to 400. A longer text is cut; an entry without a numeric `id` or a `title` is skipped; a file that is missing, too big, or not a list shows no panel, and the window looks as it did before. Everything is shown as text.
- The highest id the player has seen is `notesseen` in `settings.txt`. Newer entries get a mark and the heading a count; scrolling or clicking the list, or pressing Play, counts as seen (the marks stay until the window closes). A player who has never seen the list gets nothing marked.

To add one: `research/tools/deploy/notes-add.sh <tag> "<title>" "<item>" ...` in the GRP repository prints the new file (next id, today's date); with `--publish` it uploads it.

### Signed lists

From version 25 the launcher believes a list from the server only with the publisher's signature next to it (`<list>.sig`, ed25519, 128 hex digits). The lists: `launcher/version.txt` and `launcher/version-linux.txt` (which launcher to become), `manifest.txt` (the game's files), `client/version.txt` and `client/d3d9.txt` (the DLLs put in the game folder), `client/weapon-stats.txt` (the customize screen's weapon numbers), `client/ui/ui.txt` and `client/ui/ui-profile.txt` (the patches of `Yeti.big`). A hash published by the same server as the file only shows the download arrived whole; with the signature, somebody who gets into the server can hold an update back but cannot hand out a program of their own.

- The signature covers the list's name and its bytes (`<name>\n<bytes>`), so a list is good only in its own place.
- `tools/sign.sh <name> <file>` writes `<file>.sig` with the key in `~/.config/grp/sign-key.pem` (or `GRP_SIGN_KEY`). `build.sh`, `tools/make-vault.sh` and the publishing scripts of the GRP repository call it. The key lives on the machine that publishes and never on the game server; without it no launcher can be updated, so keep a copy somewhere safe.
- The public half is `HOME_SIGN_KEY` in `core.rs` and applies to the community server. For another server, `signkey=<64 hex>` in `launcher.ini` (from `tools/sign.sh --public`); a server without one has its lists taken as they come.
- A list without a good signature is refused: no self-update, no game files, no DLL or patch change; the game starts with what is already there when that is possible. Launchers up to 24 do not look at the signatures.


`legacy/` holds the first launcher (WinForms, .NET), kept for reference.

---

## Code signing policy

Planned (application pending): free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

- Only the launcher built from this repository is signed. The signed files are produced by the automated build in `.github/workflows/release.yml`, which runs for a version tag or when a maintainer starts it, never for a pull request; each release signing is approved by hand.
- Team roles: **author, reviewer and approver**: [aquilabot](https://github.com/Aquilabot) ([on the project's own server](https://git.limacashout.pro/aquilabot)), the project's only maintainer. Everybody else contributes through pull requests, which the maintainer reviews before merging ([CONTRIBUTING.md](CONTRIBUTING.md)).
- Privacy: see the [privacy policy](PRIVACY.md). This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

---

## License

[Mozilla Public License 2.0](LICENSE). The files you change stay under the MPL and their source must be available to whoever receives your build; you may combine them with code under other terms.
