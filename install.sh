#!/bin/sh
# Installs surfer, a web browser for macOS: https://github.com/chrisaddy/surfer
#
#   curl -fsSL https://raw.githubusercontent.com/chrisaddy/surfer/main/install.sh | sh
#
# With no options, the script downloads the newest surfer.app and puts it in
# /Applications (or ~/Applications if you cannot write to /Applications).
#
# Options:
#   --source       build surfer from the source code (needs Rust and the
#                  Xcode command line tools)
#   --cli          also put the surfer command in /usr/local/bin or ~/.local/bin
#   --dir DIR      put surfer.app in DIR
#   --version TAG  install this release, for example v1.0.0
#   --open         open surfer when the install is complete
#   --update       used by surfer itself for an update
set -eu

REPO=chrisaddy/surfer
APP=surfer.app
source=0 cli=0 open=0 update=0 dir="" tag=""

say() { printf 'surfer: %s\n' "$*"; }
die() { printf 'surfer: %s\n' "$*" >&2; exit 1; }

while [ $# -gt 0 ]; do
	case "$1" in
	--source) source=1 ;;
	--cli) cli=1 ;;
	--open) open=1 ;;
	--update) update=1 ;;
	--dir) shift; dir="${1:?--dir needs a folder}" ;;
	--version) shift; tag="${1:?--version needs a tag}" ;;
	-h|--help) sed -n '2,19p' "$0" 2>/dev/null | sed 's/^# \{0,1\}//'; exit 0 ;;
	*) die "unknown option: $1 (see --help)" ;;
	esac
	shift
done

[ "$(uname -s)" = Darwin ] || die "surfer is for macOS only."
major=$(sw_vers -productVersion | cut -d. -f1)
[ "$major" -ge 14 ] || die "surfer needs macOS 14 or later; this Mac has $(sw_vers -productVersion)."

# The prebuilt app is for Apple silicon. Other Macs build from source.
if [ "$source" = 0 ] && [ "$(uname -m)" != arm64 ]; then
	say "this Mac is not Apple silicon, so the script builds surfer from source."
	source=1
fi

if [ -z "$dir" ]; then
	if [ -w /Applications ]; then dir=/Applications; else dir="$HOME/Applications"; fi
fi
mkdir -p "$dir"

tmp=$(mktemp -d "${TMPDIR:-/tmp}/surfer-install.XXXXXX")
trap 'rm -rf "$tmp"' EXIT

if [ "$source" = 0 ]; then
	if [ -n "$tag" ]; then
		url="https://github.com/$REPO/releases/download/$tag/$APP.zip"
	else
		url="https://github.com/$REPO/releases/latest/download/$APP.zip"
	fi
	say "downloading $url"
	curl -fL --progress-bar -o "$tmp/$APP.zip" "$url" || die "the download failed."
	ditto -x -k "$tmp/$APP.zip" "$tmp" || die "the download is not a good zip file."
else
	command -v xcode-select >/dev/null && xcode-select -p >/dev/null 2>&1 || {
		xcode-select --install 2>/dev/null || true
		die "install the Xcode command line tools (a window is open for that), then run this script again."
	}
	if ! command -v cargo >/dev/null 2>&1; then
		[ -x "$HOME/.cargo/bin/cargo" ] && PATH="$HOME/.cargo/bin:$PATH"
	fi
	command -v cargo >/dev/null 2>&1 || die "install Rust first (https://rustup.rs), then run this script again."
	ref=${tag:-main}
	case "$ref" in v*) kind=tags ;; *) kind=heads ;; esac
	say "downloading the source code ($ref)"
	curl -fsSL "https://github.com/$REPO/archive/refs/$kind/$ref.tar.gz" | tar -xz -C "$tmp" ||
		die "the download of the source code failed."
	src=$(find "$tmp" -maxdepth 1 -type d -name 'surfer-*' | head -1)
	say "building (this takes some minutes)"
	(cd "$src" && make app >/dev/null) || die "the build failed."
	mv "$src/$APP" "$tmp/$APP"
fi

[ -x "$tmp/$APP/Contents/MacOS/surfer" ] || die "the app is not complete."

# The new app replaces the old one in one step.
if [ -e "$dir/$APP" ]; then
	rm -rf "$dir/$APP.old"
	mv "$dir/$APP" "$dir/$APP.old"
fi
mv "$tmp/$APP" "$dir/$APP" || {
	[ -e "$dir/$APP.old" ] && mv "$dir/$APP.old" "$dir/$APP"
	die "cannot write to $dir."
}
rm -rf "$dir/$APP.old"
version=$(defaults read "$dir/$APP/Contents/Info" CFBundleShortVersionString 2>/dev/null || echo "?")
say "installed surfer $version in $dir/$APP"

if [ "$cli" = 1 ]; then
	bin=/usr/local/bin
	[ -w "$bin" ] || bin="$HOME/.local/bin"
	mkdir -p "$bin"
	ln -sf "$dir/$APP/Contents/MacOS/surfer" "$bin/surfer"
	say "the surfer command is in $bin"
fi

if [ "$open" = 1 ]; then
	open "$dir/$APP"
elif [ "$update" = 0 ]; then
	say "open surfer from $dir, Launchpad or Spotlight. Cmd-, shows the keys."
fi
