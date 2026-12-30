#!/usr/bin/env bash
# Fixture tests for the nisse binary: fake Steam libraries, a stub umu-run that behaves like the
# real umu + Proton, and stub chattr/lsattr that emulate ext4 casefold (works on any filesystem).
# Nothing outside a temporary folder is touched.
#
# Usage:  tests/fixtures/run.sh [path/to/nisse]      (default: target/release/nisse)
# Run as a normal user (prefix commands refuse root). Exit code 0 = all passed.
# Optional parity check against the Python reference (tests/reference/ludusavi-to-proton-v6.py)
# runs only if python3 with PyYAML is installed and a Ludusavi manifest is found.
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
BIN="$(realpath "${1:-$REPO/target/release/nisse}")"
[[ -x "$BIN" ]] || { echo "binary not found: $BIN (run: cargo build --release)"; exit 2; }
[[ $EUID -ne 0 ]] || { echo "run as a normal user, not root"; exit 2; }
# nisse refuses prefix work while Steam runs (same process names as util::steam_running)
if pgrep -x steam >/dev/null || pgrep -x steamwebhelper >/dev/null; then
  echo "Steam is running. Quit Steam fully, then run the tests again."; exit 2
fi

REAL_HOME="$HOME"
W="$(mktemp -d "${TMPDIR:-/tmp}/nisse-fixtures.XXXXXX")"
trap 'rm -rf "$W"' EXIT
PASS=0 FAIL=0
ok()   { PASS=$((PASS+1)); printf '  \e[32mPASS\e[0m %s\n' "$1"; }
bad()  { FAIL=$((FAIL+1)); printf '  \e[31mFAIL\e[0m %s\n' "$1"; [[ -n "${2:-}" ]] && printf '       %s\n' "$2"; }
check() { if eval "$2"; then ok "$1"; else bad "$1" "condition: $2"; fi; }
hasF() { lsattr -d "$1" | awk '{print $1}' | grep -q F; }   # flags column only
section() { printf '\n\e[1m== %s\e[0m\n' "$1"; }

# ---------- stubs ----------
mkdir -p "$W/bin"
cat > "$W/bin/chattr" <<'EOF'
#!/bin/bash
# +F works only if CHATTR_OK=1 and the folder is empty (like ext4 casefold); remembers the inode
d=$(realpath "$2")
[[ "${CHATTR_OK:-0}" == 1 ]] || { echo "chattr: Operation not supported" >&2; exit 1; }
[[ -z "$(ls -A "$d")" ]] || { echo "chattr: Directory not empty" >&2; exit 1; }
stat -c %i "$d" >> "$CF_STATE"
EOF
cat > "$W/bin/lsattr" <<'EOF'
#!/bin/bash
# F if the folder or any parent has the casefold inode (inheritance; follows renames)
d="${@: -1}"; f=-
r=$(realpath -e "$d" 2>/dev/null) || { echo "lsattr: No such file or directory while trying to stat $d" >&2; exit 1; }
[[ -n "${NOINH:-}" && "$r" == *casefold-new*/* ]] && { echo "--------------e------- $d"; exit; }
[[ -n "${NOINHERIT:-}" && "$r" == */users/steamuser ]] && { echo "--------------e------- $d"; exit; }
x="$r"; while [[ "$x" != / ]]; do i=$(stat -c %i "$x"); grep -qx "$i" "$CF_STATE" 2>/dev/null && f=F; x=$(dirname "$x"); done
echo "--------------e--$f---- $d"
EOF
cat > "$W/bin/umu-run" <<'EOF'
#!/bin/bash
# Behaves like umu-launcher setup_pfx + Proton setup_prefix (umu e2b203a, Proton bc89621)
echo "umu-run [$1] WINEPREFIX=$WINEPREFIX PROTONPATH=$PROTONPATH GAMEID=$GAMEID" >> "$UMU_CALLS"
[[ -n "${UMU_SLEEP:-}" ]] && sleep "$UMU_SLEEP"
[[ "${UMU_FAIL:-0}" == 1 ]] && exit 1
p="$WINEPREFIX"; mkdir -p "$p/shadercache"
[[ -d "$p/pfx" ]] || ln -s . "$p/pfx"
touch "$p/tracked_files"
if [[ ! -e "$p/pfx/drive_c/users/steamuser" ]]; then
  mkdir -p "$p/pfx/drive_c/users/steamuser"; ln -s steamuser "$p/pfx/drive_c/users/$(id -un)"
fi
mkdir -p "$p/pfx/drive_c/windows"; echo "11.0-100" > "$p/version"
exit "${UMU_RC:-0}"
EOF
cat > "$W/bin/cp" <<'EOF'
#!/bin/bash
[[ -n "${CPSLEEP:-}" ]] && sleep "$CPSLEEP"
exec /usr/bin/env -u CPSLEEP "$(PATH=/usr/bin:/bin command -v cp)" "$@"
EOF
chmod 755 "$W/bin/"*
export PATH="$W/bin:$PATH" CF_STATE="$W/cfstate" UMU_CALLS="$W/umu-calls" NO_COLOR=1 HOME="$W/home"
mkdir -p "$HOME"

# ---------- fake Steam ----------
ST="$W/steam"; L2="$W/lib2"; C="$L2/steamapps/compatdata"
export STEAM_ROOT="$ST"
mkx() { mkdir -p "$1"; printf '#!/bin/sh\n' > "$1/proton"; chmod 755 "$1/proton"; }
app() { printf '"AppState"\n{\n "appid" "%s"\n "name" "%s"\n "installdir" "%s"\n}\n' "$2" "$3" "$4" > "$1/steamapps/appmanifest_$2.acf"; mkdir -p "$1/steamapps/common/$4"; }
setup() {   # setup [nosib]
  rm -rf "$ST" "$L2" "$W/bk" "$CF_STATE" "$UMU_CALLS"; touch "$CF_STATE" "$UMU_CALLS"
  mkdir -p "$ST/steamapps" "$ST/config" "$L2/steamapps/common" "$C"
  printf '"libraryfolders"\n{\n "0" { "path" "%s" }\n "1" { "path" "%s" }\n}\n' "$ST" "$L2" > "$ST/steamapps/libraryfolders.vdf"
  cat > "$ST/config/config.vdf" <<'EOF'
"InstallConfigStore" { "Software" { "Valve" { "Steam" { "CompatToolMapping" {
  "1034860" { "name" "GE-Proton11-11" "config" "" "priority" "250" }
  "999001"  { "name" "proton_experimental" }
  "999002"  { "name" "proton_11" }
  "999003"  { "name" "SomethingGone" }
} } } } }
EOF
  mkdir -p "$ST/appcache/appinfo"; cp "$REPO/tests/fixtures/appinfo_00.vdf" "$ST/appcache/appinfo/"   # made-up app data
  mkx "$ST/compatibilitytools.d/GE-Proton11-11"
  printf '"compatibilitytools" { "compat_tools" { "GE-Proton11-11" // internal name\n { "install_path" "." "display_name" "GE-Proton11-11" } } }\n' > "$ST/compatibilitytools.d/GE-Proton11-11/compatibilitytool.vdf"
  mkx "$L2/steamapps/common/Proton - Experimental"; mkx "$L2/steamapps/common/Proton 11.0"; mkx "$W/otherproton"
  app "$L2" 210970 "The Witness" "The Witness"
  app "$L2" 1034860 "GRANDIA HD Remaster" "GRANDIA HD Remaster"
  app "$L2" 241260 "Sherlock Holmes Crimes and Punishments" "Sherlock Holmes - Crimes and Punishments"
  app "$L2" 787480 "Phoenix Wright Ace Attorney Trilogy" "Phoenix Wright Ace Attorney Trilogy"
  app "$L2" 999001 "Exp Game" "ExpGame"
  app "$L2" 999002 "P11 Game" "P11Game"
  app "$L2" 999003 "Gone Game" "GoneGame"
  app "$L2" 216910 "Of Orcs And Men" "Of Orcs And Men"
  app "$L2" 413150 "Stardew Valley" "Stardew Valley"
  # a Steam-made prefix with casefold (proves the "filesystem" supports it), unless nosib
  mkdir -p "$C/107100/pfx/drive_c"
  [[ "${1:-}" == nosib ]] || stat -c %i "$C/107100/pfx/drive_c" >> "$CF_STATE"
  # an umu-made prefix (pfx symlink) - must never count as reference
  mkdir -p "$C/999/drive_c"; ln -s . "$C/999/pfx"
}
P() { "$BIN" prefix create 210970 --proton "$W/proton" "$@" > "$W/out" 2>&1; }
mkx "$W/proton"

# ================= prefix create =================
section "prefix create"
setup; CHATTR_OK=1 P; rc=$?
check "fresh: exit 0" "[[ $rc == 0 ]]"
check "fresh: pfx is a real folder (not umu's symlink)" "[[ -d $C/210970/pfx && ! -L $C/210970/pfx ]]"
check "fresh: users/steamuser inherited casefold" "hasF $C/210970/pfx/drive_c/users/steamuser"
check "fresh: Proton version file written" "[[ -f $C/210970/version ]]"
check "fresh: umu called with WINEPREFIX=compatdata/APPID and GAMEID=umu-APPID" "grep -q 'WINEPREFIX=$C/210970 .*GAMEID=umu-210970' $UMU_CALLS"
check "fresh: umu output went to a log file" "ls $HOME/.local/state/nisse/umu-210970-*.log >/dev/null 2>&1"

setup; P; rc=$?
check "casefold impossible but Steam prefixes have it: exit 1" "[[ $rc == 1 ]]"
check "  ... half-made prefix moved aside, nothing left in place" "[[ ! -e $C/210970 ]] && ls -d $C/210970.failed-umu-* >/dev/null"

setup nosib; P; rc=$?
check "library without casefold anywhere: continues, exit 0" "[[ $rc == 0 && -f $C/210970/version ]]"

setup; mkdir -p "$C/210970/pfx/drive_c/users/steamuser/AppData"; echo s > "$C/210970/pfx/drive_c/users/steamuser/AppData/save.dat"
CHATTR_OK=1 P --move-existing; rc=$?
check "--move-existing: exit 0, old prefix kept with its save" "[[ $rc == 0 ]] && ls $C/210970.before-umu-*/pfx/drive_c/users/steamuser/AppData/save.dat >/dev/null"

setup; mkdir -p "$C/210970/pfx/drive_c"; echo s > "$C/210970/pfx/drive_c/save.dat"
CHATTR_OK=1 UMU_FAIL=1 P --move-existing; rc=$?
check "umu fails: exit 1 and the old prefix is put back" "[[ $rc == 1 && -f $C/210970/pfx/drive_c/save.dat ]]"

