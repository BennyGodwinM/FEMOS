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
shot prefs-safety --show prefs:safety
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
# Post-processing and entity editors.
plate=fixtures/plate_cantilever/plate_cantilever_static.bdf
f06=fixtures/plate_cantilever/mystran/plate_cantilever_static.F06
post() {
    name=$1
    shift
    shot "$name" "$plate" --results "$f06" "$@"
}
post post-pane --show "contour:1:T3 Translation,deform:auto,pane:post"
post post-bands --show "contour:1:Plate Top VonMises Stress,bands:8,map:femap,pane:post,view:top"
post post-anim-frame --show "contour:1:T3 Translation,pane:post,anim:4"
post post-table --show "contour:1:T3 Translation,table:results,bottom:320"
post post-summary --show "summary,bottom:420"
post post-light --theme light --show "contour:1:Plate Top VonMises Stress,deform:auto,bands:10,pane:post"
shot post-mode1 fixtures/plate_cantilever/plate_cantilever_modes.bdf \
    --results fixtures/plate_cantilever/mystran/plate_cantilever_modes.F06 \
    --show "contour:1:Total Translation,deform:auto,pane:post"
post edit-node --show select:node:21
post edit-element --show select:element:12
post edit-loadset --show select:loadset:2
shot edit-combination tools/combination-demo/combination.bdf --show select:loadcombination:10
post edit-constraintset --show select:constraintset:1
post edit-analysis --show select:analysis:1
post edit-new-element --show "add:node:1,add:node:2,draft:element"
post post-query --show "contour:1:T3 Translation,view:top,pick:node,click:0.377:0.528"
shot post-anim-sets fixtures/plate_cantilever/plate_cantilever_modes.bdf \
    --results fixtures/plate_cantilever/mystran/plate_cantilever_modes.F06 \
    --show "contour:1:Total Translation,anim-sets:3,pane:post"
post post-criteria --show "contour:1:Plate Top VonMises Stress,criteria:20,view:top,pane:post"
post post-vectors --show "vectors:principal,view:top,pane:post"
shot post-freebody fixtures/beam_cantilever/beam_cantilever.bdf \
    --results fixtures/beam_cantilever/mystran/beam_cantilever.F06 \
    --show "freebody:1-4,view:iso,pane:post"
# Strength checks.
plate=fixtures/plate_cantilever/plate_cantilever_static.bdf
f06=fixtures/plate_cantilever/mystran/plate_cantilever_static.F06
demo=tools/strength-demo
shot strength-pane $plate --results $f06 --show "checks:$demo/plate.checks.json,strength:run,strength:select:1"
shot strength-margin-contour $plate --results $f06 \
    --show "view:top,checks:$demo/plate.checks.json,strength:run,strength:select:1"
# A composite plate solved here: the check reads the solver's own ply stresses.
lam="$out/work-laminate"
mkdir -p "$lam"
cp $demo/composite_cantilever.bdf "$lam/"
shot strength-laminate-solved "$lam/composite_cantilever.bdf" --solvers solvers --analyze 1 \
    --show "view:top,checks:$demo/composite.checks.json,strength:run,strength:select:1,contour:2:Failure Index"
shot strength-edit-laminate "$lam/composite_cantilever.bdf" --solvers solvers --analyze 1 \
    --show "view:top,checks:$demo/composite.checks.json,strength:run,strength:select:1"
shot strength-calculators --show strength:calc:flexibility
shot strength-light $plate --results $f06 --theme light \
    --show "checks:$demo/plate.checks.json,strength:run,strength:select:1,strength:report:$out/strength-report.html"
# Analysis Manager and solver runs. The decks are copied, so that job folders
# are made beside the copies and not among the fixtures.
work="$out/work/test folder é"
rm -rf "$out/work"
mkdir -p "$work"
cp fixtures/plate_cantilever/plate_cantilever_static.{bdf,inp} "$work/"
shot analysis-manager "$work/plate_cantilever_static.inp" --solvers solvers --show analysis-manager:1
shot analysis-preview "$work/plate_cantilever_static.inp" --solvers solvers --show preview:1
shot analysis-log "$work/plate_cantilever_static.bdf" --solvers solvers --analyze 1 --show jobs
shot solved-mystran "$work/plate_cantilever_static.bdf" --solvers solvers --analyze 1 \
    --show "contour:1:Plate Top VonMises Stress,deform:auto"
shot solved-calculix "$work/plate_cantilever_static.inp" --solvers solvers --analyze 1 \
    --show "contour:1:Total Translation,deform:auto"
shot prefs-solvers --solvers solvers --show prefs:solvers
# Linear shells promoted for CalculiX, and where results came from.
cp fixtures/plate_pressure/plate_pressure.inp "$work/"
shot analysis-shell-option "$work/plate_pressure.inp" --solvers solvers --show analysis-manager:1
shot solved-calculix-quadratic "$work/plate_pressure.inp" --solvers solvers --analyze 1 \
    --show "contour:1:Total Translation,deform:auto,view:dimetric,pane:post"
shot post-provenance "$work/plate_pressure.inp" --solvers solvers --analyze 1 \
    --show "contour:1:T3 Translation,pane:post,table:results,bottom:260"
