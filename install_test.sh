#!/bin/sh
# Tests install.sh without a network, by standing in for `curl`, `uname` and
# `sysctl`.
set -eu
cd "$(dirname "$0")"
folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT
mkdir "$folder/fake" "$folder/files" "$folder/made"

# A release for every platform. Its program says which one it is for.
for name in linux_amd64 linux_arm64 linux_arm linux_386 darwin_amd64 darwin_arm64; do
	printf '#!/bin/sh\necho "%s"\n' "$name" >"$folder/made/ghost"
	chmod +x "$folder/made/ghost"
	tar -czf "$folder/files/ghost_1.2.3_$name.tar.gz" -C "$folder/made" ghost
done
sums() {
	(cd "$folder/files" && if command -v sha256sum >/dev/null; then sha256sum ./*.gz; else shasum -a 256 ./*.gz; fi) |
		sed 's|\./||' >"$folder/files/checksums.txt"
}
sums

cat >"$folder/fake/curl" <<'FAKE'
#!/bin/sh
while [ $# -gt 0 ]; do
	case "$1" in
		-o) to=$2; shift ;;
		https://*) url=$1 ;;
	esac
	shift
done
case "$url" in
	*/releases/latest) printf 'https://github.com/ghost-language/ghost/releases/tag/v%s' "${LATEST:-1.2.3}" ;;
	*/releases.atom) printf '%b' "${FEED:-}" ;;
	*/download/v1.2.3/*) cp "$FILES/${url##*/}" "$to" 2>/dev/null || exit 22 ;;
	*) echo "curl: (22) The requested URL returned error: ${ERROR:-404}" >&2; exit 22 ;;
