use crate::*;
use glam::{Vec2, Vec3};
use sf_model::results::names;
use sf_model::{
    ConstraintSet, CoordKind, CoordSys, Dofs, Element, ElementExtra, ElementKind, Id, Load,
    LoadSet, Location, Model, Node, OutputVector, Quantity, ResultKind, ResultSet, Spc, V3,
};

const VIEW: Vec2 = Vec2::new(800.0, 600.0);

fn node(m: &mut Model, id: Id, xyz: V3) {
    m.nodes.insert(
        id,
        Node {
            id,
            xyz,
            ..Node::default()
        },
    );
}

fn element(m: &mut Model, id: Id, kind: ElementKind, nodes: &[Id]) {
    m.elements.insert(
        id,
        Element {
            id,
            kind,
            pid: 0,
            nodes: nodes.to_vec(),
            extra: ElementExtra::None,
        },
    );
}

/// 2x2x2 unit hexas. Node id = 1 + i + 3j + 9k, element id = 1 + i + 2j + 4k.
fn block() -> Model {
    let mut m = Model::default();
    for k in 0..3 {
        for j in 0..3 {
            for i in 0..3 {
                node(
                    &mut m,
                    1 + i + 3 * j + 9 * k,
                    [f64::from(i), f64::from(j), f64::from(k)],
                );
            }
        }
    }
    for k in 0..2 {
        for j in 0..2 {
            for i in 0..2 {
                let a = 1 + i + 3 * j + 9 * k;
                let low = [a, a + 1, a + 4, a + 3];
                let nodes: Vec<Id> = low
                    .iter()
                    .copied()
                    .chain(low.iter().map(|n| n + 9))
                    .collect();
                element(&mut m, 1 + i + 2 * j + 4 * k, ElementKind::Hexa8, &nodes);
            }
        }
    }
    m
}

fn nodes_at(m: &mut Model, first: Id, points: &[V3]) -> Vec<Id> {
    points
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let id = first + i as Id;
            node(m, id, *p);
            id
        })
        .collect()
}

fn mixed() -> Model {
    let mut m = Model::default();
    // Two quads sharing an edge.
    nodes_at(
        &mut m,
        1,
        &[
            [0., 0., 0.],
            [1., 0., 0.],
            [2., 0., 0.],
            [0., 1., 0.],
            [1., 1., 0.],
            [2., 1., 0.],
        ],
    );
    element(&mut m, 1, ElementKind::Quad4, &[1, 2, 5, 4]);
    element(&mut m, 2, ElementKind::Quad4, &[2, 3, 6, 5]);
    let t = nodes_at(
        &mut m,
        11,
        &[
            [3., 0., 0.],
            [5., 0., 0.],
            [3., 2., 0.],
            [4., 0., 0.],
            [4., 1., 0.],
            [3., 1., 0.],
        ],
    );
    element(&mut m, 3, ElementKind::Tria6, &t);
    let q = nodes_at(
        &mut m,
        21,
        &[
            [6., 0., 0.],
            [8., 0., 0.],
            [8., 2., 0.],
            [6., 2., 0.],
            [7., 0., 0.],
            [8., 1., 0.],
            [7., 2., 0.],
            [6., 1., 0.],
        ],
    );
    element(&mut m, 4, ElementKind::Quad8, &q);
    let s = nodes_at(
        &mut m,
        31,
        &[[0., 3., 0.], [1., 3., 0.], [0., 4., 0.], [0., 3., 1.]],
    );
    element(&mut m, 5, ElementKind::Tetra4, &s);
    nodes_at(
        &mut m,
        41,
        &[
            [3., 4., 0.],
            [5., 4., 0.],
            [6., 4., 0.],
            [6., 5., 0.],
            [7., 4., 0.],
        ],
    );
    element(&mut m, 6, ElementKind::Bar, &[41, 42]);
    element(&mut m, 7, ElementKind::Rigid, &[43, 42, 44, 45]);
    element(&mut m, 8, ElementKind::Mass, &[45]);
    m
}

fn set_with(vectors: Vec<OutputVector>) -> ResultSet {
    ResultSet {
        title: String::new(),
        subcase: 1,
        kind: ResultKind::Static,
        vectors,
        provenance: None,
        grid_forces: Vec::new(),
    }
}

