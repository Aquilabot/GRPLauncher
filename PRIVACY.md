# Privacy policy

GRPLauncher talks only to the game server written in `launcher.ini` next to the program (the key `server`), and
only when you use it:

- **Signing in or creating an account** (`POST /login`, `POST /register`): it sends the nickname you typed, a value
  derived from your password (PBKDF2-HMAC-SHA1 of the password with the nickname, 50 000 rounds; the password
  itself is never sent or stored), the launcher's version number and, only when an invitation code is entered, that
  code. The server answers with a session token valid for 12 hours, which the launcher hands to the game.
- **Keeping itself and the game up to date**: it downloads `version.txt` and, when there is a newer launcher, the
  new program; it downloads the list of game files and the files that are missing or different, and
  the hash of the improvements file (`version.dll`) and the file when it changed.
  Those requests carry nothing but the file names and the access key the server returned at sign-in.
- **Showing the server's news** (since version 5): when the window opens and when the game closes it downloads
  `notes.json`, a public list of changes. The request carries nothing about you.

- **Crash reports** (since version 27): when the game has crashed, its own crash reporter leaves a report in the
  game folder (`BloombergReports/Exception_*`, sometimes with a minidump: a snapshot of the game's memory at the
  crash). After you sign in and after the game closes, the launcher sends each new report once to the server
  (`POST /crash`) with your session token, its minidump when there is one (up to 2 MiB after compression), up to 200 lines of
  `grp-client.log` (what the client improvements did) and the first 8 characters of the hash of `version.dll`, so the
  server's operators can find out why it closed. From version 47, the crash log can include the modules seen in that
  run of the game, their file names, sizes, hashes, load addresses, version and build identifiers, symbol file names
  and embedded signer names. This inventory omits local paths. It is discarded on a normal exit. If the game leaves
  no report, the launcher can send the exit code, elapsed time and up to 1 MiB of the game log instead.
  Reports older than 14 days are not sent. `crash-sent.txt` next to
  `settings.txt` lists the ones that went; `crashreports=0` in `settings.txt` turns this off.

- **Anonymous usage data** (since version 28; on by default, *Anonymous usage data* in the settings turns it off):
  `version.dll` measures each run of the game and writes it to
  `grp-telemetry/session-<time>.json` in the game folder: the time between frames (a histogram, the long ones and
  the longest), for the keys the game is played with how often each was pressed, released and repeated while held
  (counts only: not which keys were typed in the chat, in what order or when), and the system: Windows or Wine and its
  host's version, processor count, memory, the graphics card's name, the screen's size and refresh rate, and the
  client improvements' settings. After the game closes the launcher sends each file once (`POST /telemetry`) with
  its version, the first 8 characters of the hash of `version.dll`, the operating system and the DXVK, window and
  resolution settings, then deletes it. The server checks your session token and keeps the report without your
  nickname, account number or IP address, under a name made from your account number with a key only the server
  has, so the reports of one player can be put together but not told whose they are. Turned off, the DLL writes
  nothing and what was left is deleted unsent (`telemetry=0` in `settings.txt` or the variable `GRP_NO_TELEMETRY`).
  The game server also keeps a summary of each match the same way: the ping, jitter and loss of each player, when
  they joined, how long until they deployed, and how they left.

- **Anti-cheat**: to play, the launcher sends anti-cheat data tied to your account: a machine fingerprint (salted
  hashes of the OS machine id, the board's UUID and serials, the disk serial, physical MACs, NVIDIA GPU UUIDs and an
  install id), the modules loaded in the game (for modules from outside the game and Windows: their folder with your
  user name removed, and who signed them), the game's executable memory and threads that belong to no module, and
  integrity checks (with the GPU vendor). When a module says it is signed by a publisher the server trusts (Microsoft,
  Valve, an antivirus or overlay vendor), the server may ask the launcher for that file, or the Windows catalog that
  signs it, to check the signature itself. It asks only for files signed by such a publisher, never for your own
  files, deletes a file once it is checked, and keeps one that fails the check for 90 days.
- No third-party code in the game process; common overlays are fine.

As with any connection, the server sees your IP address; it keeps it in its access log.

What the launcher keeps on your computer: the nickname (never the password), the folder and the resolution you
chose (client improvements and frame cap included), the number of the last news entry you saw, a log of its own actions, and the game files. On Windows they are next to the program; on Linux in
`~/.config/GRPLauncher` and `~/.local/share/GRPLauncher`.

It has no analytics or advertising and contacts no other system. This program
will not transfer any information to other networked systems unless specifically requested by the user or the
person installing or operating it.

The connection to the community server is encrypted (HTTPS) since version 4 of the launcher. The game itself
talks to the game server over its own protocol (UDP), as the original game did.

Changes it makes to your system:
- **Portable zip (`GRPLauncher.zip`):** none outside its own folder, `%APPDATA%\GRPLauncher`, and the game folder you choose. To remove it, delete those folders; nothing is written to the registry.
- **Windows installer (`GRPLauncher-Setup.exe`):** installs per-user into `%LOCALAPPDATA%\GRPLauncher`, creates Start Menu and optional Desktop shortcuts, and writes a standard per-user Add/Remove Programs entry under `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\GRPLauncher`. If Microsoft Edge WebView2 Runtime is missing, the installer runs Microsoft's official Evergreen WebView2 Bootstrapper to install it. Uninstalling removes the launcher, its shortcuts, and that registry entry while keeping your game folder and settings intact.
