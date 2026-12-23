// stressfield-api: 1.0
// Report the worst displacement and stress of the open model, and show them.

let set = 1;
let tip = results.max(set, "Total Translation");
let stress = results.max(set, "Plate Top VonMises Stress");
let margin = strength.margin(stress.value, 324.0, 1.5);

print(`${model.count("node")} nodes, ${model.count("element")} elements`);
print(`Displacement ${tip.value} mm at node ${tip.id}`);
print(`Von Mises ${stress.value} MPa on element ${stress.id}`);
log.info(`Margin of safety ${margin}`);

app.view("iso");
app.contour(set, "Plate Top VonMises Stress");
app.deform(0.0);
app.select("element", stress.id);