fn vector(name: &str, location: Location, pairs: &[(Id, f64)]) -> OutputVector {
    OutputVector {
        name: name.to_string(),
        quantity: Quantity::Other,
        location,
        ids: pairs.iter().map(|p| p.0).collect(),
        values: pairs.iter().map(|p| p.1).collect(),
    }
}

fn close(a: Vec3, b: Vec3, tol: f32) -> bool {
    a.distance(b) <= tol
}

#[test]
fn vertex_layouts() {
    assert_eq!(
        (
            std::mem::size_of::<Vertex>(),
            std::mem::align_of::<Vertex>()
        ),
        (32, 4)
    );
    assert_eq!(
        (
            std::mem::size_of::<LineVertex>(),
            std::mem::align_of::<LineVertex>()
        ),
        (20, 4)
    );
    assert_eq!(
        (
            std::mem::size_of::<PointVertex>(),
            std::mem::align_of::<PointVertex>()
        ),
        (20, 4)
    );
    assert_eq!(std::mem::offset_of!(Vertex, normal), 12);
    assert_eq!(std::mem::offset_of!(Vertex, color), 24);
    assert_eq!(std::mem::offset_of!(Vertex, scalar), 28);
    assert_eq!(std::mem::offset_of!(LineVertex, color), 12);
    assert_eq!(std::mem::offset_of!(PointVertex, scalar), 16);
}

#[test]
fn mixed_mesh_counts() {
    let m = mixed();
    let s = build_scene(&m, &SceneOptions::default(), None);
    // Triangles: quads 2+2, Tria6 4, Quad8 6, Tetra4 4.
    assert_eq!((s.tri_element.len(), s.tris.len()), (18, 54));
    // Outlines 7+6+8+6 = 27, bar 1, rigid 3.
    let count = |k| s.line_kind.iter().filter(|x| **x == k).count();
    assert_eq!(
        (
            count(LineKind::Edge),
            count(LineKind::Element),
            count(LineKind::Connector)
        ),
        (27, 1, 3)
    );
    assert_eq!((s.lines.len(), s.line_element.len()), (62, 31));
    assert_eq!(
        (s.points.len(), s.point_element[0], s.point_node[0]),
        (1, 8, 45)
    );
    assert_eq!(s.nodes.len(), m.nodes.len());

    let free = build_scene(
        &m,
        &SceneOptions {
            free_edges_only: true,
            ..Default::default()
        },
        None,
    );
    // Quad pair 6, Tria6 6, Quad8 8, closed tetra skin 0.
    assert_eq!(
        free.line_kind
            .iter()
            .filter(|x| **x == LineKind::Edge)
            .count(),
        20
    );

    let with_nodes = build_scene(
        &m,
        &SceneOptions {
            show_nodes: true,
            ..Default::default()
        },
        None,
    );
    assert_eq!(with_nodes.points.len(), 1 + m.nodes.len());

    let mut o = SceneOptions::default();
    o.hidden_kinds.insert(ElementKind::Quad8);
    let hidden = build_scene(&m, &o, None);
    assert_eq!(hidden.tri_element.len(), 12);
    assert_eq!(hidden.nodes.len(), m.nodes.len() - 8);

    o.visible_elements = Some([1, 6].into_iter().collect());
    let group = build_scene(&m, &o, None);
    assert_eq!(
        (
            group.tri_element.len(),
            group.line_element.len(),
            group.nodes.len()
        ),
        (2, 5, 6)
    );
}

#[test]
fn block_skin_and_normals() {
    let s = build_scene(&block(), &SceneOptions::default(), None);
    // 6 sides x 4 element faces x 2 triangles; 72 side grid lines less 24 shared.
    assert_eq!((s.tri_element.len(), s.line_element.len()), (48, 48));
    for tri in s.tris.chunks(3) {
        let c = tri.iter().map(|v| Vec3::from(v.pos)).sum::<Vec3>() / 3.0;
        let n = Vec3::from(tri[0].normal);
        assert!((n.length() - 1.0).abs() < 1e-5);
        assert!(n.dot(c - Vec3::ONE) > 0.5, "normal not outward at {c}");
    }
    assert_eq!(s.bounds, Some((Vec3::ZERO, Vec3::splat(2.0))));
    // Hiding one element exposes the three inner faces around it.
    let visible = Some((2..=8).collect());
    let cut = build_scene(
        &block(),
        &SceneOptions {
            visible_elements: visible,
            ..Default::default()
        },
        None,
    );
    assert_eq!(cut.tri_element.len(), 48);
    assert!(!cut.tri_element.contains(&1));
}

