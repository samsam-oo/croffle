#!/bin/bash
# Installs croffle and Cua Driver on a Mac, for AI screen control, from
# a checkout of the croffle repository:
#
#   bash node/install-macos.sh
#
# The ready-to-run package of image/package-macos.sh needs no installer; that
# script sources this one for the release pins and the checks below.
#
# 1. Cua Driver: keeps /Applications/CuaDriver.app when it is already Cua
#    Driver VERSION (below) or later signed by Cua AI (Developer ID, team
#    YCK386LBJ7). Otherwise, when nothing is there, it installs the official
#    universal release, downloaded once from the pinned GitHub release URL.
#    The archive must match the pinned SHA-256 and the app the signing
#    requirement below. An unrelated or older app is never replaced, moved, or
#    deleted. With an app it installs, the release's LICENSE and
#    THIRD_PARTY_NOTICES.md go to
#    ~/Library/Application Support/croffle/cua-driver-rs-VERSION/.
# 2. croffle: `cargo install --locked --force` of the crate next to this
#    script, built for macOS 14 in a fresh temporary target directory.
#
# It never uses sudo, pairs nothing, starts or runs no Cua Driver code,
# changes no macOS permission or Gatekeeper setting, and edits no shell
# profile. Exit status: 0 installed, 1 failed (with what to do next),
# 2 usage.
#
if [ -z "${BASH_VERSION:-}" ]; then
  echo "error: run this installer with bash: bash install-macos.sh" >&2
  exit 2
fi

# The reviewed Cua Driver release, also the one image/package-macos.sh ships.
VERSION=0.78.0
SHA256=546c5d851bb98229ad40180dc990d00951d51564fa1e5c45d88b89d1216a8248

TEAM=YCK386LBJ7
IDENTIFIER=com.trycua.driver
EXECUTABLE=cua-driver
APP=/Applications/CuaDriver.app
# Cua AI's Developer ID designated requirement (the one the release carries).
REQUIREMENT="anchor apple generic and identifier \"$IDENTIFIER\" and certificate 1[field.1.2.840.113635.100.6.2.6] and certificate leaf[field.1.2.840.113635.100.6.1.13] and certificate leaf[subject.OU] = \"$TEAM\""
TOP="cua-driver-rs-$VERSION-darwin-universal"
ASSET="$TOP.tar.gz"
URL="https://github.com/trycua/cua/releases/download/cua-driver-rs-v$VERSION/$ASSET"
NOTICES="LICENSE THIRD_PARTY_NOTICES.md"
MIN_MACOS=14.0
LSREGISTER=/System/Library/Frameworks/CoreServices.framework/Versions/A/Frameworks/LaunchServices.framework/Versions/A/Support/lsregister
# System tools by absolute path, so a PATH entry (GNU tar, another curl)
# cannot change what runs.
TAR=/usr/bin/tar
SHASUM=/usr/bin/shasum
PERL=/usr/bin/perl
CURL=/usr/bin/curl
CODESIGN=/usr/bin/codesign
PLISTBUDDY=/usr/libexec/PlistBuddy

WORK=
STAGE=

say() { printf '%s\n' "$@"; }

# Prints the first argument as the error and the rest as indented lines.
die() {
  printf 'error: %s\n' "$1" >&2
  shift
  if [ "$#" -gt 0 ]; then printf '  %s\n' "$@" >&2; fi
  exit 1
}

cleanup() {
  # Both are mktemp directories this run created; nothing else is removed.
  if [ -n "$STAGE" ]; then rm -rf -- "$STAGE"; fi
  if [ -n "$WORK" ]; then rm -rf -- "$WORK"; fi
}

# True when $1 is a plain dotted version: 1 to 4 numbers of 1 to 9 digits.
version_ok() {
  local re='^[0-9]{1,9}(\.[0-9]{1,9}){0,3}$'
  [[ $1 =~ $re ]]
}