setup; mkdir -p "$C/210970/pfx/drive_c"; CHATTR_OK=1 P; rc=$?
check "existing prefix without --move-existing: refused (exit 1), untouched" "[[ $rc == 1 && -d $C/210970/pfx/drive_c && ! -e $C/210970/version ]]"

setup; mkdir -p "$C/210970"; ln -s /nonexistent "$C/210970/pfx"; CHATTR_OK=1 P; rc=$?
check "broken pfx symlink counts as existing prefix: refused" "[[ $rc == 1 && -L $C/210970/pfx ]]"

setup; mkdir -p "$C/210970/pfx/drive_c"; echo s > "$C/210970/pfx/drive_c/save.dat"
CHATTR_OK=1 UMU_SLEEP=3 timeout --preserve-status -s INT 1 "$BIN" prefix create 210970 --proton "$W/proton" --move-existing > "$W/out" 2>&1; rc=$?
check "Ctrl+C during umu: exit 130 and old prefix put back" "[[ $rc == 130 && -f $C/210970/pfx/drive_c/save.dat ]]"

setup; CHATTR_OK=1 UMU_RC=1 P; rc=$?
check "umu exits 1 but the prefix is complete: accepted (exit 0)" "[[ $rc == 0 ]]"

setup; mkdir -p "$C/210970.failed-umu/x"; CHATTR_OK=1 NOINHERIT=1 P; rc=$?
undo=$(grep -E '^ +mv -T' "$W/out")
check "steamuser not case-insensitive: warning, exit 2" "[[ $rc == 2 ]]"
check "  ... printed undo command works even if .failed-umu exists" "eval \"\$undo\" && [[ ! -e $C/210970 ]]"

setup; mkdir -p "$W/fake"; cp /bin/sleep "$W/fake/steam"; "$W/fake/steam" 5 & sp=$!; sleep 0.3
CHATTR_OK=1 P; rc=$?; kill $sp 2>/dev/null; wait $sp 2>/dev/null
check "Steam running: refused (exit 1), nothing created" "[[ $rc == 1 && ! -e $C/210970 ]]"

# Empty PATH folder: /usr/bin would find a real umu-run on machines that have it installed.
setup; mkdir -p "$W/nopath"; PATH="$W/nopath" "$BIN" prefix create 210970 --proton "$W/proton" > "$W/out" 2>&1; rc=$?
check "umu-run missing: refused" "[[ $rc == 1 ]] && grep -q 'umu-run not found' $W/out"
"$BIN" prefix create 210970 --proton /nonexistent > "$W/out" 2>&1; rc=$?
check "bad --proton folder: refused" "[[ $rc == 1 ]] && grep -q \"no executable 'proton'\" $W/out"
"$BIN" prefix create 4242 --proton "$W/proton" > "$W/out" 2>&1; rc=$?
check "game not installed: refused" "[[ $rc == 1 ]] && grep -q 'not installed' $W/out"

setup; mkdir -p "$C/210970"; echo "9.0-OLD" > "$C/210970/version"; echo keep > "$C/210970/notes.txt"
mv "$W/bin/umu-run" "$W/umu.real"
printf '#!/bin/bash\nmkdir -p "$WINEPREFIX/pfx/drive_c/users/steamuser"\nexit 1\n' > "$W/bin/umu-run"; chmod 755 "$W/bin/umu-run"
CHATTR_OK=1 P; rc=$?
check "old version file, Proton fails: exit 1 (not taken for a finished prefix)" "[[ $rc == 1 ]]"
check "  ... files that were there are put back, not called half-made" "[[ -f $C/210970/notes.txt && -f $C/210970/version && ! -e $C/210970/pfx ]] && ! ls $C/210970.failed-umu-*/notes.txt >/dev/null 2>&1"
setup; mkdir -p "$C/210970/pfx/drive_c"; echo s > "$C/210970/pfx/drive_c/save.dat"
printf '#!/bin/bash\nmv "$WINEPREFIX".before-umu-* "$WINEPREFIX.elsewhere"\nexit 1\n' > "$W/bin/umu-run"; chmod 755 "$W/bin/umu-run"
CHATTR_OK=1 P --move-existing; rc=$?
check "old prefix can't be put back: says so with the command, exit 1" "[[ $rc == 1 ]] && grep -q 'could NOT put' $W/out && grep -q 'mv -T' $W/out && ! grep -q 'Nothing changed' $W/out"
mv -f "$W/umu.real" "$W/bin/umu-run"

setup; mkdir -p "$C/210970"; echo keep > "$C/210970/notes.txt"; CHATTR_OK=1 P; rc=$?
check "folder without a prefix: built fresh, old files kept as .before-umu-*" "[[ $rc == 0 ]] && ls $C/210970.before-umu-*/notes.txt >/dev/null"

setup; mkdir -p "$C/210970/pfx/drive_c"; cp /bin/sleep "$W/fake/wineserver"; "$W/fake/wineserver" 5 & sp=$!; sleep 0.3
CHATTR_OK=1 P --move-existing; rc=$?; kill $sp 2>/dev/null; wait $sp 2>/dev/null
check "wineserver running, --move-existing: refused, untouched" "[[ $rc == 1 && -d $C/210970/pfx/drive_c ]] && grep -q wineserver $W/out"

setup; mkdir -p "$W/onlyumu"; ln -sf "$W/bin/umu-run" "$W/onlyumu/umu-run"
PATH="$W/onlyumu" "$BIN" prefix create 210970 --proton "$W/proton" > "$W/out" 2>&1; rc=$?
check "chattr/lsattr missing: refused, nothing created" "[[ $rc == 1 && ! -e $C/210970 ]] && grep -q 'chattr/lsattr not found' $W/out"

# ================= prefix casefold =================
section "prefix casefold"
oom() {  # Of Orcs And Men prefix without casefold, with symlinks, a big file, spaces in names
  local p="$C/216910/pfx/drive_c"
  mkdir -p "$p/users/steamuser/AppData/Roaming" "$p/users/steamuser/Documents/My Games/Of Orcs And Men" "$p/windows/system32"
  echo save > "$p/users/steamuser/Documents/My Games/Of Orcs And Men/save1.sav"
  head -c 5000 /dev/urandom > "$p/windows/system32/big.dll"; touch -d 2020-01-02 "$p/windows/system32/big.dll"
  ln -s ./AppData/Roaming "$p/users/steamuser/Application Data"
  mkdir -p "$C/216910/pfx/dosdevices"; ln -s ../drive_c "$C/216910/pfx/dosdevices/c:"
  local q="$C/413150/pfx/drive_c/users/steamuser"; mkdir -p "$q"; touch "$q/Save.dat" "$q/save.dat"
}
X() { "$BIN" prefix casefold "$@" > "$W/out" 2>&1; }
setup; oom
X; check "no App IDs: refused" "[[ $? == 1 ]]"
cp /bin/sleep "$W/fake/wineserver"; "$W/fake/wineserver" 5 & sp=$!; sleep 0.3
X 216910; rc=$?; kill $sp 2>/dev/null; wait $sp 2>/dev/null
check "wineserver running: refused" "[[ $rc == 1 ]]"
before=$(cd "$C/216910/pfx/drive_c" && find . | sort)
X 216910; rc=$?
check "dry run: exit 0, nothing changed" "[[ $rc == 0 && \$(ls $C/216910/pfx | wc -l) == 2 ]]"
X --all; rc=$?
check "--all dry run: case clash and umu symlink prefix reported, exit 1" "[[ $rc == 1 ]] && grep -q 'would clash' $W/out && grep -q 'pfx is a symlink' $W/out && grep -q 'Of Orcs And Men' $W/out"
CHATTR_OK=1 X 216910 --apply; rc=$?
check "apply: exit 0, drive_c now case-insensitive (inherited deep down)" "[[ $rc == 0 ]] && hasF '$C/216910/pfx/drive_c/users/steamuser/Documents/My Games'"
check "  ... same file list as before" "[[ \"\$(cd $C/216910/pfx/drive_c && find . | sort)\" == \"\$before\" ]]"
check "  ... symlinks kept, dosdevices/c: still resolves" "[[ \$(readlink '$C/216910/pfx/drive_c/users/steamuser/Application Data') == ./AppData/Roaming && -f '$C/216910/pfx/dosdevices/c:/users/steamuser/Documents/My Games/Of Orcs And Men/save1.sav' ]]"
check "  ... file times preserved" "[[ \$(date -r $C/216910/pfx/drive_c/windows/system32/big.dll +%F) == 2020-01-02 ]]"
check "  ... old drive_c kept as drive_c.no-casefold-*" "ls -d $C/216910/pfx/drive_c.no-casefold-* >/dev/null"
CHATTR_OK=1 X 216910 --apply; rc=$?
check "second run: already case-insensitive, exit 0" "[[ $rc == 0 ]] && grep -q 'already case-insensitive' $W/out"
setup; oom; X 216910 --apply; rc=$?
check "casefold impossible: exit 1, nothing changed" "[[ $rc == 1 && \$(ls $C/216910/pfx | wc -l) == 2 ]]"
setup; oom; CHATTR_OK=1 NOINH=1 X 216910 --apply; rc=$?
check "subfolders don't inherit: exit 1, original drive_c untouched" "[[ $rc == 1 && -f '$C/216910/pfx/drive_c/users/steamuser/Documents/My Games/Of Orcs And Men/save1.sav' ]] && ! hasF $C/216910/pfx/drive_c"
setup; oom; CHATTR_OK=1 CPSLEEP=3 timeout --preserve-status -s INT 1 "$BIN" prefix casefold 216910 --apply > "$W/out" 2>&1; rc=$?
check "Ctrl+C during copy: exit 130, original drive_c untouched" "[[ $rc == 130 && -f $C/216910/pfx/drive_c/windows/system32/big.dll ]] && ! ls -d $C/216910/pfx/drive_c.no-casefold-* >/dev/null 2>&1"

setup; mkdir -p "$ST/steamapps/compatdata/216910/pfx/drive_c/a" "$C/216910/pfx/drive_c/b"; X 216910; rc=$?
check "leftover folder in another library: the game's own library is used" "[[ $rc == 0 ]] && grep -q 'lib2/steamapps/compatdata/216910' $W/out && ! grep -q 'steam/steamapps/compatdata/216910' $W/out"
setup; mkdir -p "$C/216910/pfx/drive_c"; touch "$C/216910/pfx/drive_c/a|1" "$C/216910/pfx/drive_c/a|2"; X 216910; rc=$?
check "names with a | sign: no false clash" "[[ $rc == 0 ]] && ! grep -q 'would clash' $W/out"
setup; mkdir -p "$C/216910/pfx/drive_c"; echo aaaa > "$C/216910/pfx/drive_c/f"
mv "$W/bin/cp" "$W/cp.real"; printf '#!/bin/bash\n/bin/cp "$@"; echo bbbb > "${@: -1}/f"\n' > "$W/bin/cp"; chmod 755 "$W/bin/cp"
CHATTR_OK=1 X 216910 --apply; rc=$?; mv -f "$W/cp.real" "$W/bin/cp"
check "copy has other contents of the same size: exit 1, original untouched" "[[ $rc == 1 && \$(cat $C/216910/pfx/drive_c/f) == aaaa ]] && ! ls -d $C/216910/pfx/drive_c.no-casefold-* >/dev/null 2>&1"

