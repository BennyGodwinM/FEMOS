//! The reader on hand-written files of both versions.

use sf_gmsh::{read_msh, Error};

const V41: &str = "$MeshFormat
4.1 0 8
$EndMeshFormat
$PhysicalNames
1
2 7 \"skin\"
$EndPhysicalNames
$Entities
1 1 1 0
1 0 0 0 1 5
1 0 0 0 1 0 0 1 3 2 1 -2
4 0 0 0 1 1 0 1 7 1 1
$EndEntities
$Nodes
2 3 1 3
0 1 0 1
1
0 0 0
2 4 1 2
2
3
1 0 0 0.5 0.5
0 1 0 0.5 0.5
$EndNodes
$Elements
2 2 1 2
1 1 1 1
1 1 2
2 4 2 1
2 1 2 3
$EndElements
";

const V22: &str = "$MeshFormat
2.2 0 8
$EndMeshFormat
$Nodes
3
1 0 0 0
2 1 0 0
3 0 1 0
$EndNodes
$Elements
2
1 1 2 3 1 1 2
2 2 2 7 4 1 2 3
$EndElements
";

#[test]
fn version_4_1() {
    let m = read_msh(V41).unwrap();
    assert_eq!((m.version.as_str(), m.nodes.len()), ("4.1", 3));
    assert_eq!(m.nodes[&2], [1.0, 0.0, 0.0]);
    let t = &m.elements[1];
    assert_eq!((t.kind, t.entity, t.physical, t.nodes.len()), (2, 4, 7, 3));
    assert_eq!(m.elements[0].physical, 3);
    assert_eq!(m.entities[2][&4].boundary, vec![1]);
    assert_eq!(m.entities[1][&1].boundary, vec![1, 2]);
    assert_eq!(m.entities[0][&1].physical, vec![5]);
}

#[test]
fn version_2_2_gives_the_same_mesh() {
    let (a, b) = (read_msh(V41).unwrap(), read_msh(V22).unwrap());
    assert_eq!(a.nodes, b.nodes);
    for (x, y) in a.elements.iter().zip(&b.elements) {
        assert_eq!(
            (x.tag, x.kind, x.entity, x.physical, &x.nodes),
            (y.tag, y.kind, y.entity, y.physical, &y.nodes)
        );
    }
}

fn line_of(text: &str) -> usize {
    match read_msh(text) {
        Err(Error::Parse { line, .. }) => line,
        other => panic!("expected a parse error, got {other:?}"),
    }
}

#[test]
fn errors_name_their_line() {
    assert_eq!(line_of(""), 1);
    assert_eq!(line_of("$MeshFormat\n4.2 0 8\n"), 2);
    assert_eq!(line_of("$MeshFormat\n4.1 1 8\n"), 2);
    assert_eq!(line_of(&V22.replace("3 0 1 0", "3 0 NaN 0")), 8);
    // An element that names a node that is not there.
    assert_eq!(line_of(&V22.replace("7 4 1 2 3", "7 4 1 2 9")), 13);
    // Too few nodes for a triangle.
    assert_eq!(line_of(&V22.replace("7 4 1 2 3", "7 4 1 2")), 13);
    assert!(line_of(&V22[..V22.len() - 40]) > 0);
}
