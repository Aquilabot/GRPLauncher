#!/usr/bin/env bash
# Builds the launcher for Windows and Linux, the portable zip, and (when makensis is available) the NSIS installer.
# Needs: rustup target x86_64-pc-windows-msvc, cargo-xwin (cargo install cargo-xwin), clang, lld, llvm-rc.
# Optional for GRPLauncher-Setup.exe: makensis (native, MAKENSIS="wine /path/to/makensis.exe", or with wine alone NSIS 3.10 is fetched into the cache).
#   ./build.sh            build Windows (dist/GRPLauncher.exe, dist/GRPLauncher.zip, dist/version.txt, setup) and Linux (dist/GRPLauncher-linux, dist/version-linux.txt, dist/linux/GRPLauncher)
# Needs the publisher's signing key (tools/sign.sh) to write the version lists.
#   ./build.sh publish    the same, then upload the artifacts to the server (players' launchers replace themselves on next start)
#                         and, from a clean commit, tag it X.Y.Z and push the tag (and master to GitHub, which the Forgejo mirror
#                         leaves behind after a workflow change), which makes the GitHub release (Windows + Linux)
set -euo pipefail
cd "$(dirname "$0")"
if [ -f ../research/tools/comments.py ]; then python3 ../research/tools/comments.py check . > /dev/null || { python3 ../research/tools/comments.py check .; exit 1; }; fi
( cd src-tauri && cargo xwin build --release --target x86_64-pc-windows-msvc )
( cd src-tauri && cargo build --release )
mkdir -p dist dist/linux
cp src-tauri/target/x86_64-pc-windows-msvc/release/GRPLauncher.exe launcher.ini LEEME.txt LICENSE dist/
cp src-tauri/target/release/GRPLauncher dist/GRPLauncher-linux
cp src-tauri/target/release/GRPLauncher dist/linux/GRPLauncher
if [ ! -f dist/linux/launcher.ini ]; then
  cp launcher.ini dist/linux/launcher.ini
fi
version="$(grep -oP 'pub const VERSION: u32 = \K[0-9]+' src-tauri/src/core.rs)"
semver="$(grep -oP '^version = "\K[^"]+' src-tauri/Cargo.toml)"
printf '%s %s %s\n' "$version" "$(sha256sum dist/GRPLauncher.exe | cut -d' ' -f1)" "$(stat -c %s dist/GRPLauncher.exe)" > dist/version.txt
printf '%s %s %s\n' "$version" "$(sha256sum dist/GRPLauncher-linux | cut -d' ' -f1)" "$(stat -c %s dist/GRPLauncher-linux)" > dist/version-linux.txt
tools/sign.sh launcher/version.txt dist/version.txt
tools/sign.sh launcher/version-linux.txt dist/version-linux.txt
( cd dist && rm -f GRPLauncher.zip && zip -q GRPLauncher.zip GRPLauncher.exe launcher.ini LEEME.txt LICENSE )

MAKENSIS_CMD="${MAKENSIS:-$(command -v makensis || true)}"
if [ -z "$MAKENSIS_CMD" ] && command -v wine >/dev/null; then
  nsis_dir="${XDG_CACHE_HOME:-$HOME/.cache}/grplauncher/nsis"
  if [ ! -f "$nsis_dir/nsis-3.10/makensis.exe" ]; then
    mkdir -p "$nsis_dir"
    curl -fsSL "https://sourceforge.net/projects/nsis/files/NSIS%203/3.10/nsis-3.10.zip/download" -o "$nsis_dir/nsis.zip.tmp"
    echo "fcdce3229717a2a148e7cda0ab5bdb667f39d8fb33ede1da8dabc336bd5ad110  $nsis_dir/nsis.zip.tmp" | sha256sum -c --quiet
    (cd "$nsis_dir" && unzip -q -o nsis.zip.tmp && rm -f nsis.zip.tmp)
  fi
  MAKENSIS_CMD="env WINEDEBUG=-all WINEPREFIX=$nsis_dir/pfx wine $nsis_dir/nsis-3.10/makensis.exe"
fi
if [ -n "$MAKENSIS_CMD" ]; then
  wv2_cache="${XDG_CACHE_HOME:-$HOME/.cache}/grplauncher/MicrosoftEdgeWebview2Setup.exe"
  if [ ! -s "$wv2_cache" ]; then
    mkdir -p "$(dirname "$wv2_cache")"
    curl -fsSL "https://go.microsoft.com/fwlink/p/?LinkId=2124703" -o "$wv2_cache.tmp"
    mv "$wv2_cache.tmp" "$wv2_cache"
  fi
  cp "$wv2_cache" dist/MicrosoftEdgeWebview2Setup.exe
  # shellcheck disable=SC2086
  $MAKENSIS_CMD \
    -NOCD \
    -INPUTCHARSET UTF8 \
    -DAPP_VERSION="$semver" \
    -DDIST_DIR=dist \
    -DICON_FILE=src-tauri/icons/icon.ico \
    -DWEBVIEW2_BOOTSTRAPPER=MicrosoftEdgeWebview2Setup.exe \
    -DOUT_FILE=dist/GRPLauncher-Setup.exe \
    installer/grplauncher.nsi
  rm -f dist/MicrosoftEdgeWebview2Setup.exe
else
  echo "note: makensis not found; skipped GRPLauncher-Setup.exe (set MAKENSIS or build via release.yml)"
fi

ls -la dist
if [ "${1:-}" = publish ]; then
  files=(dist/GRPLauncher.exe dist/GRPLauncher.zip dist/GRPLauncher-linux)
  if [ -f dist/GRPLauncher-Setup.exe ]; then
    files+=(dist/GRPLauncher-Setup.exe)
  fi
  rsync -a "${files[@]}" "${GRP_HOST:-grp-server}:grp/launcher/"
  rsync -a dist/version.txt dist/version.txt.sig dist/version-linux.txt dist/version-linux.txt.sig "${GRP_HOST:-grp-server}:grp/launcher/"
  echo "published launcher $version (Windows + Linux)"
  if git rev-parse -q --verify "refs/tags/$semver" > /dev/null; then
    echo "tag $semver already exists; GitHub release left as it is"
  elif ! git diff --quiet HEAD -- || [ "$(git show HEAD:src-tauri/Cargo.toml | grep -oP '^version = "\K[^"]+')" != "$semver" ]; then
    echo "note: not tagged: commit the release first, then: git tag -a $semver -m 'Launcher $version ($semver)' && git push origin $semver"
  else
    git tag -a "$semver" -m "Launcher $version ($semver)"
    git push origin "refs/tags/$semver"
    if git remote get-url github > /dev/null 2>&1; then
      git push github HEAD:refs/heads/master "refs/tags/$semver"
    fi
    echo "tagged $semver: the GitHub release workflow builds and publishes it"
  fi
fi