#[test]
fn shrink_moves_towards_centroid() {
    let mut m = Model::default();
    nodes_at(
        &mut m,
        1,
        &[[0., 0., 0.], [2., 0., 0.], [2., 2., 0.], [0., 2., 0.]],
    );
    element(&mut m, 1, ElementKind::Quad4, &[1, 2, 3, 4]);
    let s = build_scene(
        &m,
        &SceneOptions {
            shrink: 0.25,
            ..Default::default()
        },
        None,
    );
    assert!(close(
        Vec3::from(s.tris[0].pos),
        Vec3::new(0.25, 0.25, 0.0),
        1e-6
    ));
    assert!(close(
        Vec3::from(s.lines[0].pos),
        Vec3::new(0.25, 0.25, 0.0),
        1e-6
    ));
    assert_eq!(s.line_element.len(), 4);
}

#[test]
fn deformation_and_auto_scale() {
    let mut m = Model::default();
    nodes_at(&mut m, 1, &[[0., 0., 0.], [10., 0., 0.]]);
    element(&mut m, 1, ElementKind::Rod, &[1, 2]);
    // Node 1 has no data and stays put.
    let set = set_with(vec![
        vector(names::T1, Location::Node, &[(2, 0.0)]),
        vector(names::T2, Location::Node, &[(2, 0.5)]),
        vector(names::T3, Location::Node, &[(2, 0.0)]),
    ]);
    let post = Post {
        deform: Some(Deform {
            set: &set,
            scale: 4.0,
        }),
        contour: None,
    };
    let s = build_scene(&m, &SceneOptions::default(), Some(&post));
    assert_eq!(s.lines[0].pos, [0.0, 0.0, 0.0]);
    assert_eq!(s.lines[1].pos, [10.0, 2.0, 0.0]);
    assert!((auto_deform_scale(&m, &set, 0.1) - 2.0).abs() < 1e-5);
    assert_eq!(auto_deform_scale(&m, &set_with(Vec::new()), 0.1), 0.0);
}

#[test]
fn contour_scalars() {
    let m = mixed();
    // Node 1 below the range, node 5 above it, node 4 without data.
    let nodal = vector("n", Location::Node, &[(1, -5.0), (2, 2.0), (5, 50.0)]);
    let contour = |v, average| Post {
        deform: None,
        contour: Some(Contour {
            vector: v,
            min: 0.0,
            max: 10.0,
            average_at_nodes: average,
            corners: &[],
        }),
    };
    let s = build_scene(&m, &SceneOptions::default(), Some(&contour(&nodal, false)));
    let at = |s: &Scene, element: Id, p: [f32; 3]| {
        s.tris
            .chunks(3)
            .zip(&s.tri_element)
            .filter(|(_, e)| **e == element)
            .flat_map(|(t, _)| t)
            .find(|v| v.pos == p)
            .map(|v| v.scalar)
    };
    assert_eq!(at(&s, 1, [0., 0., 0.]), Some(0.0));
    assert_eq!(at(&s, 1, [1., 0., 0.]), Some(0.2));
    assert_eq!(at(&s, 1, [1., 1., 0.]), Some(1.0));
    assert!(at(&s, 1, [0., 1., 0.]).is_some_and(f32::is_nan));
    assert!(s
        .lines
        .iter()
        .zip(s.line_kind.iter().flat_map(|k| [k, k]))
        .all(|(v, k)| { *k == LineKind::Element || v.scalar.is_nan() }));

    let elemental = vector("e", Location::Element, &[(1, 2.0), (2, 8.0), (6, 5.0)]);
    let flat = build_scene(
        &m,
        &SceneOptions::default(),
        Some(&contour(&elemental, false)),
    );
    assert!(flat
        .tris
        .iter()
        .zip(flat.tri_element.iter().flat_map(|e| [e; 3]))
        .all(|(v, e)| match e {
            1 => v.scalar == 0.2,
            2 => v.scalar == 0.8,
            _ => v.scalar.is_nan(),
        }));
    assert!(flat.lines.iter().any(|v| v.scalar == 0.5));

    let averaged = build_scene(
        &m,
        &SceneOptions::default(),
        Some(&contour(&elemental, true)),
    );
    assert_eq!(at(&averaged, 1, [0., 0., 0.]), Some(0.2));
    assert_eq!(at(&averaged, 1, [1., 0., 0.]), Some(0.5));
    assert_eq!(at(&averaged, 2, [2., 0., 0.]), Some(0.8));
}

