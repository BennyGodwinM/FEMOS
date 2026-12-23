// stressfield-api: 1.1
// Stops part way, so the pane marks the failing line.
let nodes = model.count("node");
print(`The model has ${nodes} nodes.`);
let last = model.get("node", 99999);
print(last);