# True when version $1 >= version $2, comparing each number as a number
# (0.100.0 > 0.78.0; missing parts count as 0). False for anything else.
version_ge() {
  local a=$1 b=$2 x y
  version_ok "$a" && version_ok "$b" || return 1
  while [ -n "$a" ] || [ -n "$b" ]; do
    x=${a%%.*}
    y=${b%%.*}
    case $a in *.*) a=${a#*.} ;; *) a= ;; esac
    case $b in *.*) b=${b#*.} ;; *) b= ;; esac
    x=$((10#${x:-0}))
    y=$((10#${y:-0}))
    if [ "$x" -gt "$y" ]; then return 0; fi
    if [ "$x" -lt "$y" ]; then return 1; fi
  done
  return 0
}

# Prints the SHA-256 of file $1 in lowercase hex.
sha256_of() {
  local out
  out=$("$SHASUM" -a 256 "$1") || return 1
  printf '%s\n' "${out%% *}"
}

# Checks the listing of the (already pinned) archive $1 before anything is
# extracted: only regular files and directories under $TOP/ (no symbolic or
# hard links), no absolute, `.` or `..` paths, no duplicates, nothing but
# [A-Za-z0-9._+-/] in names, and the members this installer uses present as
# regular files.
archive_ok() {
  local archive=$1 names verbose name line kind found=0
  local safe='^[A-Za-z0-9._+/-]+$'
  names=$WORK/names
  verbose=$WORK/verbose
  "$TAR" -tzf "$archive" >"$names" 2>/dev/null || return 1
  "$TAR" -tvzf "$archive" >"$verbose" 2>/dev/null || return 1
  [ -s "$names" ] || return 1
  [ "$(wc -l <"$names")" -eq "$(wc -l <"$verbose")" ] || return 1
  [ -z "$(sort -- "$names" | uniq -d)" ] || return 1
  while IFS= read -r name <&3 && IFS= read -r line <&4; do
    [[ $name =~ $safe ]] || return 1
    case $name in
      "$TOP/" | "$TOP/"?*) ;;
      *) return 1 ;;
    esac
    case "/${name%/}/" in
      */../* | */./* | *//*) return 1 ;;
    esac
    # Names hold no spaces, so these only match link entries (bsdtar lists a
    # hard link as a file followed by "link to").
    case $line in
      *" link to "* | *" -> "*) return 1 ;;
    esac
    kind=${line:0:1}
    case $kind in
      -) ;;
      d) case $name in */) ;; *) return 1 ;; esac ;;
      *) return 1 ;;
    esac
    case $name in
      "$TOP/CuaDriver.app/Contents/Info.plist" | \
        "$TOP/CuaDriver.app/Contents/MacOS/$EXECUTABLE" | \
        "$TOP/LICENSE" | "$TOP/THIRD_PARTY_NOTICES.md")
        [ "$kind" = - ] || return 1
        found=$((found + 1))
        ;;
    esac
  done 3<"$names" 4<"$verbose"
  [ "$found" -eq 4 ]
}

# Extracts only CuaDriver.app and the two notice files of archive $1 into
# directory $2, then checks that what landed is only files and directories.
extract_selected() {
  local archive=$1 into=$2 f
  "$TAR" -xzf "$archive" -C "$into" \
    "$TOP/CuaDriver.app" "$TOP/LICENSE" "$TOP/THIRD_PARTY_NOTICES.md" || return 1
  [ -z "$(find "$into" ! -type f ! -type d -print)" ] || return 1
  for f in $NOTICES; do
    [ -f "$into/$TOP/$f" ] || return 1
  done
}

# rename(2) $1 to $2: atomic, and it fails instead of replacing a non-empty
# directory or a file of another kind (mv would move into a directory).
rename_path() {
  "$PERL" -e 'rename($ARGV[0], $ARGV[1]) or die "$!\n"' "$1" "$2"
}

plist_value() {
  "$PLISTBUDDY" -c "Print :$2" "$1/Contents/Info.plist" 2>/dev/null
}