setup; mkdir -p "$W/proton" "$C/210970/pfx/drive_c"; mkx "$W/proton"; echo keep > "$C/210970/pfx/drive_c/f"
CHATTR_OK=1 UMU_FAIL=1 "$BIN" prefix create 210970 --proton "$W/proton" --move-existing 2> "$W/err" | true
check "closed pipe while creating a prefix: no crash, old prefix put back" "[[ \$(cat $C/210970/pfx/drive_c/f 2>/dev/null) == keep ]] && ! grep -q panicked $W/err"

# ================= restore =================
section "restore"
backup() {
  local B="$W/bk" name="$1"; shift; local d="$B/${name//:/_}"; mkdir -p "$d"
  { echo "---"; echo "name: \"$name\""; echo "drives:"; echo "  drive-C: \"C:\""; echo "backups:"; echo "  - name: \".\""; echo "    files:"; } > "$d/mapping.yaml"
  while (( $# )); do   # win_path content [path_on_disk_if_different]
    local wp="$1" content="$2" disk="${3:-$1}"; shift 3
    echo "      \"$wp\": {hash: x, size: 1}" >> "$d/mapping.yaml"
    mkdir -p "$(dirname "$d/drive-C/${disk:3}")"; echo "$content" > "$d/drive-C/${disk:3}"
  done
  echo "    children: []" >> "$d/mapping.yaml"
}
rsetup() {
  setup
  mkdir -p "$C/241260/pfx/drive_c/users/steamuser/Documents/my games/Sherlock Holmes - Crimes and Punishments/SH7Game"
  mkdir -p "$C/216910/pfx/drive_c/users/steamuser/AppData/Roaming/OOAM"; echo old > "$C/216910/pfx/drive_c/users/steamuser/AppData/Roaming/OOAM/s.sav"
  backup "Grandia HD Remaster" "C:/Users/alex/AppData/Roaming/GRANDIA1/Saves/0/S00" grandia "" "C:/Users/alex/AppData/Roaming/GRANDIA1/config.ini" cfg ""
  backup "The Witness" "C:/Users/alex/AppData/Roaming/The Witness/x.witness_campaign" witness ""
  backup "Sherlock Holmes: Crimes & Punishments" \
    "C:/Users/alex/OneDrive/Documents/My Games/Sherlock Holmes - Crimes and Punishments/SH7Game/1_SH7Save.sav" s1 "" \
    "C:/Users/alex/OneDrive/Documents/my games/Sherlock Holmes - Crimes and Punishments/SH7Game/2_SH7Save.sav" s2 "C:/Users/alex/OneDrive/Documents/My Games/Sherlock Holmes - Crimes and Punishments/SH7Game/2_SH7Save.sav"
  backup "Phoenix Wright: Ace Attorney Trilogy" "C:/Program Files (x86)/Steam/userdata/123456789/787480/remote/systemdata" pw ""
  backup "Exp Game" "C:/Users/alex/AppData/Roaming/Exp/s.sav" e ""
  backup "P11 Game" "C:/Users/alex/AppData/Roaming/P11/s.sav" p ""
  backup "Gone Game" "C:/Users/alex/AppData/Roaming/Gone/s.sav" g ""
  backup "Of Orcs And Men" "C:/Users/alex/AppData/Roaming/OOAM/s.sav" new ""
  cat > "$W/manifest.yaml" <<'EOF'
---
"Grandia HD Remaster":
  files:
    "<winAppData>/GRANDIA1/Saves": {tags: [save], when: [{os: windows}]}
    "<winAppData>/GRANDIA1/config.ini": {tags: [config], when: [{os: windows}]}
  steam: {id: 1034860}
"The Witness":
  files:
    "<winAppData>/The Witness/*.witness_campaign": {tags: [save], when: [{os: windows}]}
  steam: {id: 210970}
"Sherlock Holmes: Crimes & Punishments":
  files:
    "<winDocuments>/My Games/Sherlock Holmes - Crimes and Punishments/SH7Game": {tags: [save], when: [{os: windows}]}
  steam: {id: 241260}
"Phoenix Wright: Ace Attorney Trilogy":
  files:
    "<root>/userdata/<storeUserId>/787480/remote/systemdata": {tags: [config], when: [{store: steam}]}
  steam: {id: 787480}
"Exp Game": {files: {"<winAppData>/Exp": {tags: [save]}}, steam: {id: 999001}}
"P11 Game": {files: {"<winAppData>/P11": {tags: [save]}}, steam: {id: 999002}}
"Gone Game": {files: {"<winAppData>/Gone": {tags: [save]}}, steam: {id: 999003}}
"Of Orcs And Men": {files: {"<winAppData>/OOAM": {tags: [save]}}, steam: {id: 216910}}
EOF
}
R() { "$BIN" restore "$W/bk" --manifest "$W/manifest.yaml" "$@" > "$W/out" 2>&1; }
U="drive_c/users/steamuser"
rsetup; R --saves-only --create-prefix; rc=$?
check "dry run with --create-prefix: exit 0, no prefix created, nothing copied" "[[ $rc == 0 && ! -e $C/210970 && ! -e $C/999001 && ! -s $UMU_CALLS && \$(cat $C/216910/pfx/$U/AppData/Roaming/OOAM/s.sav) == old ]]"
check "  ... shows which Proton each game would get" "grep -q 'GE-Proton11-11.*game.s Steam setting' $W/out && grep -q 'Proton - Experimental' $W/out && grep -q 'Proton 11.0' $W/out"
check "  ... PW Trilogy (save only in Steam's userdata) needs no prefix" "grep -q 'Phoenix Wright.*no prefix needed' $W/out && ! grep -q 'Phoenix Wright.*NO PREFIX YET' $W/out"

rsetup; CHATTR_OK=1 R --saves-only --create-prefix --proton "$W/otherproton" --apply; rc=$?
check "apply: exit 0" "[[ $rc == 0 ]]"
check "  ... Proton per game: forced GE / Experimental / Proton 11 / --proton fallback" "grep -q 'compatdata/1034860 PROTONPATH=$ST/compatibilitytools.d/GE-Proton11-11' $UMU_CALLS && grep -q '999001 PROTONPATH=$L2/steamapps/common/Proton - Experimental' $UMU_CALLS && grep -q '999002 PROTONPATH=$L2/steamapps/common/Proton 11.0' $UMU_CALLS && grep -q '210970 PROTONPATH=$W/otherproton' $UMU_CALLS"
check "  ... saves restored into the new prefixes" "[[ -f '$C/210970/pfx/$U/AppData/Roaming/The Witness/x.witness_campaign' && -f $C/1034860/pfx/$U/AppData/Roaming/GRANDIA1/Saves/0/S00 && -f $C/999001/pfx/$U/AppData/Roaming/Exp/s.sav ]]"
check "  ... new prefixes are case-insensitive" "hasF $C/1034860/pfx/$U/AppData"
check "  ... unknown forced tool: game skipped, no prefix" "[[ ! -e $C/999003 ]] && grep -q \"SomethingGone' but its folder was not found\" $W/out"
check "  ... --saves-only skipped Grandia config.ini" "[[ ! -e $C/1034860/pfx/$U/AppData/Roaming/GRANDIA1/config.ini ]]"
check "  ... PW Trilogy config-tagged save copied anyway (no save tags in manifest)" "[[ -f $ST/userdata/123456789/787480/remote/systemdata ]]"
check "  ... PW Trilogy: no prefix made for a save in Steam's userdata" "! grep -q 'compatdata/787480' $UMU_CALLS"
check "  ... Sherlock: existing 'my games' reused, no second 'My Games' folder" "[[ -f '$C/241260/pfx/$U/Documents/my games/Sherlock Holmes - Crimes and Punishments/SH7Game/1_SH7Save.sav' && -f '$C/241260/pfx/$U/Documents/my games/Sherlock Holmes - Crimes and Punishments/SH7Game/2_SH7Save.sav' && ! -e '$C/241260/pfx/$U/Documents/My Games' ]]"
check "  ... differing existing file replaced, old one kept as .before-ludusavi" "[[ \$(cat $C/216910/pfx/$U/AppData/Roaming/OOAM/s.sav) == new && \$(cat $C/216910/pfx/$U/AppData/Roaming/OOAM/s.sav.before-ludusavi) == old ]]"
CHATTR_OK=1 R --saves-only --create-prefix --proton "$W/otherproton" --apply; rc=$?
check "second run: nothing to copy (all identical)" "[[ $rc == 0 ]] && grep -E '^ +│ 0 +┆ [1-9]' $W/out >/dev/null"

rsetup; CHATTR_OK=1 UMU_FAIL=1 R --only "The Witness" --create-prefix --proton "$W/otherproton" --apply; rc=$?
check "prefix creation fails: nothing copied, half-made prefix set aside" "[[ ! -e $C/210970 ]] && ls -d $C/210970.failed-umu-* >/dev/null && grep -q 'prefix creation failed' $W/out"
rsetup; R --only "The Witness" --create-prefix --proton /nonexistent --apply; rc=$?
check "bad --proton: no prefix created, listed under To do" "[[ ! -e $C/210970 ]] && grep -q \"no executable 'proton' there\" $W/out"
rsetup; R --only "No Such Game"; rc=$?
check "unknown --only name reported" "grep -q 'not in the backup' $W/out"

OO="$C/216910/pfx/$U/AppData/Roaming/OOAM"
for proc in steam wineserver; do
  rsetup; mkdir -p "$W/fake"; cp "$(PATH=/usr/bin:/bin command -v sleep)" "$W/fake/$proc"; "$W/fake/$proc" 30 & pid=$!
  sleep 0.2; R --only "Of Orcs And Men" --apply; rc=$?; kill $pid; wait $pid 2>/dev/null
  check "$proc is running: restore --apply refuses, nothing changed" "[[ $rc == 1 && \$(cat $OO/s.sav) == old ]] && grep -q 'is running' $W/out"
done
rsetup; chmod 555 "$OO"; R --only "Of Orcs And Men" --apply; rc=$?; chmod 755 "$OO"
check "copy fails: exit 1, old save still in place, nothing left behind" "[[ $rc == 1 && \$(ls $OO) == s.sav && \$(cat $OO/s.sav) == old ]] && ! grep -q '✓ replace' $W/out"
rsetup; rm "$OO/s.sav"; mkdir "$OO/s.sav"; R --only "Of Orcs And Men" --apply; rc=$?
check "a folder where the save belongs is not moved aside" "[[ $rc == 1 && -d $OO/s.sav && \$(ls $OO) == s.sav ]]"
rsetup; chmod 444 "$W/bk/Of Orcs And Men/drive-C/Users/alex/AppData/Roaming/OOAM/s.sav"; R --only "Of Orcs And Men" --apply
check "read-only backup: restored save is writable" "[[ -w $OO/s.sav && \$(cat $OO/s.sav) == new ]]"
rsetup; echo secret > "$W/outside"; printf -- '---\nname: "Of Orcs And Men"\ndrives:\n  drive-C: "C:"\nbackups:\n  - name: "."\n    files:\n      "C:/%s": {}\n      "C:/../../../../../../outside": {}\n' "$W/outside" > "$W/bk/Of Orcs And Men/mapping.yaml"; R --only "Of Orcs And Men" --apply -v; rc=$?
check "backup paths that leave the backup or the prefix are refused" "[[ $rc == 1 && \$(grep -c 'unsafe path' $W/out) == 2 ]] && ! find $C/216910 -name outside | grep -q ."
rsetup; sed -i 's/  - name: "."/  - name: "..\/The Witness"/' "$W/bk/Of Orcs And Men/mapping.yaml"; R --only "Of Orcs And Men" --apply; rc=$?
check "backup name that leaves its folder is refused" "[[ $rc == 1 && \$(cat $OO/s.sav) == old ]] && grep -q 'unsafe backup name' $W/out"
rsetup; sed -i 's/  - name: "."/  - name: "backup-1.zip"/' "$W/bk/Of Orcs And Men/mapping.yaml"; R --only "Of Orcs And Men"; rc=$?
check "zip backup: says so" "[[ $rc == 1 ]] && grep -q 'zip backups are not supported' $W/out"
rsetup; backup "Of Orcs And Men" "C:/Users/alex/AppData/Roaming/OOAM/s.sav" one "" "D:/Moved/AppData/Roaming/OOAM/s.sav" two "C:/x"; mkdir -p "$W/bk/Of Orcs And Men/drive-D/Moved/AppData/Roaming/OOAM"; echo two > "$W/bk/Of Orcs And Men/drive-D/Moved/AppData/Roaming/OOAM/s.sav"; R --only "Of Orcs And Men" --apply
check "two different files for one place: none is copied, reported" "[[ \$(cat $OO/s.sav) == old && ! -e $OO/s.sav.before-ludusavi ]] && grep -q 'several different files' $W/out"
echo one > "$W/bk/Of Orcs And Men/drive-D/Moved/AppData/Roaming/OOAM/s.sav"; R --only "Of Orcs And Men" --apply
check "  ... the same contents twice: copied" "[[ \$(cat $OO/s.sav) == one ]] && ! grep -q 'several different files' $W/out"
# a folder moved to another drive on Windows (linked from its old place, there under another name)
moved() { local d="$W/bk/Of Orcs And Men/drive-T/$(dirname "$1")"; mkdir -p "$d"; echo "$2" > "$d/$(basename "$1")"; sed -i "s#^    children: \\[\\]#      \"T:/$1\": {}\\n&#; s#^backups:#  drive-T: \"T:\"\\n&#" "$W/bk/Of Orcs And Men/mapping.yaml"; }
msetup() { rsetup; sed -i 's#^"Of Orcs And Men":.*#"Of Orcs And Men": {files: {"<winLocalAppData>/Studio/Orcs/Profiles/Saves": {tags: [save]}, "<winLocalAppData>/Studio/Orcs/video.ini": {tags: [config]}, "<winAppData>/OOAM": {tags: [save]}}, steam: {id: 216910}}#' "$W/manifest.yaml"; moved "Studio/Data/Orcs/Profiles/Saves/a/1.sav" one; moved "Studio/Data/Orcs/video.ini" cfg; }
LO="$C/216910/pfx/$U/AppData/Local/Studio/Orcs"
msetup; R --only "Of Orcs And Men" --saves-only --apply; rc=$?
check "save in a folder moved to another drive: goes to its usual place" "[[ $rc == 0 && \$(cat $LO/Profiles/Saves/a/1.sav) == one && \$(cat $OO/s.sav) == new ]] && ! grep -q 'left out' $W/out"
check "  ... its settings are left out with --saves-only" "[[ ! -e $LO/video.ini ]]"
R --only "Of Orcs And Men" --apply; check "  ... and restored without it" "[[ \$(cat $LO/video.ini) == cfg ]]"
msetup; moved "Elsewhere/2.sav" two; R --only "Of Orcs And Men" --saves-only --apply; rc=$?
check "a file whose place isn't known: left out, said under To do" "[[ $rc == 0 && -f $LO/Profiles/Saves/a/1.sav ]] && grep -q 'T:/Elsewhere/2.sav' $W/out && grep -q '1 file(s) left out' $W/out"
rsetup; rm -rf "$C/216910"; backup "Of Orcs And Men"; moved "Elsewhere/2.sav" two; R --only "Of Orcs And Men" --create-prefix --proton "$W/otherproton" --apply
check "  ... no prefix is made for it alone" "[[ ! -e $C/216910 && ! -s $UMU_CALLS ]] && grep -q '1 file(s) left out' $W/out"
# a game with a Linux version: Steam runs that one unless a Proton is chosen for the game
lsetup() { rsetup; app "$L2" 500001 "Alpha Game" "Alpha"; backup "Alpha Game" "C:/Users/alex/AppData/Roaming/Alpha/s.sav" win "" "C:/Steam/steamapps/common/Alpha/shared.sav" both ""; printf '"Alpha Game": {files: {"<winAppData>/Alpha": {tags: [save]}, "<base>/shared.sav": {tags: [save]}}, steam: {id: 500001}}\n' >> "$W/manifest.yaml"; }
RA() { CHATTR_OK=1 R --only "Alpha Game" --saves-only --create-prefix --proton "$W/otherproton" "$@"; }
lsetup; RA --apply; rc=$?
check "Linux version: no prefix is made, its Windows saves are left out and said" "[[ $rc == 0 && ! -e $C/500001 && ! -s $UMU_CALLS ]] && grep -q 'Alpha Game.*runs its Linux version' $W/out && grep -q 'Alpha Game: 1 file(s) left out' $W/out"
check "  ... files that both versions read are restored" "[[ \$(cat $L2/steamapps/common/Alpha/shared.sav) == both ]]"
lsetup; sed -i 's#^  "999001".*#  "500001"  { "name" "proton_11" }#' "$ST/config/config.vdf"; RA --apply; rc=$?
check "  ... with a Proton chosen: Windows saves are restored" "[[ $rc == 0 && \$(cat $C/500001/pfx/$U/AppData/Roaming/Alpha/s.sav) == win ]] && ! grep -q 'left out' $W/out"
lsetup; sed -i 's#^  "999001".*#  "500001"  { "name" "SteamLinuxRuntime_sniper" }#' "$ST/config/config.vdf"; RA
check "  ... with a Steam Linux Runtime chosen: still the Linux version" "grep -q 'Alpha Game.*runs its Linux version' $W/out"
lsetup; mkdir -p "$C/500001/pfx/$U/AppData/Roaming/Alpha"; RA --apply
check "  ... nor are they put in a prefix that is there" "[[ -z \$(ls $C/500001/pfx/$U/AppData/Roaming/Alpha) ]] && grep -q 'Alpha Game: 1 file(s) left out' $W/out"
lsetup; rm -r "$ST/appcache"; RA
check "  ... Steam's app data is missing: treated as a Windows game" "! grep -q 'runs its Linux version' $W/out && grep -q 's.sav' $W/out && ! grep -q 'left out' $W/out"
rsetup; app "$L2" 500005 "Gate" "Gate"; backup "Gate" "C:/Users/alex/AppData/Roaming/Gate/s.sav" win ""; printf '"Gate": {files: {"<winAppData>/Gate": {tags: [save]}}, steam: {id: 500005}}\n' >> "$W/manifest.yaml"
CHATTR_OK=1 R --only "Gate" --create-prefix --proton "$W/otherproton" --apply; rc=$?
check "  ... a Linux version that Steam's list of systems leaves out: found too" "[[ $rc == 0 && ! -e $C/500005 && ! -s $UMU_CALLS ]] && grep -q 'Gate: 1 file(s) left out' $W/out"
# files that are no saves
nsetup() { rsetup; rm -rf "$C/216910"; backup "Of Orcs And Men" "$@"; }
RO() { CHATTR_OK=1 R --only "Of Orcs And Men" --create-prefix --proton "$W/otherproton" "$@"; }
OR="C:/Users/alex/AppData/Roaming/OOAM"
nsetup "$OR/Game.log" l "" "$OR/steam_autocloud.vdf" m ""; RO --saves-only --apply; rc=$?
check "only a log file and Steam's marker in the backup: nothing copied, no prefix made" "[[ $rc == 0 && ! -e $C/216910 && ! -s $UMU_CALLS ]] && grep -q 'Game.log.*log file' $W/out"
nsetup "$OR/Game.log" l "" "$OR/steam_autocloud.vdf" m "" "$OR/000003.log" data "" "$OR/s.sav" new "" "$OR/s.jpg" pic ""; RO --saves-only --apply
check "  ... with a save: it, its picture and numbered .log data files are restored, the others aren't" "[[ \$(cat $OO/s.sav) == new && -f $OO/s.jpg && -f $OO/000003.log && ! -e $OO/Game.log && ! -e $OO/steam_autocloud.vdf ]]"
RO --apply; check "  ... without --saves-only the log file too, never the marker" "[[ -f $OO/Game.log && ! -e $OO/steam_autocloud.vdf ]]"
rsetup; mkdir -p "$C/241260/pfx"; (cd "$W" && "$BIN" restore bk --manifest "$W/manifest.yaml" --only "Sherlock Holmes: Crimes & Punishments" --apply > "$W/out" 2>&1); rc=$?
check "relative backup path: upper/lower case is matched too" "[[ $rc == 0 ]] && ! grep -q 'missing in backup' $W/out && [[ -f '$C/241260/pfx/$U/Documents/my games/Sherlock Holmes - Crimes and Punishments/SH7Game/2_SH7Save.sav' ]]"
rsetup; echo reg > "$W/bk/Of Orcs And Men/registry.reg"; chmod 444 "$W/bk/Of Orcs And Men/registry.reg"; R --only "Of Orcs And Men" --apply; echo reg2 > "$W/bk/reg2"; cp -f "$W/bk/reg2" "$W/bk/Of Orcs And Men/registry.reg"; chmod 444 "$W/bk/Of Orcs And Men/registry.reg"; R --only "Of Orcs And Men" --apply; rc=$?
check "registry file from a read-only backup: second run works, the first one is kept" "[[ $rc == 0 && \$(cat $HOME/.local/state/nisse/registry/216910.reg) == reg2 ]] && cat $HOME/.local/state/nisse/registry/216910.reg.before-* | grep -qx reg"
rsetup; backup "Orcs Again" "C:/Users/alex/AppData/Roaming/OOAM2/s.sav" x ""; echo '"Orcs Again": {files: {"<winAppData>/OOAM2": {tags: [save]}}, steam: {id: 216910}}' >> "$W/manifest.yaml"; echo A > "$W/bk/Of Orcs And Men/registry.reg"; echo B > "$W/bk/Orcs Again/registry.reg"; rm -rf "$HOME/.local/state/nisse/registry"; R --only "Of Orcs And Men" "Orcs Again" --apply
check "two entries with one App ID: both registry files are there" "[[ \$(cat $HOME/.local/state/nisse/registry/*.reg | sort | tr -d '\n') == AB ]]"
rsetup; NOINHERIT=1 CHATTR_OK=1 R --only "The Witness" --create-prefix --proton "$W/otherproton" --apply; rc1=$?
check "new prefix isn't case-insensitive: not left in place, nothing copied" "[[ $rc1 == 1 && ! -e $C/210970 ]] && ls -d $C/210970.failed-umu-* >/dev/null"
rsetup; sed -i 's#"<winAppData>/OOAM"#"<winDocuments>/**/o.sav"#' "$W/manifest.yaml"; backup "Of Orcs And Men" "C:/Users/alex/Documents/OOAM/o.sav" doc ""; R --only "Of Orcs And Men" --apply
check "rule that starts with a wildcard: save goes to the right folder" "[[ -f $C/216910/pfx/$U/Documents/OOAM/o.sav && ! -e $C/216910/pfx/$U/Documents/Users ]]"
rsetup; echo 'Windows Registry' > "$W/bk/Of Orcs And Men/registry.reg"; R --only "Of Orcs And Men" --apply
check "registry save goes to nisse's own folder, not /tmp" "[[ -f $HOME/.local/state/nisse/registry/216910.reg ]] && grep -q 'wine regedit $HOME/.local/state/nisse/registry/216910.reg' $W/out"
check "after copying: hint to keep the backup and compare Steam Cloud saves" "grep -q 'Keep your Ludusavi backup' $W/out && grep -q 'Local' $W/out"
rsetup; env -u NO_COLOR TERM=xterm-256color script -qec "stty cols 80 rows 40; '$BIN' restore '$W/bk' --manifest '$W/manifest.yaml'" /dev/null > "$W/out"
check "summary table lines up in color" "[[ \$(sed 's/\x1b\[[0-9;]*m//g' $W/out | tr -d '\r' | grep '[│╭╰╞]' | python3 -c 'import sys; print(len({len(l) for l in sys.stdin.buffer.read().decode().splitlines()}))') == 1 ]]"

rsetup; "$BIN" restore "$W/bk" --manifest "$W/manifest.yaml" --json > "$W/out" 2> "$W/err"; rc=$?
check "--json: stdout is only the JSON summary" "[[ $rc == 0 && \$(wc -l < $W/out) == 1 ]] && python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); assert d[\"version\"]==1 and not d[\"applied\"] and d[\"copied\"]>0 and d[\"todo\"]' $W/out"

# ================= restore-drive =================
section "restore-drive"
dsetup() {
  rsetup; WD="$W/win drive"; rm -rf "$WD"; mkdir -p "$WD/Users/Public" "$WD/Users/Default" "$WD/Windows"
  local a="$WD/Users/alex/AppData"; mkdir -p "$a/Roaming/OOAM" "$a/Roaming/GRANDIA1/Saves/0" "$a/Local/Hidden" "$WD/Users/alex/OneDrive/Documents/My Games/Sherlock Holmes - Crimes and Punishments/SH7Game"
  echo drv > "$a/Roaming/OOAM/s.sav"; echo g > "$a/Roaming/GRANDIA1/Saves/0/S00"; echo c > "$a/Roaming/GRANDIA1/config.ini"; echo h > "$a/Local/Hidden/h.sav"; echo sh > "$WD/Users/alex/OneDrive/Documents/My Games/Sherlock Holmes - Crimes and Punishments/SH7Game/1.sav"
  mkdir -p "$WD/Program Files (x86)/Steam/userdata/123456789/787480/remote"; echo pw > "$WD/Program Files (x86)/Steam/userdata/123456789/787480/remote/systemdata"
}
RD() { "$BIN" restore-drive "$WD" --manifest "$W/manifest.yaml" "$@" > "$W/out" 2>&1; }
drive_sum() { (cd "$WD" && find . -printf '%p|%s|%T@|%m\n' | sort | md5sum); }
dsetup; b=$(drive_sum); RD; rc=$?
check "dry run: exit 0, finds saves, changes nothing" "[[ $rc == 0 && \$(cat $OO/s.sav) == old ]] && grep -q 'OOAM/s.sav' $W/out && grep -q 'Windows user.*alex' $W/out"
dsetup; b=$(drive_sum); RD --saves-only --apply; rc=$?
check "apply: saves copied, old one kept, settings skipped" "[[ $rc == 0 && \$(cat $OO/s.sav) == drv && \$(cat $OO/s.sav.before-ludusavi) == old ]] && grep -q 'config.ini.*settings file' $W/out"
check "  ... Documents in OneDrive and Steam userdata found" "[[ -f '$C/241260/pfx/$U/Documents/my games/Sherlock Holmes - Crimes and Punishments/SH7Game/1.sav' && -f $ST/userdata/123456789/787480/remote/systemdata ]]"
check "  ... Windows drive unchanged" "[[ '$b' == \"\$(drive_sum)\" ]]"
RD --saves-only --apply
check "  ... second run copies nothing" "grep -E '^ +│ 0 +┆ [1-9]' $W/out >/dev/null"
dsetup; RD --only "Of Orcs And Men" --path 'of orcs and men=C:\Users\alex\AppData\Local\Hidden' --apply; rc=$?
check "--path: files from there are copied to the same place in the prefix" "[[ $rc == 0 && -f $C/216910/pfx/$U/AppData/Local/Hidden/h.sav ]]"
dsetup; RD --path 'Of Orcs And Men=../x' --apply; rc=$?
check "--path that leaves the drive is refused" "[[ $rc == 1 && \$(cat $OO/s.sav) == old ]] && grep -q 'not a path on the Windows drive' $W/out"
dsetup; DS="$WD/Users/alex/Documents/My Games/Sherlock Holmes - Crimes and Punishments/SH7Game"; mkdir -p "$DS"; echo stale > "$DS/1.sav"; RD --only "Sherlock Holmes: Crimes & Punishments" --apply
check "a save in Documents and another one in OneDrive: none is copied, reported" "[[ ! -e '$C/241260/pfx/$U/Documents/my games/Sherlock Holmes - Crimes and Punishments/SH7Game/1.sav' ]] && grep -q 'several different files' $W/out"
dsetup; mkdir "$WD/Users/Robin"; RD; rc=$?
check "several Windows users: asks for --user" "[[ $rc == 1 ]] && grep -q -- '--user: Robin, alex' $W/out"
RD --user ALEX; rc=$?
check "  ... --user in any case works" "[[ $rc == 0 ]] && grep -q 'OOAM/s.sav' $W/out"
"$BIN" restore-drive "$W/bk" --manifest "$W/manifest.yaml" > "$W/out" 2>&1; rc=$?
check "not a Windows drive: says so" "[[ $rc == 1 ]] && grep -q 'no readable Users folder' $W/out"
dsetup; rm -rf "$WD/Users/alex/AppData/Roaming/OOAM"; mkdir -p "$W/elsewhere"; echo x > "$W/elsewhere/s.sav"; ln -s "$W/elsewhere" "$WD/Users/alex/AppData/Roaming/OOAM"; RD --only "Of Orcs And Men"
check "links on the drive are not followed" "grep -q 'no saves found on the drive' $W/out"

# ================= cloud-check =================
section "cloud-check"
CC() { "$BIN" cloud-check "$W/bk" --manifest "$W/manifest.yaml" "$@" > "$W/out" 2>&1; }
rc_list() { mkdir -p "$ST/userdata/123456789/216910"; printf '"216910"\n{\n "ChangeNumber" "1"\n "%%WinAppDataRoaming%%OOAM/s.sav" { "size" "4" "sha" "%s" }\n}\n' "$1" > "$ST/userdata/123456789/216910/remotecache.vdf"; }
rsetup; rc_list "$(sha1sum "$W/bk/Of Orcs And Men/drive-C/Users/alex/AppData/Roaming/OOAM/s.sav" | cut -c1-40)"; b=$(cd "$W" && find steam lib2 bk -printf '%p|%s|%T@\n' | sort | md5sum); CC; rc=$?
check "cloud-check: same file - restore probably not needed" "[[ $rc == 0 ]] && grep -q 'all 1 file(s) match' $W/out"
check "  ... games without a list say so" "grep -q 'no list of cloud files' $W/out"
check "  ... nothing changed on disk" "[[ '$b' == \"\$(cd $W && find steam lib2 bk -printf '%p|%s|%T@\n' | sort | md5sum)\" ]]"
rc_list 1111111111111111111111111111111111111111; CC --only "of orcs and men"
check "cloud-check: different file - reported, sync first" "grep -q 'differs' $W/out && grep -q 'steam://nav/games/details/216910' $W/out && ! grep -q 'probably not needed' $W/out"
rc_list 0000000000000000000000000000000000000000; CC --only "Of Orcs And Men"
check "cloud-check: no hash in the list - not called the same" "grep -q 'not comparable' $W/out && ! grep -q 'probably not needed' $W/out"
rsetup; rc_list "$(sha1sum "$W/bk/Of Orcs And Men/drive-C/Users/alex/AppData/Roaming/OOAM/s.sav" | cut -c1-40)"
sed -i 's/  - name: "."/  - name: "backup-1.zip"/' "$W/bk/Of Orcs And Men/mapping.yaml"; CC --only "Of Orcs And Men"; rc=$?
check "cloud-check: zip backup says so once, not file by file" "[[ $rc == 1 ]] && grep -q 'zip backups are not supported' $W/out && ! grep -q 'missing or unsafe' $W/out"

# ================= migrate =================
section "migrate"
wapp() { printf '"AppState"\n{\n "appid" "%s"\n "name" "%s"\n "installdir" "%s"\n "StateFlags" "%s"\n "SizeOnDisk" "2000"\n}\n' "$1" "$2" "$3" "${4:-4}" > "$GS/appmanifest_$1.acf"; }
msetup() {
  setup; WG="$W/win games"; rm -rf "$WG"; GS="$WG/Games/Steam/steamapps"; mkdir -p "$GS/common/Alpha Game/data" "$GS/common/Alpha Game/empty" "$GS/common/Beta" "$WG/Windows"
  wapp 500001 "Alpha Game" "Alpha Game"; wapp 500002 Beta Beta; wapp 500003 "Beta Episode" Beta
  echo exe > "$GS/common/Alpha Game/a.exe"; head -c 3000000 /dev/zero | tr '\0' x > "$GS/common/Alpha Game/data/big.pak"; echo b > "$GS/common/Beta/b.exe"; touch -d '2020-02-02 02:02:02' "$GS/common/Alpha Game/a.exe"
  LC="$L2/steamapps/common"
}
MG() { "$BIN" migrate "$WG" "$@" > "$W/out" 2>&1; }
msum() { (cd "$WG" && find . -printf '%p|%s|%T@|%m\n' | sort | md5sum); }
msetup; b=$(msum); MG; rc=$?
check "without App IDs: lists the games, changes nothing" "[[ $rc == 0 && ! -e '$LC/Alpha Game' ]] && grep -q '500001 ┆ Alpha Game.*can be copied' $W/out"
MG 500001; rc=$?
check "several libraries: asks for --to" "[[ $rc == 1 ]] && grep -q -- '--to' $W/out"
MG 500001 --to "$L2"; rc=$?
check "dry run: exit 0, nothing copied" "[[ $rc == 0 && ! -e '$LC/Alpha Game' && ! -e '$LC/Alpha Game.nisse-copying' ]] && grep -q 'would be copied' $W/out"
MG 500001 --to "$L2" --apply; rc=$?
check "apply: files, empty folder, times and manifest are there" "[[ $rc == 0 && -d '$LC/Alpha Game/empty' && -f $L2/steamapps/appmanifest_500001.acf && ! -e '$LC/Alpha Game.nisse-copying' ]] && diff -r '$GS/common/Alpha Game' '$LC/Alpha Game' && [[ \$(stat -c %Y '$LC/Alpha Game/a.exe') == \$(stat -c %Y '$GS/common/Alpha Game/a.exe') ]]"
check "  ... shows the Verify command; Windows drive unchanged" "grep -q 'steam://validate/500001' $W/out && [[ '$b' == \"\$(msum)\" ]]"
MG 500001 --to "$L2" --apply; rc=$?
check "  ... second run: already on Linux" "[[ $rc == 0 ]] && grep -q 'already on Linux' $W/out"
msetup; MG 500002 500003 --to "$L2" --apply; rc=$?
check "two games share a folder: copied once, both added" "[[ $rc == 0 && -f $LC/Beta/b.exe && -f $L2/steamapps/appmanifest_500002.acf && -f $L2/steamapps/appmanifest_500003.acf ]]"
msetup; GS2="$WG/Other/steamapps"; mkdir -p "$GS2/common/Beta"; echo other > "$GS2/common/Beta/only-here"; sed 's/500002/500009/; s/"name" "Beta"/"name" "Beta Two"/' "$GS/appmanifest_500002.acf" > "$GS2/appmanifest_500009.acf"; MG 500002 500009 --to "$L2" --apply; rc=$?
check "same folder name in another Windows library: not taken for the same folder" "[[ $rc == 1 && \$(ls $L2/steamapps/appmanifest_50000[29].acf | wc -l) == 1 ]] && grep -q 'folder of the same name' $W/out"
msetup; GS2="$WG/Aaa/steamapps"; mkdir -p "$GS2"; cp "$GS/appmanifest_500002.acf" "$GS2/"; MG 500002 --to "$L2" --apply; rc=$?
check "leftover manifest in another Windows library doesn't hide the game" "[[ $rc == 0 && -f $LC/Beta/b.exe ]]"
msetup; mkdir -p "$LC/Beta"; echo mine > "$LC/Beta/b.exe"; MG 500002 500003 --to "$L2" --apply; rc=$?
check "a different folder is already there: untouched, not added (nor the game sharing it)" "[[ $rc == 1 && \$(cat $LC/Beta/b.exe) == mine && ! -e $L2/steamapps/appmanifest_500002.acf && ! -e $L2/steamapps/appmanifest_500003.acf ]]"
msetup; cp -a "$GS/common/Beta" "$LC/Beta"; MG 500002 --to "$L2" --apply; rc=$?
check "the same folder is already there: compared and added" "[[ $rc == 0 && -f $L2/steamapps/appmanifest_500002.acf ]]"
msetup; mkdir -p "$LC/Alpha Game.nisse-copying/data"; cp -a "$GS/common/Alpha Game/a.exe" "$LC/Alpha Game.nisse-copying/"; head -c 3000000 /dev/zero > "$LC/Alpha Game.nisse-copying/data/big.pak"; touch -r "$GS/common/Alpha Game/data/big.pak" "$LC/Alpha Game.nisse-copying/data/big.pak"; MG 500001 --to "$L2" --apply; rc=$?
check "damaged unfinished copy (same size and time): noticed, not added to Steam" "[[ $rc == 1 && ! -e '$LC/Alpha Game' && ! -e $L2/steamapps/appmanifest_500001.acf ]] && grep -q 'match' $W/out"
MG 500001 --to "$L2" --apply; rc=$?
check "  ... run again: copied again and added" "[[ $rc == 0 ]] && diff -r '$GS/common/Alpha Game' '$LC/Alpha Game' && [[ -f $L2/steamapps/appmanifest_500001.acf ]]"
msetup; head -c 600000000 /dev/zero > "$GS/common/Alpha Game/data/huge.pak"; timeout --preserve-status -s INT 0.2 "$BIN" migrate "$WG" 500001 --to "$L2" --apply > "$W/out" 2>&1; rc=$?
check "Ctrl+C: exit 130, not added to Steam, unfinished copy kept" "[[ $rc == 130 && ! -e '$LC/Alpha Game' && -d '$LC/Alpha Game.nisse-copying' && ! -e $L2/steamapps/appmanifest_500001.acf ]] && grep -q 'stopped safely' $W/out"
MG 500001 --to "$L2" --apply; rc=$?
check "  ... run again: finishes" "[[ $rc == 0 && ! -e '$LC/Alpha Game.nisse-copying' ]] && diff -r '$GS/common/Alpha Game' '$LC/Alpha Game'"
msetup; truncate -s 900T "$GS/common/Beta/huge" 2>/dev/null || truncate -s 8T "$GS/common/Beta/huge"; MG 500002 --to "$L2" --apply; rc=$?
check "not enough space: says so, nothing copied" "[[ $rc == 1 && ! -e $LC/Beta.nisse-copying ]] && grep -q 'not enough space' $W/out"
msetup; ln -s /etc "$GS/common/Beta/link"; MG 500002 --to "$L2" --apply; rc=$?
check "links in a game folder are not followed" "[[ $rc == 1 && ! -e $LC/Beta ]] && grep -q 'is a link' $W/out"
msetup; wapp 500004 Evil '../../x'; MG 500004 --to "$L2" --apply; rc=$?
check "folder name that leaves the library is refused" "[[ $rc == 1 ]] && grep -q 'not on the Windows drive' $W/out"
msetup; wapp 500002 Beta Beta 1026; MG 500002 --to "$L2" --apply; rc=$?
check "update was pending on Windows: warned" "[[ $rc == 0 ]] && grep -q 'had not finished' $W/out"
msetup; cp /bin/sleep "$W/fake/steam"; "$W/fake/steam" 30 & pid=$!; sleep 0.2; MG 500002 --to "$L2" --apply; rc=$?; kill $pid; wait $pid 2>/dev/null
check "Steam is running: refused" "[[ $rc == 1 && ! -e $LC/Beta ]] && grep -q 'Steam is running' $W/out"
msetup; MG 500002 --to "$W/elsewhere" --apply; rc=$?
check "--to must be one of Steam's libraries" "[[ $rc == 1 ]] && grep -q 'not one of Steam' $W/out"
# games with a Linux version (made-up app data): Proton chosen in Steam so the Windows version stays
CF="$ST/config/config.vdf"; tool() { grep -A2 "\"$1\"" "$CF" | grep -o 'proton_experimental\|GE-Proton11-11' | head -1; }
msetup; c=$(md5sum < "$CF"); MG 500001 500002 --to "$L2"; rc=$?
check "Linux version: dry run says Proton would be chosen, settings unchanged" "[[ $rc == 0 && \"\$(md5sum < $CF)\" == '$c' ]] && grep -q 'run this Windows version with Proton Experimental' $W/out && [[ \$(grep -c 'has a Linux version' $W/out) == 1 ]]"
MG 500001 500002 500003 --to "$L2" --apply; rc=$?
check "  ... apply: chosen for both games that have one, old settings kept" "[[ $rc == 0 && \$(tool 500001) == proton_experimental && \$(tool 500003) == proton_experimental && -z \$(tool 500002) ]] && ls $ST/config/config.vdf.before-nisse-* && grep -q 'Steam set to run 2 game(s) with Proton Experimental' $W/out && grep -q '\"999001\"' $CF"
id=$(grep -l tool_chosen "$HOME/.local/state/nisse/runs/"*migrate* | tail -1); id=$(basename "$id"); "$BIN" history "${id%.jsonl}" > "$W/out" 2>&1
check "  ... history shows it" "grep -q 'Alpha Game: Steam set to run it with Proton Experimental' $W/out"
msetup; wapp 500005 Gate Gate; mkdir "$GS/common/Gate"; echo g > "$GS/common/Gate/g.exe"; MG 500005 --to "$L2" --apply; rc=$?
check "a Linux version that Steam's list of systems leaves out: Proton chosen too" "[[ $rc == 0 && \$(tool 500005) == proton_experimental ]]"
msetup; MG 500001 --to "$L2" --linux-version 500001; rc=$?
check "--linux-version: dry run says what Steam downloads" "[[ $rc == 0 ]] && grep -q 'Linux version chosen: Steam downloads it .*at most 5.0M' $W/out"
c=$(md5sum < "$CF"); MG 500001 --to "$L2" --linux-version 500001 --apply; rc=$?
check "  ... apply: nothing chosen in Steam" "[[ $rc == 0 && \"\$(md5sum < $CF)\" == '$c' ]] && ! ls $ST/config/config.vdf.before-nisse-* 2>/dev/null"
msetup; sed -i 's/"999001"/"500001"/' "$CF"; c=$(md5sum < "$CF"); MG 500001 --to "$L2" --apply; rc=$?
check "a choice made in Steam before is kept" "[[ $rc == 0 && \"\$(md5sum < $CF)\" == '$c' ]] && grep -q 'already set to run it with Proton Experimental' $W/out"
msetup; rm -r "$L2/steamapps/common/Proton - Experimental"; c=$(md5sum < "$CF"); MG 500001 --to "$L2" --apply; rc=$?
check "no Proton installed: warned, settings unchanged" "[[ $rc == 0 && \"\$(md5sum < $CF)\" == '$c' ]] && grep -q 'no Proton is installed' $W/out"
msetup; rm -r "$ST/appcache/appinfo"; cp "$REPO/tests/fixtures/appinfo.vdf" "$ST/appcache/"; MG 500001 500002 --to "$L2"; rc=$?
check "app data as older Steam kept it (one file): read too" "[[ $rc == 0 && \$(grep -c 'has a Linux version' $W/out) == 1 ]] && ! grep -q 'could not be read' $W/out"
msetup; rm -r "$ST/appcache/appinfo"; c=$(md5sum < "$CF"); MG 500001 --to "$L2" --apply; rc=$?
check "no app data: warned, also for the game; settings unchanged" "[[ $rc == 0 && \"\$(md5sum < $CF)\" == '$c' ]] && grep -q \"app data .* could not be read\" $W/out && grep -q 'If it has a Linux version, Steam will switch' $W/out"
msetup; wapp 500009 Newgame Newgame; mkdir "$GS/common/Newgame"; echo n > "$GS/common/Newgame/n.exe"; MG 500002 500009 --to "$L2"; rc=$?
check "app data without one of the games: warned for that one only" "[[ $rc == 0 && \$(grep -c 'If it has a Linux version, Steam will switch' $W/out) == 1 ]] && ! grep -q 'app data .* could not be read' $W/out"
msetup; printf 'broken {' > "$CF"; MG 500001 --to "$L2" --apply; rc=$?
check "Steam's settings unreadable: copied, said, file unchanged" "[[ $rc == 1 && -f $L2/steamapps/appmanifest_500001.acf && \$(cat $CF) == 'broken {' ]] && grep -q 'could not be read as Steam' $W/out && grep -q 'Properties > Compatibility' $W/out"
"$BIN" migrate "$L2" 210970 --to "$L2" --apply > "$W/out" 2>&1; rc=$?
check "drive and target in the same place: refused" "[[ $rc == 1 ]] && grep -q 'same place' $W/out"

# ================= history =================
section "history"
HS() { "$BIN" history "$@" > "$W/out" 2>&1; }
RUNS="$HOME/.local/state/nisse/runs"; last_run() { ls "$RUNS" | grep -- "$1" | tail -1; }
rm -rf "$RUNS"; HS; rc=$?
check "history: nothing yet" "[[ $rc == 0 ]] && grep -q 'nothing yet' $W/out"
rsetup; R; msetup; MG 500002 --to "$L2"; rsetup; R --only "Of Orcs And Men"
check "dry runs leave no log" "[[ ! -e $RUNS ]]"
rsetup; CHATTR_OK=1 R --only "Of Orcs And Men" "The Witness" --create-prefix --proton "$W/otherproton" --apply
check "restore with a new prefix: one log with saves, kept file and prefix" "[[ \$(ls $RUNS | wc -l) == 1 ]] && python3 -c 'import json,sys; L=[json.loads(l) for l in open(sys.argv[1])]; assert L[0][\"command\"]==\"restore\" and L[-1][\"exit_code\"]==0; c=[l[\"change\"] for l in L[1:-1]]; assert sorted(c)==[\"prefix_created\",\"save_copied\",\"save_copied\"], c; k=[l for l in L if l.get(\"kept\")]; assert len(k)==1 and k[0][\"kept\"].endswith(\".before-ludusavi\") and len(k[0][\"sha1\"])==40' $RUNS/\$(last_run restore)"
check "  ... the hash is that of the restored file" "grep -q \$(sha1sum $OO/s.sav | cut -c1-40) $RUNS/\$(last_run restore)"
check "  ... only the user can read it" "[[ \$(stat -c %a $RUNS) == 700 && \$(stat -c %a $RUNS/\$(last_run restore)) == 600 ]]"
HS; check "  ... listed by history" "grep -q 'restore .*2 save(s), 1 replaced.*1 prefix(es) created.*done' $W/out"
id=$(last_run restore); HS "${id%.jsonl}"; check "  ... with details" "grep -q 'save restored to' $W/out && grep -q 'kept: .*before-ludusavi' $W/out && grep -q 'prefix created at' $W/out"
HS nope; rc=$?; check "unknown run: says so" "[[ $rc == 1 ]] && grep -q \"no run 'nope'\" $W/out"
msetup; MG 500002 --to "$L2" --apply; oom; CHATTR_OK=1 X 216910 --apply; HS
check "migrate and casefold are logged" "grep -q '1 game(s) copied' $W/out && grep -q '1 prefix(es) made case-insensitive' $W/out"
setup; mkdir -p "$C/210970/pfx/drive_c"; CHATTR_OK=1 UMU_FAIL=1 "$BIN" prefix create 210970 --proton "$W/otherproton" --move-existing > "$W/out" 2>&1; HS
check "failed prefix creation is logged with where it was moved" "grep -q 'left from failed prefix creation.*with problems' $W/out"
rsetup; rm -rf "$RUNS"; mkdir -p "$(dirname "$RUNS")"; touch "$RUNS"; R --only "Of Orcs And Men" --apply; rc=$?; rm -f "$RUNS"
check "log can't be written: warned once, restore still works" "[[ $rc == 0 && \$(cat $OO/s.sav) == new && \$(grep -c 'run log could not be written' $W/out) == 1 ]]"

# ================= undo =================
section "undo"
UN() { "$BIN" undo "$@" > "$W/out" 2>&1; }
usetup() { rsetup; rm -rf "$RUNS"; R --only "Of Orcs And Men" "Phoenix Wright: Ace Attorney Trilogy" --apply; id=$(last_run restore); id="${id%.jsonl}"; PWS="$ST/userdata/123456789/787480/remote/systemdata"; }
usetup; b=$(cd "$W" && find steam lib2 -printf '%p|%s|%T@\n' | sort | md5sum); UN "$id"; rc=$?
check "dry run: shows what it would do, changes nothing, no log" "[[ $rc == 0 && '$b' == \"\$(cd $W && find steam lib2 -printf '%p|%s|%T@\n' | sort | md5sum)\" && \$(ls $RUNS | wc -l) == 1 ]] && grep -q 'Would undo: 2' $W/out"
UN "$id" --apply; rc=$?
check "apply: older save back, restored one set aside, new file set aside" "[[ $rc == 0 && \$(cat $OO/s.sav) == old && \$(cat $OO/s.sav.undone-*) == new && ! -e $OO/s.sav.before-ludusavi && ! -e $PWS && \$(cat $PWS.undone-*) == pw ]]"
UN "$id" --apply; rc=$?
check "  ... again: already undone, nothing changes" "[[ $rc == 0 && \$(cat $OO/s.sav) == old && \$(ls $OO | wc -l) == 2 ]] && grep -q 'already undone' $W/out"
HS; check "  ... history lists the undo" "grep -q 'undo .*2 save(s) undone.*done' $W/out"
usetup; echo played > "$OO/s.sav"; UN "$id" --apply; rc=$?
check "played since: that save is left alone, the other is undone" "[[ $rc == 1 && \$(cat $OO/s.sav) == played && \$(cat $OO/s.sav.before-ludusavi) == old && ! -e $PWS ]] && grep -q 'changed since the restore' $W/out"
usetup; rm "$OO/s.sav.before-ludusavi"; UN "$id" --apply; rc=$?
check "kept file is missing: restored save stays" "[[ $rc == 1 && \$(cat $OO/s.sav) == new ]] && grep -q 'kept older file is missing' $W/out"
usetup; id1=$id; echo newer > "$W/bk/Of Orcs And Men/drive-C/Users/alex/AppData/Roaming/OOAM/s.sav"; sleep 1.1; R --only "Of Orcs And Men" --apply; id2=$(last_run restore); id2="${id2%.jsonl}"
UN "$id1" --apply; check "two restores: the older one can't be undone first" "[[ \$(cat $OO/s.sav) == newer ]]"
UN "$id2" --apply; UN "$id1" --apply; check "  ... newest first, then the older one: back to the start" "[[ \$(cat $OO/s.sav) == old ]]"
rsetup; rm -rf "$RUNS"; backup "Orcs Again" "C:/Users/alex/AppData/Roaming/OOAM/s.sav" second ""; echo '"Orcs Again": {files: {"<winAppData>/OOAM": {tags: [save]}}, steam: {id: 216910}}' >> "$W/manifest.yaml"; R --only "Of Orcs And Men" "Orcs Again" --apply; id=$(last_run restore); id="${id%.jsonl}"
# as if an undo had been stopped after the newer of the two changes to this file
mv "$OO/s.sav" "$OO/s.sav.undone-x"; mv "$OO/s.sav.before-ludusavi-2" "$OO/s.sav"
printf '{"version":1,"nisse":"0","command":"undo","started":"2026-01-01T00:00:00+00:00"}\n{"change":"save_undone","run":"%s","game":"Orcs Again","appid":216910,"file":"%s","aside":null,"back":"%s"}\n' "$id" "$OO/s.sav" "$OO/s.sav.before-ludusavi-2" > "$RUNS/20260101-000000-undo.jsonl"
UN "$id" --apply
check "one run changed a file twice, undo was stopped in between: it continues" "[[ \$(cat $OO/s.sav) == old ]]"
usetup; chmod 555 "$OO"; UN "$id" --apply; rc=$?; chmod 755 "$OO"
check "can't rename: nothing changed for that save, exit 1" "[[ $rc == 1 && \$(cat $OO/s.sav) == new && \$(cat $OO/s.sav.before-ludusavi) == old ]]"
usetup; sed -i 's#"kept":"[^"]*before-ludusavi"#"kept":"/etc/passwd"#' "$RUNS/$id.jsonl"; UN "$id" --apply; rc=$?
check "log with a path that doesn't belong there: left alone" "[[ $rc == 1 && \$(cat $OO/s.sav) == new ]] && grep -q 'fit together' $W/out"
usetup; cp /bin/sleep "$W/fake/steam"; "$W/fake/steam" 30 & pid=$!; sleep 0.2; UN "$id" --apply; rc=$?; kill $pid; wait $pid 2>/dev/null
check "Steam is running: refused" "[[ $rc == 1 && \$(cat $OO/s.sav) == new ]] && grep -q 'Steam is running' $W/out"
fsetup() { setup; rm -rf "$RUNS"; mkdir -p "$C/210970/pfx/drive_c"; echo mine > "$C/210970/pfx/drive_c/save.dat"; CHATTR_OK=1 P --move-existing; id=$(last_run prefix-create); id="${id%.jsonl}"; echo since > "$C/210970/pfx/drive_c/since.dat"; }
fsetup; UN "$id" --apply; rc=$?
check "new prefix: without --folders nothing changes" "[[ $rc == 0 && -e $C/210970/pfx/drive_c/since.dat ]] && grep -q 'restored no saves' $W/out"
b=$(cd "$W" && find steam lib2 -printf '%p|%s|%T@\n' | sort | md5sum); UN "$id" --folders; rc=$?
check "  ... --folders, dry run: says what it would do, changes nothing" "[[ $rc == 0 && '$b' == \"\$(cd $W && find steam lib2 -printf '%p|%s|%T@\n' | sort | md5sum)\" ]] && grep -q 'older folder goes back' $W/out && grep -q 'Would undo: 1' $W/out"
UN "$id" --folders --apply; rc=$?
check "  ... --apply: old prefix back, new one set aside with everything in it" "[[ $rc == 0 && \$(cat $C/210970/pfx/drive_c/save.dat) == mine && \$(cat $C/210970.undone-*/pfx/drive_c/since.dat) == since ]] && ! ls -d $C/210970.before-umu-* >/dev/null 2>&1"
UN "$id" --folders --apply; rc=$?
check "  ... again: already undone" "[[ $rc == 0 && \$(cat $C/210970/pfx/drive_c/save.dat) == mine && \$(ls -d $C/210970.undone-* | wc -l) == 1 ]] && grep -q 'already undone' $W/out"
HS; check "  ... history lists it" "grep -q 'undo .*1 folder(s) put back.*done' $W/out"
"$BIN" doctor > "$W/out" 2>&1; check "  ... doctor calls the set-aside one a safety copy" "grep -A3 'safety cop' $W/out | grep -q '210970.undone-'"
fsetup; id1=$id; sleep 1.1; CHATTR_OK=1 P --move-existing; id2=$(last_run prefix-create); id2="${id2%.jsonl}"; UN "$id1" --folders --apply; rc=$?
check "two new prefixes: the older run can't be undone first" "[[ $rc == 1 && ! -e $C/210970/pfx/drive_c/save.dat ]] && grep -q \"undo that one first: $id2\" $W/out"
UN "$id2" --folders --apply; check "  ... newest first: the one before it is back" "[[ -e $C/210970/pfx/drive_c/since.dat ]]"
UN "$id1" --folders --apply; check "  ... then the older one: back to the start" "[[ \$(cat $C/210970/pfx/drive_c/save.dat) == mine ]]"
fsetup; cp /bin/sleep "$W/fake/wineserver"; "$W/fake/wineserver" 30 & pid=$!; sleep 0.2; UN "$id" --folders --apply; rc=$?; kill $pid; wait $pid 2>/dev/null
check "a game is running: refused" "[[ $rc == 1 && -e $C/210970/pfx/drive_c/since.dat ]] && grep -q wineserver $W/out"
fsetup; chmod 555 "$C"; UN "$id" --folders --apply; rc=$?; chmod 755 "$C"
check "can't rename folders: nothing changed, exit 1" "[[ $rc == 1 && -e $C/210970/pfx/drive_c/since.dat ]] && ls -d $C/210970.before-umu-* >/dev/null"
UN nope; rc=$?; check "unknown run: says so" "[[ $rc == 1 ]] && grep -q \"no run 'nope'\" $W/out"

# ================= doctor =================
section "doctor"
setup; mkdir -p "$C/210970.before-umu-20261028-003746/pfx"; "$BIN" doctor > "$W/out" 2>&1; rc=$?
check "doctor: exit 0, lists prefixes and leftover folders" "[[ $rc == 0 ]] && grep -q '107100' $W/out && grep -q 'before-umu-20261028-003746' $W/out && grep -q 'pfx is a symlink' $W/out"

D() { "$BIN" doctor > "$W/out" 2>&1; }
DT=20261028-003746
setup; mkdir -p "$C/210970.before-umu-$DT" "$C/1034860/pfx/drive_c.no-casefold-$DT" "$C/1034860/pfx/drive_c.casefold-new-$DT"; D
check "doctor: original missing - copies listed as the ONLY copy, with commands to put them back" "grep -q '3 folder(s) may be the ONLY copy' $W/out && grep -qF 'mv -T $C/210970.before-umu-$DT $C/210970' $W/out && grep -qF 'mv -T $C/1034860/pfx/drive_c.no-casefold-$DT $C/1034860/pfx/drive_c' $W/out && ! grep -qi 'delete each\|safe to delete' $W/out"
mkdir -p "$C/210970/pfx/drive_c" "$C/1034860/pfx/drive_c" "$C/210970.failed-umu-$DT"; D
check "  ... original there: 2 safety copies and 2 that are safe to delete, listed apart" "grep -q '2 safety copy' $W/out && grep -q '2 failed attempt' $W/out && ! grep -q 'ONLY copy' $W/out"
setup; L3="$W/lib 3"; mkdir -p "$L3/steamapps/compatdata/5.before-umu-$DT"
printf '"libraryfolders"\n{\n "0" { "path" "%s" }\n "1" { "path" "%s" }\n "2" { "path" "%s" }\n "3" { "path" "/nonexistent/drive" }\n}\n' "$ST" "$L2" "$L3" > "$ST/steamapps/libraryfolders.vdf"; D
check "doctor: paths with spaces are quoted" "grep -qF \"'$L3/steamapps/compatdata/5.before-umu-$DT'\" '$W/out'"
check "doctor: library that isn't there is listed" "grep -A1 '/nonexistent/drive' $W/out | grep -q 'not mounted'"
rm -rf "$L3"
setup; chmod 000 "$C"; D; rc=$?; chmod 755 "$C"
check "doctor: unreadable library is reported, not skipped" "[[ $rc == 0 ]] && grep -q 'could not read steamapps/compatdata' $W/out"
setup nosib; D
check "doctor: no casefold yet is not called unsupported" "grep -q 'no prefix here has casefold' $W/out && ! grep -q 'on this filesystem' $W/out"
mkdir -p "$W/notools"; ln -sf "$W/bin/umu-run" "$W/notools/umu-run"
setup; PATH="$W/notools" "$BIN" doctor > "$W/out" 2>&1
check "doctor: lsattr missing - casefold is unknown, not 'no'" "grep -q 'chattr and lsattr not found' $W/out && grep -q 'casefold unknown' $W/out && grep '107100' $W/out | grep -q '┆ ?'"
setup; mkdir -p "$C/107100/pfx/drive_c/users/steamuser"; NOINHERIT=1 D
check "doctor: users/steamuser without casefold shows as partly" "grep '107100' $W/out | grep -q 'partly'"
setup; mkdir -p "$ST/steamapps/compatdata/413150/pfx/drive_c" "$C/3221225472/pfx" "$C/241260/pfx/drive_c"; : > "$C/241260/version"; touch "$C/555"; D
check "doctor: prefix in a library the game isn't in is marked" "grep '413150' $W/out | grep -qF 'not used: the game is in'"
check "doctor: labels (non-Steam game, no version, plain file)" "grep '3221225472' $W/out | grep -q 'non-Steam game?' && grep '241260' $W/out | grep -q 'not recorded' && ! grep -q '│ 555' $W/out && ! grep -q 'never started' $W/out"
setup; mkdir -p "$C/210970/pfx/drive_c" "$C/210970/pfx/drive_c.no-casefold-$DT" "$C/241260/pfx/drive_c"
for c in "" --no-color; do
  env -u NO_COLOR TERM=xterm-256color script -qec "stty cols 70 rows 40; '$BIN' $c doctor" /dev/null > "$W/out"
  colored=$(grep -c $'\e\\[' "$W/out")
  widths=$(sed 's/\x1b\[[0-9;]*m//g' "$W/out" | tr -d '\r' | grep '[│╭╰╞]' | python3 -c 'import sys; print(sorted({len(l.rstrip("\n")) for l in sys.stdin.buffer.read().decode().splitlines()}))')
  check "doctor: table fits a 70-column terminal and lines up (${c:-colors on})" "[[ '$widths' =~ ^\[([0-9]+)\]\$ && \${BASH_REMATCH[1]} -le 70 ]] && if [[ -z '$c' ]]; then [[ $colored -gt 0 ]]; else [[ $colored == 0 ]]; fi"
done
setup; "$BIN" doctor 2> "$W/err" | true
check "doctor: closed pipe is no crash" "! grep -q panicked $W/err"

# ================= parity with the Python reference (optional) =================
section "parity with ludusavi-to-proton v6 (Python reference)"
MAN=""
for m in "${NISSE_MANIFEST:-}" "$REAL_HOME/.config/ludusavi/manifest.yaml"; do [[ -n "$m" && -f "$m" ]] && { MAN="$m"; break; }; done 2>/dev/null
if ! python3 -c 'import yaml' 2>/dev/null; then
  echo "  skipped: python3 with PyYAML not installed"
elif [[ -z "$MAN" ]]; then
  echo "  skipped: no Ludusavi manifest (set NISSE_MANIFEST=/path/to/manifest.yaml)"
else
  pv() {  # prepare v5 fixture copy in $W/pv
    rm -rf "$W/pv"; cp -a "$HERE/parity-v5" "$W/pv"
    sed -i "s#@ROOT@#$W/pv#g" "$W/pv/home/.local/share/Steam/steamapps/libraryfolders.vdf"
  }
  tree() { (cd "$W/pv" && find home lib2 -type f ! -name libraryfolders.vdf -printf '%P|%s|%T@\n' | sort | md5sum); }
  for mode in "" "--apply" "--saves-only" "--saves-only --apply"; do
    # shellcheck disable=SC2086
    pv; (unset STEAM_ROOT; HOME="$W/pv/home" python3 "$REPO/tests/reference/ludusavi-to-proton-v6.py" "$W/pv/bk" --manifest "$MAN" $mode >/dev/null 2>&1); a=$(tree)
    # shellcheck disable=SC2086
    pv; (unset STEAM_ROOT; HOME="$W/pv/home" XDG_STATE_HOME="$W/pv/state" "$BIN" restore "$W/pv/bk" --manifest "$MAN" $mode >/dev/null 2>&1); b=$(tree)
    check "same resulting files as Python v6: restore ${mode:-(dry run)}" "[[ '$a' == '$b' ]]"
  done
fi

printf '\n\e[1m%d passed, %d failed\e[0m\n' "$PASS" "$FAIL"
(( FAIL == 0 ))
