#!/usr/bin/env bash
# Takes the pictures of the website again, or only those you name:
#
#     nix develop -c nix/site-pictures.sh [NAME...]
#
# Each is of an invented home, never of yours. Look at them before you commit: when
# furniture moves, the steps below may point beside it.
set -euo pipefail
cd "$(dirname "$0")/.."
out=$PWD/site/pictures
mkdir -p "$out"
cargo build --release
program=$PWD/target/release/defenestrate

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# A home, and what the program may see besides.
furnish() {
  local at=$1 name
  mkdir -p "$at"/{share/applications,cache,run,home/{Documents,Music,Pictures,"Bad Ideas"}}
  chmod 700 "$at/run"
  ln -s Music "$at/home/bops"
  ln -s "Bad Ideas" "$at/home/homework"
  echo "Buy milk" >"$at/home/todo.txt"
  echo "None" >"$at/home/regrets.md"
  echo "0" >"$at/home/taxes-final-FINAL.txt"

  while IFS='|' read -r name words; do
    printf '[Desktop Entry]\nType=Application\nName=%s\nComment=%s\nExec=true\n' \
      "$name" "$words" >"$at/share/applications/$name.desktop"
  done <<'APPS'
Calculator|For sums you do not trust
Mail|Letters, mostly from machines
Music|Bops, and nothing but bops
Paint|You have always been an artist
Spreadsheet|Sums, and regrets about them
Web Browser|Forty tabs, one of them playing music
APPS

  mkdir -p "$at"/share/Trash/{files,info}
  for name in untitled.txt untitled-2.txt "novel, chapter 1.odt" résumé-old.pdf cat.png; do
    echo "Never mind" >"$at/share/Trash/files/$name"
    printf '[Trash Info]\nPath=%s\nDeletionDate=2026-12-31T12:00:00\n' \
      "$at/home/${name// /%20}" >"$at/share/Trash/info/$name.trashinfo"
  done
  : >"$at/mounts"

  cat >"$at/sky" <<'SKY'
82 known password: Pretty Fly for a Wi-Fi
55 known password: The LAN Before Time
38 known: Free Café Wi-Fi
64 known password: Work (ugh)
90 password: Get Off My LAN
71 password: Bill Wi the Science Fi
66 password: Drop It Like It's Hotspot
58 account: eduroam
52: Definitely Not a Trap
47 password: FBI Surveillance Van
44 password: Router? I Hardly Know Her
40 password: Silence of the LANs
36 password: Nacho Wi-Fi
33 password: Abraham Linksys
30: Airport Free Wi-Fi 2
27 password: 404 Not Found
24 password: Martin Router King
SKY

  cat >"$at/bashrc" <<'RC'
PS1='\e[35m\w\e[0m $ '
printf '\e[35m~\e[0m $ whoami\nsomeone with a perfectly good desktop\n\e[35m~\e[0m $ ls\n'
(cd && LC_ALL=C ls --color=always -C -w 44)
RC
}

# take NAME ROOM STEPS [ARGUMENTS...]
take() {
  local name=$1 room=$2 steps=$3 at=$tmp/$1
  shift 3
  furnish "$at"
  env -i PATH="$PATH" HOME="$at/home" USER=someone SHELL=/bin/sh LANG=C.UTF-8 \
    XDG_DATA_HOME="$at/share" XDG_DATA_DIRS="$at/home" XDG_CACHE_HOME="$at/cache" \
    XDG_CONFIG_HOME="$at/config" XDG_RUNTIME_DIR="$at/run" \
    ${FONTCONFIG_FILE:+FONTCONFIG_FILE="$FONTCONFIG_FILE"} LP_NUM_THREADS=2 \
    "$program" "$at/home/$room" --headless --no-sound --size 1600x900 --display 1200x675 --mounts "$at/mounts" \
    --terminal "foot --config=/dev/null --override=font=monospace:size=22 --override=colors-dark.background=242424 bash --rcfile $at/bashrc" \
    --do "$steps; screenshot $out/$name.png" "$@"
  echo "$name"
}

# From the entrance at home.
matches="wait 200; look 426 86; wait 60; click; wait 600"
to_the_can="look -402 -83; wait 60; key w 1500; look 350 88; wait 60; key w 500; look 0 40; wait 60"

to_the_antenna="look 387 -286; wait 50; click; roof; wait 400; key w 900; wait 50; look 0 60; wait 50; click; wait 500"

declare -A pictures=(
  [home]="windows 1; wait 900; look -180 -70; wait 500"
  [throw]="windows 1; wait 600; look -90 0; key e; wait 300; look 335 0; key w 900; look 60 0; wait 300; key q; windows 0; wait 150"
  [portal]="time 20:00; windows 1; wait 900; look 60 0; right-click; wait 900; look -40 0; wait 200"
  [bag]="windows 1; wait 900; look -90 0; key e; wait 700; copies Web Browser | 12 balloons\\nA piano\\nTwo of everything else; wait 300; key tab; wait 900; key space; wait 900; key space; wait 900; key space; wait 900"
  [antenna]="$to_the_antenna; sky on Pretty Fly for a Wi-Fi; look 0 -30; wait 7000"
  [rolodex]="wait 300; scroll -1; scroll -1; scroll -1; scroll -1; scroll -1; wait 500; right-click; wait 900; type s; wait 500"
  [trash]="time 20:00; $matches; $to_the_can; click; wait 2000; click; wait 300; key w 500; look 0 60; wait 1500"
  [camcorder]="wait 200; look -471 57; wait 100; click; wait 600; look 333 -42; right-click; wait 700; click; wait 3000"
  [desk]="wait 200; look -640 45; key t; windows 1; wait 900; key e; wait 900; key w 700; look 70 0; wait 500"
  [jump]="windows 1; wait 300; look 200 0; click; wait 900; click; wait 1200"
)
# In another room than home.
declare -A rooms=([throw]="Bad Ideas" [portal]="Bad Ideas")
declare -A extra=(
  [rolodex]=--no-terminal
  [trash]=--no-terminal
  [desk]="--no-terminal --display 1200x675 --display 1200x675"
)

wanted=("$@")
[[ $# -gt 0 ]] || wanted=("${!pictures[@]}")
for name in "${wanted[@]}"; do
  [[ -v pictures[$name] ]] || {
    echo "no picture called $name; there are: ${!pictures[*]}" >&2
    exit 1
  }
done

jobs=()
for name in "${wanted[@]}"; do
  [[ $name != antenna ]] || extra[$name]="--no-terminal --sky $tmp/$name/sky"
  # shellcheck disable=SC2086 # Several arguments in one.
  take "$name" "${rooms[$name]:-}" "${pictures[$name]}" ${extra[$name]:-} &
  jobs+=($!)
done
# All of them, also after one fails: the rest still need their homes.
failed=0
for job in "${jobs[@]}"; do wait "$job" || failed=1; done
exit "$failed"