#[test]
fn colour_maps() {
    let scale = ColorScale::default();
    let smooth = scale.texture(None, 256);
    assert_eq!(
        (smooth[0], smooth[255]),
        ([0, 0, 255, 255], [255, 0, 0, 255])
    );
    let banded = scale.texture(Some(8), 256);
    assert_eq!(
        (banded[0], banded[255]),
        ([0, 0, 255, 255], [255, 0, 0, 255])
    );
    let mut bands = banded.clone();
    bands.dedup();
    assert_eq!(bands.len(), 8);
    assert!(banded.chunks(32).all(|c| c.iter().all(|t| *t == c[0])));
    let reversed = ColorScale {
        reversed: true,
        ..scale
    };
    assert_eq!(reversed.color(0.0), [255, 0, 0, 255]);
    assert_eq!(reversed.color(f32::NAN), scale.no_data);
    assert_eq!(ColorMap::Rainbow.color(0.5), [0, 255, 0, 255]);
    for map in ColorMap::ALL {
        assert_eq!(map.color(-1.0), map.color(0.0));
        assert_eq!(map.color(2.0), map.color(1.0));
    }
}

fn cameras() -> [Camera; 2] {
    let mut a = Camera::default();
    a.fit(
        (Vec3::new(-1.0, -2.0, 0.0), Vec3::new(4.0, 3.0, 2.0)),
        VIEW.x / VIEW.y,
    );
    a.rotate(37.0, -21.0);
    let b = Camera {
        projection: Projection::Perspective,
        ..a
    };
    [a, b]
}

#[test]
fn project_unproject_and_matrices() {
    for camera in cameras() {
        for p in [Vec3::new(0.3, -0.7, 1.1), Vec3::new(3.0, 2.0, 0.0)] {
            let s = camera.project(p, VIEW).unwrap();
            let back = camera.unproject(s.truncate(), s.z, VIEW);
            assert!(close(back, p, 1e-4), "{back} != {p}");
            let ndc = camera.view_proj(VIEW.x / VIEW.y).project_point3(p);
            let px = Vec2::new((ndc.x + 1.0) * 400.0, (1.0 - ndc.y) * 300.0);
            assert!(px.distance(s.truncate()) < 1e-2, "{px} != {s}");
            assert!(ndc.z > -1.0 && ndc.z < 1.0);
            let (origin, dir) = camera.ray(s.truncate(), VIEW);
            assert!((p - origin).cross(dir).length() < 1e-3);
        }
    }
}

#[test]
fn fit_shows_the_whole_box() {
    let bounds = (Vec3::new(-10.0, 0.0, -1.0), Vec3::new(30.0, 5.0, 2.0));
    for projection in [Projection::Orthographic, Projection::Perspective] {
        for view in [
            StandardView::Top,
            StandardView::Front,
            StandardView::Right,
            StandardView::Isometric,
        ] {
            for size in [VIEW, Vec2::new(300.0, 900.0)] {
                let mut camera = Camera {
                    projection,
                    ..Camera::default()
                };
                camera.set_view(view);
                camera.fit(bounds, size.x / size.y);
                let matrix = camera.view_proj(size.x / size.y);
                let mut widest = 0.0_f32;
                for k in 0..8 {
                    let pick = |bit: u32, axis: usize| {
                        if k & bit == 0 {
                            bounds.0[axis]
                        } else {
                            bounds.1[axis]
                        }
                    };
                    let ndc = matrix.project_point3(Vec3::new(pick(1, 0), pick(2, 1), pick(4, 2)));
                    assert!(
                        ndc.abs().max_element() <= 1.0,
                        "{projection:?} {view:?} {ndc}"
                    );
                    widest = widest.max(ndc.truncate().abs().max_element());
                }
                assert!(widest > 0.7, "too much margin: {widest}");
            }
        }
    }
}

