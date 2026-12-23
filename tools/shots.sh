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
shot import-bdf fixtures/mixed/mixed_static.bdf
shot import-inp fixtures/mixed/mixed_static.inp
shot import-results fixtures/plate_cantilever/plate_cantilever_static.bdf \
    --results fixtures/plate_cantilever/mystran/plate_cantilever_static.F06 --show select:outputset:1
shot export-nastran fixtures/mixed/mixed_static.bdf --show export-nastran
shot export-calculix fixtures/mixed/mixed_static.inp --show export-calculix
shot toolbars-menu --show toolbars
shot icons-sheet --show icons
shot icons-sheet-light --theme light --show icons
shot prefs-layout --show prefs:layout
# Graphics window.
shot view-iso --show view:iso
shot view-wire --show mode:wire
shot view-top --show view:top
shot view-contour --show "contour:1:T3 Translation"
shot view-deformed --show "contour:1:T3 Translation,deform:auto"
shot view-selected --show "select:element:12,add:node:42"
shot view-labels --show "view:top,labels:nodes,labels:elements,on:nodes"
shot view-light --theme light
shot prefs-graphics --show prefs:graphics
