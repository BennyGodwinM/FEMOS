#!/usr/bin/env bash
# Regenerates the window pictures in dist/shots with the built executable.
# A throwaway settings file name keeps the user's real settings out of it.
set -u
cd "$(dirname "$0")/.."
exe=target/debug/stressfield.exe
out=dist/shots
none="$out/no-settings.json"
mkdir -p "$out"
shot() {
    name=$1
    shift
    if "$exe" --demo --settings "$none" "$@" --shot "$out/$name.png"; then
        echo "ok   $name"
    else
        echo "FAIL $name"
    fi
}
shot dark
shot light --theme light
shot menu-file --show menu:file
shot menu-model --show menu:model
shot prefs-appearance --show prefs:appearance
shot prefs-solvers --show prefs:solvers
shot select-material --show select:material:1
shot select-laminate --show select:property:3
shot about --show about