#[test]
fn zoom_keeps_cursor_point_and_pan_follows() {
    let cursor = Vec2::new(610.0, 140.0);
    for mut camera in cameras() {
        let depth = (camera.target - camera.eye()).dot(camera.forward());
        let point = camera.unproject(cursor, depth, VIEW);
        let height = camera.half_height;
        camera.zoom(2.5, cursor, VIEW);
        assert!((camera.half_height - height / 2.5).abs() < 1e-5);
        assert!(
            camera
                .project(point, VIEW)
                .unwrap()
                .truncate()
                .distance(cursor)
                < 1e-2
        );

        let target = camera.target;
        camera.pan(30.0, -12.0, VIEW.y);
        let moved = camera.project(target, VIEW).unwrap().truncate();
        assert!(moved.distance(Vec2::new(430.0, 288.0)) < 1e-2, "{moved}");
    }
}

#[test]
fn rotation_keeps_pivot_and_follows_drag() {
    for mut camera in cameras() {
        let pivot = Vec3::new(1.0, 1.0, 1.0);
        camera.set_rotation_center(pivot);
        let before = camera.project(pivot, VIEW).unwrap();
        camera.rotate(120.0, 45.0);
        let after = camera.project(pivot, VIEW).unwrap();
        assert!(before.distance(after) < 1e-2);
    }
    let mut camera = Camera::default();
    camera.set_view(StandardView::Front);
    let near = -Vec3::Y;
    camera.rotate(10.0, 0.0);
    assert!(camera.project(near, VIEW).unwrap().x > 400.0);
    camera.set_view(StandardView::Front);
    camera.rotate(0.0, 10.0);
    assert!(camera.project(near, VIEW).unwrap().y > 300.0);
}

#[test]
fn standard_views() {
    let axis = [
        (StandardView::Top, Vec3::NEG_Z, Vec3::Y),
        (StandardView::Bottom, Vec3::Z, Vec3::NEG_Y),
        (StandardView::Front, Vec3::Y, Vec3::Z),
        (StandardView::Back, Vec3::NEG_Y, Vec3::Z),
        (StandardView::Left, Vec3::X, Vec3::Z),
        (StandardView::Right, Vec3::NEG_X, Vec3::Z),
    ];
    let mut camera = Camera::default();
    for (view, look, up) in axis {
        camera.set_view(view);
        assert!(
            close(camera.forward(), look, 1e-6) && close(camera.up(), up, 1e-6),
            "{view:?}"
        );
    }
    camera.set_view(StandardView::Isometric);
    assert!(close(
        camera.forward(),
        Vec3::new(-1.0, 1.0, -1.0).normalize(),
        1e-5
    ));
    for view in [StandardView::Dimetric, StandardView::Trimetric] {
        camera.set_view(view);
        let f = camera.forward();
        assert!(f.x < 0.0 && f.y > 0.0 && f.z < 0.0 && camera.up().z > 0.0);
        assert!(close(f, view.look_and_up().0, 1e-6));
    }
}

/// The block seen from above, plus a bar (element 20) beside it and a mass (21).
fn pick_model() -> Model {
    let mut m = block();
    nodes_at(&mut m, 101, &[[3., 0., 0.], [3., 2., 0.]]);
    element(&mut m, 20, ElementKind::Bar, &[101, 102]);
    element(&mut m, 21, ElementKind::Mass, &[102]);
    m
}