esac
FAKE
cat >"$folder/fake/uname" <<'FAKE'
#!/bin/sh
case "$1" in -s) echo "$SYSTEM" ;; -m) echo "$MACHINE" ;; esac
FAKE
cat >"$folder/fake/sysctl" <<'FAKE'
#!/bin/sh
echo "${TRANSLATED:-0}"
FAKE
chmod +x "$folder"/fake/*

# Runs the installer as it is used, from its standard input. What it says goes
# in `$said`, and its status in `$status`.
number=0
install() {
	number=$((number + 1))
	home="$folder/home $number"
	status=0
	said=$(env FILES="$folder/files" PATH="$folder/fake:$PATH" HOME="$home" SYSTEM=Linux MACHINE=x86_64 "$@" \
		sh <install.sh 2>&1) || status=$?
}
wrong() {
	printf 'FAILED %s\nstatus %s\n%s\n' "$1" "$status" "$said" >&2
	exit 1
}
installs() {
	what=$1
	shift
	install "$@"
	[ "$status" = 0 ] || wrong "$what"
	[ "$("$home/.ghost/bin/ghost")" = "$what" ] || wrong "$what"
	[ "$(ls -A "$home/.ghost")" = bin ] || wrong "$what leaves something behind"
}
refuses() {
	why=$1
	shift
	install "$@"
	case "$said" in *"error: "*"$why"*) ;; *) wrong "$why" ;; esac
	[ "$status" = 1 ] || wrong "$why"
	[ ! -e "$home/.ghost/bin/ghost" ] || wrong "$why, but installed it"
	set -- "$home"/.ghost/.install.*
	[ ! -e "$1" ] || wrong "$why leaves something behind"
}

installs linux_amd64
installs linux_arm64 MACHINE=aarch64
installs linux_arm MACHINE=armv7l
installs linux_386 MACHINE=i686
installs darwin_amd64 SYSTEM=Darwin
installs darwin_arm64 SYSTEM=Darwin MACHINE=arm64
installs darwin_arm64 SYSTEM=Darwin TRANSLATED=1
installs linux_amd64 GHOST_VERSION=v1.2.3
installs linux_amd64 GHOST_VERSION=1.2.3

install GHOST_HOME="$folder/else where"
[ "$("$folder/else where/bin/ghost")" = linux_amd64 ] || wrong "another folder"

# The downloads of a release come some minutes after it. Until then it is the one before, but not a beta.
feed='<link rel="self" href="https://github.com/ghost-language/ghost/releases.atom"/>\n'
one='<link rel="alternate" type="text/html" href="https://github.com/ghost-language/ghost/releases/tag/v%s"/>\n'
# shellcheck disable=SC2059 # `$one` is a format.
feed="$feed$(printf "$one$one$one$one" 1.4.0-beta.1 1.3.0 1.3.0-beta.1 1.2.3)"
installs linux_amd64 LATEST=1.3.0 FEED="$feed"
case "$said" in *"Installed Ghost 1.2.3"*"Ghost 1.3.0 is on its way"*) ;; *) wrong "saying what is on its way" ;; esac
refuses "could not download version 1.3.0" LATEST=1.3.0
refuses "could not download version 1.3.0" LATEST=1.3.0 FEED="$feed" ERROR=503
refuses "could not download version 1.3.0" GHOST_VERSION=1.3.0 FEED="$feed"
installs linux_amd64
case "$said" in *"on its way"*) wrong "nothing is on its way" ;; esac

refuses "no installer for MINGW64_NT" SYSTEM=MINGW64_NT
refuses "no build of Ghost for riscv64" MACHINE=riscv64
refuses "could not download version 9.9.9" GHOST_VERSION=9.9.9
refuses "is not a version" GHOST_VERSION=newest

# An archive that is not the one the checksum is for, or has none.
echo more >>"$folder/files/ghost_1.2.3_linux_amd64.tar.gz"
refuses "its checksum is wrong"
sums
grep -v linux_amd64 "$folder/files/checksums.txt" >"$folder/some"
mv "$folder/some" "$folder/files/checksums.txt"
refuses "no checksum for ghost_1.2.3_linux_amd64.tar.gz"
rm "$folder/files/ghost_1.2.3_linux_amd64.tar.gz"
refuses "could not download ghost_1.2.3_linux_amd64.tar.gz"

# A program that does not start must not replace one that does.
install MACHINE=aarch64
printf '#!/bin/sh\nexit 1\n' >"$folder/made/ghost"
tar -czf "$folder/files/ghost_1.2.3_linux_arm64.tar.gz" -C "$folder/made" ghost
sums
before=$home
install MACHINE=aarch64 GHOST_HOME="$before/.ghost"
case "$said" in *"does not run on this computer"*) ;; *) wrong "a program that does not run" ;; esac
[ "$("$before/.ghost/bin/ghost")" = linux_arm64 ] || wrong "keeping the one that runs"

# In a terminal it draws, and gives the terminal back however it ends.
cat >"$folder/terminal.py" <<'TERMINAL'
import os, pty, sys
program, screen = pty.fork()
if program == 0:
    os.execvp("sh", ["sh", "-c", 'exec "$SHELL_TO_TRY" <install.sh'])
while True:
    try:
        said = os.read(screen, 4096)
    except OSError:  # Linux says so when the program has gone.
        break
    if not said:
        break
    sys.stdout.buffer.write(said)
sys.exit(os.waitstatus_to_exitcode(os.waitpid(program, 0)[1]))
TERMINAL
draws() {
	what=$1
	shift
	number=$((number + 1))
	home="$folder/home $number"
	status=0
	said=$(env -u CI -u NO_COLOR FILES="$folder/files" PATH="$folder/fake:$PATH" HOME="$home" SYSTEM=Linux \
		MACHINE=x86_64 TERM=xterm-256color LC_ALL=en_US.UTF-8 "$@" python3 "$folder/terminal.py" 2>&1) || status=$?
	case "$said" in *"$what"*) ;; *) wrong "drawing $what" ;; esac
	case "$said" in *"[?25l"*"[?25h"*) ;; *) wrong "giving back the cursor after $what" ;; esac
	set -- "$home"/.ghost/.install.*
	[ ! -e "$1" ] || wrong "drawing $what leaves something behind"
}
echo 'echo "linux_amd64"' >"$folder/made/ghost"
tar -czf "$folder/files/ghost_1.2.3_linux_amd64.tar.gz" -C "$folder/made" ghost
sums
for shell in sh bash; do
	draws "Installed in ~/.ghost/bin" SHELL_TO_TRY=$shell
	[ "$status" = 0 ] || wrong "drawing with $shell"
	[ "$("$home/.ghost/bin/ghost")" = linux_amd64 ] || wrong "installing while it draws with $shell"
	case "$said" in *"▄▄█████▄"*"100%"*"start the prompt"*) ;; *) wrong "all of the picture with $shell" ;; esac
	# Its arms are down while it works, and it waves at the end.
	case "$said" in *"▀▀████▄██▄███▄"*"▄████ ██ ██▄█"*"start the prompt"*) ;; *) wrong "Wisp with $shell" ;; esac
	case "${said%%100%*}" in *"▄████ ██ ██▄█"*) wrong "waving too early with $shell" ;; esac
done
draws "Ghost 1.3.0 is on its way" SHELL_TO_TRY=sh LATEST=1.3.0 FEED="$feed"
[ "$status" = 0 ] || wrong "drawing what is on its way"
[ "$("$home/.ghost/bin/ghost")" = linux_amd64 ] || wrong "installing the one before while it draws"
draws "could not download version 9.9.9" SHELL_TO_TRY=sh GHOST_VERSION=9.9.9
[ "$status" = 1 ] || wrong "drawing a failure"
case "$said" in *"▄████ ██ ██▄█"*) wrong "waving at a failure" ;; esac
echo more >>"$folder/files/ghost_1.2.3_linux_amd64.tar.gz"
draws "its checksum is wrong" SHELL_TO_TRY=sh
[ "$status" = 1 ] || wrong "drawing a damaged archive"

# Half of the script does nothing at all.
lines=$(($(wc -l <install.sh) - 1))
said=$(head -n "$lines" install.sh | HOME="$folder/half" sh 2>&1) || true
[ -z "$said" ] && [ ! -e "$folder/half" ] || wrong "half of the script"

echo "install.sh does what it should"
