//! The VTU reader on small hand-made files in every encoding it takes, and the
//! results made from them.

#![allow(clippy::unwrap_used)]

use sf_elmer::{vtu, Step};
use sf_model::results::names;
use sf_model::*;

const POINTS: [f64; 12] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
const DISPLACEMENT: [f64; 12] = [0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, -0.25, 0.0, 3.0, 4.0, 0.0];

fn base64(data: &[u8]) -> String {
    const SET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let v = u32::from(b[0]) << 16 | u32::from(b[1]) << 8 | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(SET[(v >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Form {
    Ascii,
    Base64,
    Raw,
    AppendedBase64,
}

/// Header and data of one array; `blocks` splits the data for compression.
fn encode(values: &[f64], compressed: bool, wide: bool, text: bool) -> Vec<u8> {
    let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    let number = |v: usize| -> Vec<u8> {
        if wide {
            (v as u64).to_le_bytes().to_vec()
        } else {
            u32::try_from(v).unwrap().to_le_bytes().to_vec()
        }
    };
    let (header, body) = if compressed {
        let size = 40;
        let parts: Vec<Vec<u8>> = bytes
            .chunks(size)
            .map(|c| miniz_oxide::deflate::compress_to_vec_zlib(c, 6))
            .collect();
        let mut header = [
            number(parts.len()),
            number(size),
            number(bytes.len() % size),
        ]
        .concat();
        for p in &parts {
            header.extend(number(p.len()));
        }
        (header, parts.concat())
    } else {
        (number(bytes.len()), bytes)
    };
    match (text, compressed) {
        // A compressed array's header is encoded on its own.
        (true, true) => (base64(&header) + &base64(&body)).into_bytes(),
        (true, false) => base64(&[header, body].concat()).into_bytes(),
        (false, _) => [header, body].concat(),
    }
}

fn file(form: Form, compressed: bool, wide: bool, arrays: &[(&str, usize, &[f64])]) -> Vec<u8> {
    let mut appended: Vec<u8> = Vec::new();
    let mut element = |name: &str, comps: usize, values: &[f64]| {
        let head =
            format!("<DataArray type=\"Float64\" Name=\"{name}\" NumberOfComponents=\"{comps}\"");
        match form {
            Form::Ascii => {
                let text: Vec<String> = values.iter().map(ToString::to_string).collect();
                format!(
                    "{head} format=\"ascii\">\n{}\n</DataArray>\n",
                    text.join(" ")
                )
            }
            Form::Base64 => format!(
                "{head} format=\"binary\">\n{}\n</DataArray>\n",
                String::from_utf8(encode(values, compressed, wide, true)).unwrap()
            ),
            Form::Raw | Form::AppendedBase64 => {
                let offset = appended.len();
                appended.extend(encode(values, compressed, wide, form != Form::Raw));
                format!("{head} format=\"appended\" offset=\"{offset}\"/>\n")
            }
        }
    };
    let data: String = arrays.iter().map(|a| element(a.0, a.1, a.2)).collect();
    let points = element("Points", 3, &POINTS);
    let mut extra = String::new();
    if compressed {
        extra.push_str(" compressor=\"vtkZLibDataCompressor\"");
    }
    if wide {
        extra.push_str(" header_type=\"UInt64\"");
    }
    let mut out = format!(
        "<?xml version=\"1.0\"?>\n<VTKFile type=\"UnstructuredGrid\" byte_order=\"LittleEndian\"{extra}>\n\
         <UnstructuredGrid>\n<Piece NumberOfPoints=\"4\" NumberOfCells=\"1\">\n<PointData>\n{data}</PointData>\n\
         <Points>\n{points}</Points>\n</Piece>\n</UnstructuredGrid>\n"
    )
    .into_bytes();
    match form {
        Form::Raw => out.extend_from_slice(b"<AppendedData encoding=\"raw\">\n_"),
        Form::AppendedBase64 => {
            out.extend_from_slice(b"<AppendedData encoding=\"base64\">\n_");
        }
        _ => {}
    }
    if matches!(form, Form::Raw | Form::AppendedBase64) {
        out.extend(appended);
        out.extend_from_slice(b"\n</AppendedData>\n");
    }
    out.extend_from_slice(b"</VTKFile>\n");
    out
}

#[test]
fn every_encoding_reads_the_same() {
    for form in [Form::Ascii, Form::Base64, Form::Raw, Form::AppendedBase64] {
        for compressed in [false, true] {
            for wide in [false, true] {
                if form == Form::Ascii && (compressed || wide) {
                    continue;
                }
                let bytes = file(
                    form,
                    compressed,
                    wide,
                    &[("displacement", 3, &DISPLACEMENT)],
                );
                let grid = vtu::parse(&bytes).unwrap();
                assert_eq!(grid.points.len(), 4);
                assert_eq!(grid.points[3], [0.0, 0.0, 1.0]);
                assert_eq!(grid.point_data[0].values, DISPLACEMENT.to_vec());
                assert_eq!(grid.point_data[0].components, 3);
            }
        }
    }
}

/// Any cut or changed byte gives an error or a grid, never a panic.
#[test]
fn damaged_files_do_not_panic() {
    for form in [Form::Ascii, Form::Base64, Form::Raw, Form::AppendedBase64] {
        for compressed in [false, true] {
            let bytes = file(
                form,
                compressed,
                false,
                &[("displacement", 3, &DISPLACEMENT)],
            );
            for cut in 0..bytes.len() {
                let _ = vtu::parse(&bytes[..cut]);
                let mut changed = bytes.clone();
                changed[cut] ^= 0x55;
                let _ = vtu::parse(&changed);
                changed[cut] = 0xff;
                let _ = vtu::parse(&changed);
            }
        }
    }
    assert!(vtu::parse(b"not a file").is_err());
}

/// The nodes of one tetrahedron, numbered unlike the points of the file.
fn tetrahedron() -> Model {
    let mut m = Model::default();
    for (i, id) in [10u32, 20, 30, 40].into_iter().enumerate() {
        let xyz = [POINTS[3 * i], POINTS[3 * i + 1], POINTS[3 * i + 2]];
        m.nodes.insert(
            id,
            Node {
                id,
                xyz,
                ..Node::default()
            },
        );
    }
    m.elements.insert(
        1,
        Element {
            id: 1,
            kind: ElementKind::Tetra4,
            pid: 1,
            nodes: vec![10, 20, 30, 40],
            extra: ElementExtra::None,
        },
    );
    m
}

#[test]
fn static_results_carry_the_standard_names() {
    let stress: Vec<f64> = (0..24).map(f64::from).collect();
    let bytes = file(
        Form::Raw,
        false,
        false,
        &[
            ("displacement", 3, &DISPLACEMENT),
            ("vonmises", 1, &[1.0, 2.0, 3.0, 4.0]),
            ("stress", 6, &stress),
        ],
    );
    let (results, warnings) = sf_elmer::read_results(
        &[Step { file: &bytes }],
        "",
        &tetrahedron(),
        &Analysis::default(),
    )
    .unwrap();
    assert!(warnings.is_empty());
    let set = &results.sets[0];
    assert_eq!(set.translation(40), Some([3.0, 4.0, 0.0]));
    assert_eq!(set.vector(names::T_TOTAL).unwrap().get(40), Some(5.0));
    let vm = names::solid(names::VON_MISES_STRESS);
    assert_eq!(set.vector(&vm).unwrap().get(30), Some(3.0));
    let xy = names::solid(names::XY_SHEAR_STRESS);
    assert_eq!(set.vector(&xy).unwrap().get(20), Some(9.0));
}

#[test]
fn modes_take_their_frequencies_from_the_log() {
    let bytes = file(
        Form::Ascii,
        false,
        false,
        &[
            ("displacement EigenMode1", 3, &DISPLACEMENT),
            ("displacement EigenMode2", 3, &DISPLACEMENT),
        ],
    );
    let analysis = Analysis {
        kind: AnalysisKind::Modes {
            count: 2,
            f_min: None,
            f_max: None,
            method: String::new(),
        },
        ..Analysis::default()
    };
    let lambda = (std::f64::consts::TAU * 100.0).powi(2);
    let log = format!("EigenSolve: 1:   {lambda:E}   0.0E+00\n");
    let (results, warnings) =
        sf_elmer::read_results(&[Step { file: &bytes }], &log, &tetrahedron(), &analysis).unwrap();
    assert_eq!(results.sets.len(), 2);
    assert!(matches!(
        results.sets[0].kind,
        ResultKind::Mode { index: 1, frequency_hz, .. } if (frequency_hz - 100.0).abs() < 1e-6
    ));
    assert_eq!(warnings.len(), 1, "mode 2 has no eigenvalue");
}

#[test]
fn a_file_of_another_mesh_is_an_error() {
    let mut model = tetrahedron();
    model.nodes.get_mut(&40).unwrap().xyz = [5.0, 5.0, 5.0];
    let bytes = file(Form::Ascii, false, false, &[("temperature", 1, &[1.0; 4])]);
    let error = sf_elmer::read_results(&[Step { file: &bytes }], "", &model, &Analysis::default())
        .unwrap_err();
    assert!(error.contains("only 3 of 4"), "{error}");
}