# Checks that $1 is Cua Driver signed by Cua AI. On success sets
# APP_VERSION; on failure sets PROBLEM to why not.
inspect_app() {
  local app=$1 exe id name
  APP_VERSION=
  PROBLEM=
  if [ -L "$app" ]; then PROBLEM="is a symbolic link"; return 1; fi
  if [ ! -d "$app" ]; then PROBLEM="is not an app bundle"; return 1; fi
  for name in Contents Contents/MacOS Contents/Info.plist; do
    if [ -L "$app/$name" ]; then PROBLEM="has a symbolic link at $name"; return 1; fi
  done
  if ! "$CODESIGN" --verify --deep --strict -R "=$REQUIREMENT" "$app" >/dev/null 2>&1; then
    PROBLEM="is not signed by Cua AI (team $TEAM) as $IDENTIFIER, or was modified after signing"
    return 1
  fi
  id=$(plist_value "$app" CFBundleIdentifier) || id=
  if [ "$id" != "$IDENTIFIER" ]; then PROBLEM="has bundle identifier '$id'"; return 1; fi
  name=$(plist_value "$app" CFBundleExecutable) || name=
  if [ "$name" != "$EXECUTABLE" ]; then PROBLEM="has main executable '$name'"; return 1; fi
  exe=$app/Contents/MacOS/$EXECUTABLE
  if [ -L "$exe" ] || [ ! -f "$exe" ] || [ ! -x "$exe" ]; then
    PROBLEM="has no executable file Contents/MacOS/$EXECUTABLE"
    return 1
  fi
  APP_VERSION=$(plist_value "$app" CFBundleShortVersionString) || APP_VERSION=
  if ! version_ok "$APP_VERSION"; then
    PROBLEM="has version '$APP_VERSION', which this installer cannot compare"
    APP_VERSION=
    return 1
  fi
}

refuse_existing() {
  if [ -n "$APP_VERSION" ]; then
    die "$APP is Cua Driver $APP_VERSION, older than $VERSION. This installer never replaces an installed app." \
      "Quit Cua Driver if it is running, move $APP to the Trash yourself, and run this installer again."
  fi
  die "$APP is not the Cua Driver this installer expects: it $PROBLEM. This installer never replaces or deletes it." \
    "If you do not need it, move it out of /Applications yourself and run this installer again."
}

# Decides what to do with /Applications/CuaDriver.app: sets PLAN to "keep"
# (with APP_VERSION) or "install", or exits with what the user must do.
driver_plan() {
  if [ ! -e "$APP" ] && [ ! -L "$APP" ]; then
    PLAN=install
    return
  fi
  if inspect_app "$APP" && version_ge "$APP_VERSION" "$VERSION"; then
    PLAN=keep
    return
  fi
  refuse_existing
}

# Copies the official release notices from $1 to the user's support
# directory, replacing only croffle's own earlier copies of them.
install_notices() {
  local from=$1 parent dir f tmp
  parent="$HOME/Library/Application Support/croffle"
  dir="$parent/cua-driver-rs-$VERSION"
  mkdir -p -- "$parent" || die "could not create $parent"
  if [ -L "$dir" ] || { [ -e "$dir" ] && [ ! -d "$dir" ]; }; then
    die "$dir is not a directory; move it away and run this installer again"
  fi
  if [ ! -d "$dir" ]; then mkdir -- "$dir" || die "could not create $dir"; fi
  for f in $NOTICES; do
    if [ -f "$dir/$f" ] && [ ! -L "$dir/$f" ] && cmp -s -- "$from/$f" "$dir/$f"; then
      continue
    fi
    tmp=$(mktemp "$dir/.$f.XXXXXX") || die "could not write in $dir"
    if ! cp -- "$from/$f" "$tmp" || ! chmod 644 "$tmp" || ! rename_path "$tmp" "$dir/$f"; then
      rm -f -- "$tmp"
      die "could not install $dir/$f"
    fi
  done
  NOTICES_DIR=$dir
}