#[test]
fn picking() {
    let scene = build_scene(&pick_model(), &SceneOptions::default(), None);
    for projection in [Projection::Orthographic, Projection::Perspective] {
        let mut camera = Camera {
            projection,
            ..Camera::default()
        };
        camera.set_view(StandardView::Top);
        camera.fit(scene.bounds.unwrap(), VIEW.x / VIEW.y);
        let picker = Picker::new(&scene, &camera, VIEW);
        let px =
            |x: f32, y: f32, z: f32| camera.project(Vec3::new(x, y, z), VIEW).unwrap().truncate();

        // Top corner node 27, not the node below it.
        assert_eq!(picker.pick_node(px(2.0, 2.0, 2.0) + 2.0, 6.0), Some(27));
        assert_eq!(picker.pick_node(Vec2::new(1.0, 1.0), 6.0), None);
        // Top layer element, not the one beneath it.
        assert_eq!(picker.pick_element(px(0.5, 0.5, 2.0), 4.0), Some(5));
        // The bar, 3 px off; its mass end; nothing when too far.
        assert_eq!(
            picker.pick_element(px(3.0, 1.0, 0.0) + Vec2::new(3.0, 0.0), 4.0),
            Some(20)
        );
        assert_eq!(
            picker.pick_element(px(3.0, 1.0, 0.0) + Vec2::new(9.0, 0.0), 4.0),
            None
        );
        assert_eq!(picker.pick_element(px(3.0, 2.0, 0.0), 4.0), Some(20));

        // A box around the x,y in 0..1 quarter and a bit of its neighbours.
        let quarter = Rect::from_corners(px(1.2, -0.2, 2.0), px(-0.2, 1.2, 2.0));
        let inside = picker.pick_box(quarter, PickMode::Inside, PickWhat::Elements, false);
        let touching = picker.pick_box(quarter, PickMode::Touching, PickWhat::Elements, false);
        let front = picker.pick_box(quarter, PickMode::Touching, PickWhat::Elements, true);
        assert!(touching.iter().all(|e| (1..=8).contains(e)) && touching.len() == 8);
        assert_eq!(front, vec![5, 6, 7, 8]);
        if projection == Projection::Orthographic {
            assert_eq!(inside, vec![1, 5]);
            let all = picker.pick_box(quarter, PickMode::Inside, PickWhat::Nodes, false);
            assert_eq!(all, vec![1, 2, 4, 5, 10, 11, 13, 14, 19, 20, 22, 23]);
            let top = picker.pick_box(quarter, PickMode::Inside, PickWhat::Nodes, true);
            assert_eq!(top, vec![19, 20, 22, 23]);
        }

        // A thin box crossing the bar selects it only when touching.
        let across = Rect::from_corners(px(2.8, 0.9, 0.0), px(3.2, 1.1, 0.0));
        assert_eq!(
            picker.pick_box(across, PickMode::Touching, PickWhat::Elements, true),
            vec![20]
        );
        assert!(picker
            .pick_box(across, PickMode::Inside, PickWhat::Elements, false)
            .is_empty());
    }
}

#[test]
fn line_element_in_front_of_a_face_wins() {
    let mut m = Model::default();
    nodes_at(
        &mut m,
        1,
        &[
            [0., 0., 0.],
            [2., 0., 0.],
            [2., 2., 0.],
            [0., 2., 0.],
            [0., 1., 0.],
            [2., 1., 0.],
        ],
    );
    element(&mut m, 1, ElementKind::Quad4, &[1, 2, 3, 4]);
    element(&mut m, 2, ElementKind::Rod, &[5, 6]);
    let scene = build_scene(&m, &SceneOptions::default(), None);
    let mut camera = Camera::default();
    camera.set_view(StandardView::Top);
    camera.fit(scene.bounds.unwrap(), VIEW.x / VIEW.y);
    let picker = Picker::new(&scene, &camera, VIEW);
    let px = camera
        .project(Vec3::new(1.0, 1.0, 0.0), VIEW)
        .unwrap()
        .truncate();
    assert_eq!(picker.pick_element(px, 3.0), Some(2));
    assert_eq!(picker.pick_element(px + Vec2::new(0.0, 40.0), 3.0), Some(1));
    // Seen from below the rod is still on the surface and still wins.
    camera.set_view(StandardView::Bottom);
    assert_eq!(
        Picker::new(&scene, &camera, VIEW).pick_element(px, 3.0),
        Some(2)
    );
}