# Hand-built mesh.
shot mesh-toolbox --show mesh:toolbox
shot mesh-between --show "mesh:between,view:top"
shot mesh-extrude --show "mesh:extrude,view:iso"
shot mesh-merge-preview --show "mesh:merge-preview,view:top,on:nodes"
shot mesh-quality --show "mesh:quality,view:top"
shot mesh-check-free-edges --show "mesh:free-edges,view:top"
shot mesh-light --theme light --show "mesh:extrude,view:dimetric"
# Geometry and automatic meshing.
shot geom-curves --show geom:curves
shot geom-surface-hole --show geom:surface-hole
shot geom-mesh-free --show geom:mesh-free
shot geom-mesh-mapped --show geom:mesh-mapped
shot geom-size-on-curve --show geom:size-on-curve
shot geom-solved-hole --solvers solvers --show geom:solved-hole
shot geom-light --theme light --show geom:mesh-free,geom:form:mesh-surface
# Solids, tetrahedral meshing and STEP import.
shot step-import-bracket --show geom:step-bracket
shot step-import-options --show geom:step-options
shot geom-solid-extrude --show geom:solid-extrude
shot solid-tetmesh --show geom:solid-tetmesh,geom:form:mesh-solid
shot solid-tetmesh-section --show geom:solid-section
shot solid-solved --solvers solvers --show geom:solid-solved
shot solid-light --theme light --show geom:step-bracket,geom:form:mesh-solid
# Scripting: the Script pane after a run, and while recording.
script=tools/script-demo/report.rhai
shot script-pane $plate --results $f06 --show "script:width:520,script:load:$script,script:run,pane:script"
shot script-recording --demo \
    --show "script:width:520,script:record,script:command:orient_top,script:command:style_wire,script:command:new_group,script:command:select_all_element,script:command:autoscale,pane:script"
shot script-light $plate --results $f06 --theme light \
    --show "script:width:520,script:load:$script,script:run,pane:script"
# Docking, views and toolbars. The states are built by `--show dock:<name>`
# (see app/src/dock/shot.rs).
shot dock-default $plate --results $f06
shot dock-floating $plate --results $f06 --show "dock:floating,contour:1:T3 Translation"
shot dock-autohide --show dock:autohide
shot dock-drag-guides --show dock:guides
shot views-tiled $plate --results $f06 --show dock:tiled
shot views-cascade $plate --results $f06 --show dock:cascade
shot toolbar-vertical --show dock:vertical
shot toolbar-customize --show dock:customize
shot dock-light $plate --results $f06 --theme light --show "dock:floating,contour:1:T3 Translation"
# Gmsh: meshing native geometry and CAD imported through OpenCASCADE
# (see app/src/gmsh/shot.rs). Needs solvers/gmsh.
for name in mesh-hole import-step tetmesh solved options form; do
    out_name=gmsh-$name
    shot "$out_name" --solvers solvers --show "gmsh:$name"
done
shot prefs-solvers --solvers solvers --show prefs:solvers
# Analysis types: the pictures of solved cases need the solvers folder.
shot analysis-types --show study:types
shot analysis-nonlinear --show study:nonlinear
shot analysis-function --show study:function
shot post-transient-chart --solvers solvers --show study:transient
shot post-freq-response --solvers solvers --show study:frequency
shot post-temperature --solvers solvers --show study:temperature
shot post-large-deflection --solvers solvers --show study:large
shot post-plastic --solvers solvers --show study:plastic
# Connect, Tools, Modify, Output, Group and Help (see app/src/tools/shot.rs).
shot connect-auto --show tool:connect-auto,view:iso
shot connect-fastener --show tool:connect-fastener,view:iso
shot tools-measure --show tool:tools-measure,view:top
shot tools-mass-properties --show tool:tools-mass-properties,view:iso
shot modify-project --show tool:modify-project,view:iso
shot view-color-by-property --show tool:view-color-by-property,view:iso
shot output-calculate --show "tool:output-calculate,view:iso,contour:1:In-plane magnitude"
shot output-envelope --show "tool:output-envelope,view:iso,contour:3:T3 Translation"
shot group-auto --show tool:group-auto,view:iso
shot help-about --show about
# Element formulation per analysis, the averaging choices (with the corner
# stresses of a MYSTRAN run) and "applied load versus reactions".
extra="$out/work-results"
mkdir -p "$extra"
cp fixtures/solid_block/solid_block.inp fixtures/plate_pressure/plate_pressure.inp "$extra/"
sed 's/^ *STRESS.*/STRESS(CORNER) = ALL/' \
    fixtures/plate_cantilever/plate_cantilever_static.bdf >"$extra/corner.bdf"
mystran=$(ls solvers/mystran/mystran*.exe 2>/dev/null | head -1)
if [ -n "$mystran" ]; then
    mystran=$(pwd)/$mystran
    (cd "$extra" && "$mystran" corner.bdf </dev/null >corner.log 2>&1)
fi
shot analysis-element-formulation "$extra/solid_block.inp" --solvers solvers --show analysis-manager:1
shot post-averaging-options "$plate" --results "$extra/corner.F06" \
    --show "view:top,contour:1:Plate Top X Normal Stress,corners,pane:post"
shot post-equilibrium "$extra/plate_pressure.inp" --solvers solvers --analyze 1 \
    --show "summary,bottom:520"
shot script-completion $plate --show "script:width:700,script:type:model.add_,pane:script"
shot script-api-browser $plate --show "script:width:760,script:browse:mesh,script:type:mesh.node(,pane:script"
shot script-error-marker $plate \
    --show "script:width:600,script:load:tools/script-demo/error.rhai,script:run,pane:script"
# The Nuxt UI look.
shot nuxt-main-dark
shot nuxt-main-light --theme light
shot nuxt-dialog --show analysis-manager:1
shot nuxt-preferences --show prefs:appearance
post nuxt-postprocessing --show "contour:1:Plate Top VonMises Stress,deform:auto,bands:10,pane:post"
shot nuxt-components --show components
green="$out/work/green.json"
mkdir -p "$out/work"
printf '{"appearance":{"primary":"Green"}}' >"$green"
"$exe" --demo --settings "$green" --shot "$out/nuxt-main-green.png" && echo "ok   nuxt-main-green" || echo "FAIL nuxt-main-green"