# Gets the pinned release archive into the private work directory, at
# ARCHIVE, so it cannot change between its check and its extraction: a copy
# of the file $1, or downloaded when $1 is empty. Exits unless it is exactly
# the pinned release with the expected contents.
fetch_archive() {
  local given=$1
  ARCHIVE=$WORK/$ASSET
  if [ -n "$given" ]; then
    [ -f "$given" ] || die "$given is not a regular file"
    cp -- "$given" "$ARCHIVE" || die "could not read $given"
  else
    say "Downloading Cua Driver $VERSION from $URL"
    "$CURL" --proto '=https' --proto-redir '=https' --tlsv1.2 --fail --location \
      --silent --show-error --retry 3 --max-filesize 268435456 --output "$ARCHIVE" "$URL" ||
      die "could not download $URL; check the network and try again"
  fi
  [ "$(sha256_of "$ARCHIVE")" = "$SHA256" ] ||
    die "the Cua Driver archive does not match the pinned SHA-256 $SHA256 of $ASSET; it was not used"
  archive_ok "$ARCHIVE" || die "$ASSET has unexpected contents; it was not used"
}

# Unpacks the app and the notices of ARCHIVE into directory $1, as
# RELEASE=$1/$TOP, and exits unless the app is the pinned version signed by
# Cua AI.
unpack_release() {
  RELEASE=$1/$TOP
  extract_selected "$ARCHIVE" "$1" || die "could not extract $ASSET"
  inspect_app "$RELEASE/CuaDriver.app" || die "the release app $PROBLEM; it was not used"
  [ "$APP_VERSION" = "$VERSION" ] ||
    die "the release app is version $APP_VERSION, not $VERSION; it was not used"
}

# Exits unless croffle can be built here for macOS $MIN_MACOS.
# Checks the developer tools and exports SDKROOT for this script's build only.
# Errors of xcrun itself stay visible above the ones printed here.
check_build_tools() {
  local sdk
  xcode-select -p >/dev/null 2>&1 ||
    die "Apple's command line developer tools are missing. Install them with: xcode-select --install" \
      "(or install Xcode), then run this script again."
  xcrun --find swift >/dev/null ||
    die "Swift is missing from the developer tools. Install Xcode or run: xcode-select --install, then run this script again."
  # Without --sdk, xcrun follows SDKROOT or a default SDK that can be stale or
  # missing. The build gets the SDK checked here for the same reason.
  sdk=$(xcrun --sdk macosx --show-sdk-version) && SDKROOT=$(xcrun --sdk macosx --show-sdk-path) ||
    die "xcrun could not find the macOS SDK; its error is above." \
      "Selected developer tools: $(xcode-select -p)" \
      "Open Xcode once to finish its setup, or reinstall the command line tools, then run this script again."
  version_ok "$sdk" ||
    die "xcrun reported no usable macOS SDK version (got '$sdk')." \
      "Selected developer tools: $(xcode-select -p)" \
      "Reinstall Xcode or the command line tools, then run this script again."
  version_ge "$sdk" "$MIN_MACOS" ||
    die "Croffle needs the macOS $MIN_MACOS SDK or later (found $sdk). Update Xcode or the command line tools, then run this script again."
  export SDKROOT
  command -v cargo >/dev/null 2>&1 ||
    die "cargo is not on PATH. Install Rust from https://rustup.rs, open a new terminal, and run this script again."
}

install_driver() {
  [ -w /Applications ] ||
    die "/Applications is not writable for $(id -un). This installer does not use sudo:" \
      "ask an administrator of this Mac to run it once, then run it again yourself."
  fetch_archive ""
  # Staged inside /Applications so the final move is one rename(2) on the
  # same volume.
  STAGE=$(mktemp -d /Applications/.croffle-cua-driver.XXXXXX) ||
    die "could not create a staging directory in /Applications"
  unpack_release "$STAGE"
  install_notices "$RELEASE"
  # mkdir claims the name exclusively; rename(2) then replaces only that
  # empty directory, so nothing that appeared meanwhile is overwritten.
  if ! mkdir -- "$APP" 2>/dev/null; then
    say "Something appeared at $APP during the install; checking it."
    driver_plan
    say "Keeping Cua Driver $APP_VERSION at $APP (signed by Cua AI, team $TEAM)."
    return
  fi
  if ! rename_path "$RELEASE/CuaDriver.app" "$APP"; then
    rmdir -- "$APP" 2>/dev/null || true
    die "could not move Cua Driver into $APP; nothing was installed"
  fi
  inspect_app "$APP" || die "$APP changed while it was being installed: it $PROBLEM"
  [ "$APP_VERSION" = "$VERSION" ] ||
    die "$APP changed while it was being installed: it is now version $APP_VERSION"
  say "Installed Cua Driver $VERSION at $APP."
}