#[test]
fn annotations() {
    let mut m = Model::default();
    nodes_at(
        &mut m,
        1,
        &[[0., 0., 0.], [3., 0., 0.], [3., 4., 0.], [0., 4., 0.]],
    );
    element(&mut m, 1, ElementKind::Quad4, &[1, 2, 3, 4]);
    let loads = vec![
        Load::Force {
            node: 2,
            cs: 0,
            vector: [0.0, 0.0, -7.0],
        },
        Load::Moment {
            node: 3,
            cs: 0,
            vector: [2.0, 0.0, 0.0],
        },
        Load::Pressure {
            element: 1,
            pressure: 3.0,
            face: None,
            direction: None,
        },
        Load::Gravity {
            cs: 0,
            accel: [0.0, 0.0, -9.81],
        },
    ];
    m.load_sets.insert(
        5,
        LoadSet {
            id: 5,
            title: String::new(),
            loads,
        },
    );
    let spcs = vec![
        Spc {
            node: 1,
            dofs: Dofs::ALL,
            value: 0.0,
        },
        Spc {
            node: 4,
            dofs: Dofs(0b1),
            value: 0.0,
        },
    ];
    m.constraint_sets.insert(
        2,
        ConstraintSet {
            id: 2,
            title: String::new(),
            spcs,
            equations: Vec::new(),
        },
    );

    let none = build_annotations(&m, &AnnotationOptions::default());
    assert!(none.lines.is_empty() && none.labels.is_empty());

    let loads_only = AnnotationOptions {
        load_sets: vec![5],
        size: 0.2,
        ..Default::default()
    };
    let a = build_annotations(&m, &loads_only);
    // Force 5, moment 9, pressure 5, gravity 5.
    assert_eq!(a.lines.len(), 2 * (5 + 9 + 5 + 5));
    let o = AnnotationOptions::default();
    let shaft = |color| {
        a.lines
            .chunks(2)
            .find(|s| s[0].color == color)
            .map(|s| (s[0].pos, s[1].pos))
    };
    // Diagonal 5, so arrows are 1 long and end on the loaded point.
    assert_eq!(shaft(o.force_color), Some(([3., 0., 1.], [3., 0., 0.])));
    assert_eq!(
        shaft(o.pressure_color),
        Some(([1.5, 2., -1.], [1.5, 2., 0.]))
    );
    assert_eq!(a.labels.len(), 4);

    let held = AnnotationOptions {
        constraint_sets: vec![2],
        ..Default::default()
    };
    let c = build_annotations(&m, &held);
    // All six dofs: 3 x 2 + 3 x 4 segments; one translation: 2.
    assert_eq!(c.lines.len(), 2 * (18 + 2));
    assert_eq!(
        c.labels.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
        ["123456", "1"]
    );

    let cs = CoordSys {
        id: 3,
        title: String::new(),
        kind: CoordKind::Rectangular,
        ref_cs: 0,
        origin: [1.0, 1.0, 1.0],
        z_point: [1.0, 1.0, 2.0],
        xz_point: [2.0, 1.0, 1.0],
    };
    m.coord_systems.insert(3, cs);
    let t = build_annotations(&m, &AnnotationOptions::default());
    assert_eq!((t.lines.len(), t.labels.len()), (2 * 15, 4));
    assert_eq!(t.lines[0].pos, [1.0, 1.0, 1.0]);
}

/// One quadratic solid with its midside nodes at the edge middles, in the node
/// order documented by `sf_model::topology`.
fn quadratic(kind: ElementKind, corners: &[V3]) -> Model {
    let edges: &[[usize; 2]] = match kind {
        ElementKind::Tetra10 => &[[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]],
        ElementKind::Penta15 => &[
            [0, 1],
            [1, 2],
            [2, 0],
            [0, 3],
            [1, 4],
            [2, 5],
            [3, 4],
            [4, 5],
            [5, 3],
        ],
        _ => &[
            [0, 1],
            [1, 2],
            [2, 3],
            [3, 0],
            [0, 4],
            [1, 5],
            [2, 6],
            [3, 7],
            [4, 5],
            [5, 6],
            [6, 7],
            [7, 4],
        ],
    };
    let mut points = corners.to_vec();
    points.extend(
        edges
            .iter()
            .map(|&[a, b]| std::array::from_fn(|i| 0.5 * (corners[a][i] + corners[b][i]))),
    );
    let mut m = Model::default();
    let ids = nodes_at(&mut m, 1, &points);
    element(&mut m, 1, kind, &ids);
    m
}