usage() {
  say "usage: bash install-macos.sh" \
    "Installs Croffle (cargo install) and Cua Driver $VERSION (/Applications/CuaDriver.app) on macOS."
}

main() {
  set -euo pipefail
  export LC_ALL=C
  if [ "$#" -gt 0 ]; then
    case $1 in
      -h | --help) usage; exit 0 ;;
      *) usage >&2; exit 2 ;;
    esac
  fi
  [ "$(uname -s)" = Darwin ] ||
    die "this installer is for macOS; on Linux or Windows install with: cargo install --locked --path node"
  [ "$(id -u)" -ne 0 ] || die "do not run this installer as root or with sudo; run it as yourself"
  case ${HOME:-} in /?*) ;; *) die "HOME must be set to your home directory" ;; esac

  local macos here deploy bin
  macos=$(/usr/bin/sw_vers -productVersion)
  version_ge "$macos" "$MIN_MACOS" || die "Croffle needs macOS $MIN_MACOS or later; this Mac runs $macos"

  here=$(cd -P -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd) || die "could not find this script's directory"
  grep -qx 'name = "croffle-node"' "$here/Cargo.toml" 2>/dev/null ||
    die "$here is not the croffle-node crate; run this installer from its own directory"
  check_build_tools

  trap cleanup EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM HUP
  WORK=$(mktemp -d "${TMPDIR:-/tmp}/croffle-install.XXXXXX") || die "could not create a temporary directory"

  driver_plan
  if [ "$PLAN" = keep ]; then
    say "Keeping Cua Driver $APP_VERSION at $APP (signed by Cua AI, team $TEAM)."
  else
    install_driver
  fi
  # Registers this exact copy, so macOS opens and attributes permissions to
  # it. Other copies are left alone.
  "$LSREGISTER" -f "$APP" >/dev/null 2>&1 ||
    die "could not register $APP with macOS (lsregister); run this installer again"

  deploy=${MACOSX_DEPLOYMENT_TARGET:-$MIN_MACOS}
  if ! version_ge "$deploy" "$MIN_MACOS"; then
    say "Building for macOS $MIN_MACOS instead of MACOSX_DEPLOYMENT_TARGET=$deploy."
    deploy=$MIN_MACOS
  fi
  say "Building and installing Croffle (this can take several minutes)."
  # A fresh target directory keeps artifacts of another checkout out of the
  # installation, even when both checkouts have the same product version.
  MACOSX_DEPLOYMENT_TARGET=$deploy cargo install --locked --force \
    --path "$here" --target-dir "$WORK/target" ||
    die "cargo install failed; fix the error above and run this installer again"

  if ! command -v croffle >/dev/null 2>&1; then
    bin=${CARGO_INSTALL_ROOT:-${CARGO_HOME:-$HOME/.cargo}}/bin
    say "Note: croffle is not on PATH; cargo installs it in $bin. Add that directory to PATH."
  fi
  say "" "Done. Next steps:" \
    "  Allow Cua Driver's macOS permissions (Accessibility, Screen Recording):" \
    "    DO_NOT_TRACK=1 $APP/Contents/MacOS/$EXECUTABLE permissions grant" \
    "  If this Mac is not paired yet, pair it with a link from the app. This also" \
    "  runs Croffle in the background with AI screen control (it uses your home folder):" \
    "    croffle pair --computer-use" \
    "  If it is already paired, start or update the background service instead:" \
    "    croffle daemon install --computer-use" \
    "  To run a paired Mac in the terminal instead of the background:" \
    "    croffle run --computer-use"
  if [ -n "${NOTICES_DIR:-}" ]; then
    say "Cua Driver's license and third-party notices: $NOTICES_DIR"
  fi
}

# Runs only when executed: image/package-macos.sh sources the checks above.
if [ -z "${BASH_SOURCE[0]:-}" ]; then
  echo "error: run this installer from a file: bash install-macos.sh" >&2
  exit 2
elif [ "${BASH_SOURCE[0]}" = "$0" ]; then
  main "$@"
fi