#[test]
fn quadratic_solids() {
    let tet = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let penta = [
        [0., 0., 0.],
        [1., 0., 0.],
        [0., 1., 0.],
        [0., 0., 1.],
        [1., 0., 1.],
        [0., 1., 1.],
    ];
    let hexa = [
        [0., 0., 0.],
        [1., 0., 0.],
        [1., 1., 0.],
        [0., 1., 0.],
        [0., 0., 1.],
        [1., 0., 1.],
        [1., 1., 1.],
        [0., 1., 1.],
    ];
    // (kind, corners, triangles, outline segments (two per edge), skin area)
    let cases: [(ElementKind, &[V3], usize, usize, f32); 3] = [
        (ElementKind::Tetra10, &tet, 16, 12, 1.5 + 0.75_f32.sqrt()),
        (ElementKind::Penta15, &penta, 26, 18, 3.0 + 2.0_f32.sqrt()),
        (ElementKind::Hexa20, &hexa, 36, 24, 6.0),
    ];
    for (kind, corners, tris, segments, exact) in cases {
        let s = build_scene(&quadratic(kind, corners), &SceneOptions::default(), None);
        assert_eq!(
            (s.tri_element.len(), s.line_element.len()),
            (tris, segments),
            "{kind:?}"
        );
        let centre =
            corners.iter().map(|p| crate::scene::vec3(*p)).sum::<Vec3>() / corners.len() as f32;
        let mut area = 0.0;
        for t in s.tris.chunks(3) {
            let p: Vec<Vec3> = t.iter().map(|v| Vec3::from(v.pos)).collect();
            assert!(
                Vec3::from(t[0].normal).dot(p[0] - centre) > 0.0,
                "{kind:?} inward or degenerate"
            );
            area += (p[1] - p[0]).cross(p[2] - p[0]).length() * 0.5;
        }
        assert!((area - exact).abs() < 1e-5, "{kind:?} area {area}");
    }
}

#[test]
fn missing_midside_and_grounded_spring() {
    let mut m = Model::default();
    nodes_at(
        &mut m,
        1,
        &[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0.5, 0., 0.]],
    );
    element(&mut m, 1, ElementKind::Tria6, &[1, 2, 3, 4, 0, 0]);
    element(&mut m, 2, ElementKind::Spring, &[2, 0]);
    element(&mut m, 3, ElementKind::Quad4, &[1, 2, 3, 99]);
    let s = build_scene(&m, &SceneOptions::default(), None);
    // The Tria6 fans over its four nodes; the Quad4 lacks a corner.
    assert_eq!((s.tri_element, s.line_element.len()), (vec![1, 1], 4));
    assert_eq!((s.point_element, s.point_node), (vec![2], vec![2]));
}

#[test]
fn solid_pressure_points_into_the_solid() {
    let mut m = block();
    // Element 1: top face is z = 1, corners 10 and 14 are diagonal on the bottom face 1..5.
    let load = Load::Pressure {
        element: 1,
        pressure: 1.0,
        face: Some((1, 5)),
        direction: None,
    };
    m.load_sets.insert(
        1,
        LoadSet {
            id: 1,
            title: String::new(),
            loads: vec![load],
        },
    );
    let a = build_annotations(
        &m,
        &AnnotationOptions {
            load_sets: vec![1],
            ..Default::default()
        },
    );
    let (tail, tip) = (Vec3::from(a.lines[0].pos), Vec3::from(a.lines[1].pos));
    assert!(close(tip, Vec3::new(0.5, 0.5, 0.0), 1e-6));
    assert!(
        tail.z < 0.0,
        "pressure on the bottom face pushes upwards into the solid"
    );
}
