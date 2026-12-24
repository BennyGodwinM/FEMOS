//! The API through real scripts.

use sf_script::{
    run, sandbox::default_blocked_extensions, ErrorKind, Grants, Host, Limits, MemoryHost, Options,
    ScriptError,
};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// A scratch folder of its own for every call: tests run side by side, and many
/// share a name through `ok` and `fails`.
struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Dir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("sf-script-{name}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Dir(p)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn options(folder: &Path) -> Options {
    Options {
        grants: Grants {
            folders: vec![folder.to_path_buf()],
            base: Some(folder.to_path_buf()),
            blocked_extensions: default_blocked_extensions(),
            ..Grants::default()
        },
        ..Options::default()
    }
}

fn go(source: &str, options: &Options) -> (MemoryHost, Result<(), ScriptError>) {
    let host = Rc::new(RefCell::new(MemoryHost::default()));
    let result = run(&host, source, options);
    let host = Rc::try_unwrap(host).unwrap().into_inner();
    (host, result)
}

fn ok(source: &str) -> MemoryHost {
    let dir = Dir::new("ok");
    let (host, result) = go(source, &options(&dir.0));
    assert_eq!(result, Ok(()), "{}", host.text());
    host
}

fn fails(source: &str) -> ScriptError {
    let dir = Dir::new("fails");
    go(source, &options(&dir.0)).1.unwrap_err()
}

const MODEL: &str = r#"
let al = model.add_isotropic("Al", 72000, 0.33, 2.8e-9);
let p = model.add_shell_property("Skin", al, 2);
model.add_node(0, 0, 0); model.add_node(10, 0, 0); model.add_node(10, 10, 0); model.add_node(0.0, 10.0, 0.0);
let e = model.add_element("Quad4", p, [1, 2, 3, 4]);
let loads = model.add_load_set("Tip");
model.add_force(loads, 3, [0, 0, -5]);
model.add_pressure(loads, e, 0.1);
model.add_gravity(loads, [0, 0, -9810]);
let fix = model.add_constraint_set("Root");
model.add_spc(fix, 1, "123456");
model.add_spc(fix, 4, "13");
model.add_group("edge", [1, 4], [e]);
model.add_combination("Ult", 1.5, [[1.0, loads]]);
model.add_static_analysis("S", "mystran", loads, fix);
"#;

#[test]
fn create_read_update_delete_list_and_find() {
    let h = ok(&format!(
        r#"{MODEL}
        print(model.count("node"));
        print(model.find("material", "Al"));
        model.update("property", 1, #{{title: "Thick", data: #{{Shell: #{{thickness: 4.0}}}}}});
        print(model.get("property", 1).data.Shell.thickness);
        print(model.get("constraintset", 1).spcs[1].dofs);
        print(model.list("element").len());
        print(model.mass_summary().mass > 0.0);
        print(model.validate().len());
        try {{ model.delete("node", 1); }} catch(err) {{ print("kept"); }}
        model.delete("group", 1);
        print(model.exists("group", 1));
        "#
    ));
    let out: Vec<&str> = h.messages.iter().map(|m| m.1.as_str()).collect();
    assert_eq!(out[..5], ["4", "1", "4.0", "13", "1"], "{out:?}");
    assert_eq!(out[5], "true");
    assert_eq!(out[7..], ["kept", "false"]);
    assert_eq!(h.model.nodes.len(), 4);
    assert_eq!(h.model.load_sets[&1].loads.len(), 3);
}

#[test]
fn a_misspelt_field_and_a_bad_value_are_errors() {
    let e = fails("model.add_node(0,0,0);\nmodel.update(\"node\", 1, #{xzy: [1,2,3]});");
    assert!(
        e.message.contains("no field 'xzy'") && e.line == Some(2),
        "{e}"
    );
    assert!(fails("model.add_node(0.0/0.0, 0, 0);")
        .message
        .contains("finite"));
    assert!(fails("model.add_element(\"Quad4\", 1, [1,2]);")
        .message
        .contains("4 nodes"));
    assert!(fails("model.get(\"nod\", 1);").message.contains("no kind"));
}

/// Scripts that run at the same moment never share a folder. A shared one was
/// removed by one test while another was creating it.
#[test]
fn tests_of_one_name_get_folders_of_their_own() {
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                for _ in 0..50 {
                    let a = Dir::new("same");
                    let b = Dir::new("same");
                    assert_ne!(a.0, b.0);
                    assert!(a.0.is_dir() && b.0.is_dir());
                }
            });
        }
    });
}

#[test]
fn errors_carry_line_numbers() {
    let e = fails("let a = 1;\n\nlet b = nothing + a;");
    assert_eq!(e.line, Some(3), "{e}");
    let e = fails("fn f() {\n  model.delete(\"node\", 9);\n}\nf();");
    assert!(
        e.line == Some(2) && e.message.contains("called at line 4"),
        "{e}"
    );
    let e = fails("let a = (;\n");
    assert_eq!((e.kind, e.line), (ErrorKind::Syntax, Some(1)));
    assert!(fails("model.frobnicate();").message.contains("no function"));
    assert_eq!(fails("throw \"mine\";").message, "mine");
}

#[test]
fn a_script_for_a_newer_api_does_not_run_at_all() {
    for header in ["// femos-api: 1.9\n", "// femos-api: 2\n"] {
        let dir = Dir::new("version");
        let (host, result) = go(&format!("{header}model.add_node(0,0,0);"), &options(&dir.0));
        let e = result.unwrap_err();
        assert_eq!((e.kind, e.line), (ErrorKind::Version, Some(1)));
        assert!(
            e.message.contains("needs scripting API") && e.message.contains("provides API 1.2"),
            "{e}"
        );
        assert!(host.model.nodes.is_empty());
    }
    assert!(fails("require_api(\"3.1\");")
        .message
        .contains("needs scripting API 3.1"));
    ok("// My script\n// femos-api: 1.0\nrequire_api(\"1\");");
    // The header written before the product was renamed is still read and checked.
    ok("// femos-api: 1.1\nrequire_api(\"1\");");
    ok("// stressfield-api: 1.0\nrequire_api(\"1\");");
    let e = fails("// stressfield-api: 2\n");
    assert!(
        e.message.contains("needs scripting API 2.0"),
        "{}",
        e.message
    );
}

#[test]
fn an_endless_script_is_stopped_by_the_limits_and_by_stop() {
    let dir = Dir::new("limits");
    let mut o = options(&dir.0);
    o.limits = Limits {
        max_operations: 10_000,
        ..Limits::default()
    };
    let e = go("loop {}", &o).1.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Limit, "{e}");
    // A script cannot catch the limit and carry on.
    let e = go("loop { try { loop {} } catch {} }", &o).1.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Limit);

    o.limits = Limits {
        max_operations: 0,
        max_seconds: 1,
        ..Limits::default()
    };
    for source in ["loop {}", "sleep(60);"] {
        let started = Instant::now();
        let e = go(source, &o).1.unwrap_err();
        // Far above the 1 s limit: only shows that `sleep(60)` was cut short,
        // however busy the machine is.
        assert!(
            e.kind == ErrorKind::Limit && started.elapsed() < Duration::from_secs(50),
            "{e}"
        );
    }

    o.limits = Limits {
        max_seconds: 0,
        max_operations: 0,
        ..Limits::default()
    };
    let stop = o.stop.clone();
    let presser = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        stop.store(true, Ordering::Relaxed);
    });
    // With no limits at all, only the stop flag can end this.
    let e = go("loop {}", &o).1.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Stopped, "{e}");
    presser.join().unwrap();
}

#[test]
fn the_sandbox_refuses_what_is_outside() {
    let dir = Dir::new("sandbox");
    let inside = dir.0.join("in");
    std::fs::create_dir_all(&inside).unwrap();
    std::fs::write(dir.0.join("secret.txt"), "s").unwrap();
    std::fs::write(
        inside.join("deck.bdf"),
        "BEGIN BULK\nINCLUDE '../secret.txt'\nENDDATA\n",
    )
    .unwrap();
    std::fs::write(
        inside.join("share.bdf"),
        "BEGIN BULK\nINCLUDE '\\\\server\\share\\a.bdf'\nENDDATA\n",
    )
    .unwrap();
    let o = options(&inside);
    let outside = format!(
        "file.read_text(\"{}\");",
        dir.0
            .join("secret.txt")
            .display()
            .to_string()
            .replace('\\', "/")
    );
    for source in [
        "file.read_text(\"../secret.txt\");",
        "file.write_text(\"../x.txt\", \"x\");",
        outside.as_str(),
        "file.read_text(\"//server/share/a.txt\");",
        "file.write_text(\"run.bat\", \"x\");",
        "io.save(\"../m.sfm\");",
        "io.import_deck(\"deck.bdf\");",
        "io.import_deck(\"share.bdf\");",
        "file.list(\"..\");",
    ] {
        let e = go(source, &o).1.unwrap_err();
        assert!(e.message.contains("refused"), "{source}: {e}");
    }
    assert!(!dir.0.join("x.txt").exists());
    let (_, r) = go(
        "file.write_csv(\"sub/a.csv\", [[\"a,b\", 1], [(), 2.5]]);",
        &o,
    );
    assert_eq!(r, Ok(()));
    assert_eq!(
        std::fs::read_to_string(inside.join("sub/a.csv")).unwrap(),
        "\"a,b\",1\r\n,2.5\r\n"
    );
    // No way to reach the interpreter's own file or code loading.
    for source in ["import \"x\" as x;", "eval(\"1\");"] {
        assert!(go(source, &o).1.is_err(), "{source}");
    }
}

#[test]
fn save_load_export_and_import_round_trip() {
    let dir = Dir::new("io");
    let o = options(&dir.0);
    let source = format!(
        r#"{MODEL}
        io.save("m.sfm");
        io.export_deck("m.bdf");
        io.export_deck("m.inp", 1);
        model.clear();
        io.load("m.sfm");
        print(model.count("node"));
        io.import_deck("m.bdf");
        print(model.count("element"));
        "#
    );
    let (h, r) = go(&source, &o);
    assert_eq!(r, Ok(()), "{}", h.text());
    assert!(dir.0.join("m.inp").is_file() && h.model.nodes.len() == 4);
}

#[test]
fn results_and_calculators() {
    let h = ok(&format!(
        r#"{MODEL}
        let s = results.add_set("Mine");
        results.add_vector(s, "Margin", "node", [2, 1], [0.5, -0.25]);
        print(results.min(s, "Margin").id);
        print(results.max(s, "Margin").value);
        print(results.value(s, "Margin", 3));
        print(strength.margin(100, 300, 1.5));
        print(strength.static_check(#{{xx: 100.0}}, 300, 450, #{{}}).yield_margin);
        print(strength.column(500, 8, 1, 72000, 270).stress > 0.0);
        print(strength.plate_buckling(400, 150, 2, 72000, 0.33).nx_cr > 0.0);
        print(strength.bolt_group([[0,0],[10,0]], [100,0,0], [0,0,0], [5,0,0]).shares.len());
        print(strength.rainflow([0, 5, -3, 4, -5, 2]).cycles.len() > 0);
        print(strength.fastener(100, 0, 0, 200, 200).margin);
        "#
    ));
    let out: Vec<&str> = h.messages.iter().map(|m| m.1.as_str()).collect();
    assert_eq!(
        out,
        ["1", "0.5", "", "1.0", "2.0", "true", "true", "2", "true", "1.0"]
    );
}

#[test]
fn app_functions_say_they_need_the_application_and_args_arrive() {
    assert!(fails("app.fit();")
        .message
        .contains("needs the FEMOS application"));
    let dir = Dir::new("args");
    let mut o = options(&dir.0);
    o.args.insert("k".into(), "v".into());
    let (h, r) = go(
        "print(args.k); print(args.len()); exit(); print(\"no\");",
        &o,
    );
    assert_eq!(r, Ok(()));
    assert_eq!(h.text(), "v\n1");
    assert_eq!(h.model(), &Default::default());
}

#[test]
fn a_recorded_difference_replays_to_the_same_model() {
    let first = ok(MODEL).model;
    let mut second = first.clone();
    second.title = "A \"quoted\"\\ title".into();
    second.units = "N, mm".into();
    second.nodes.get_mut(&2).unwrap().xyz = [1.0 / 3.0, 1e20, -2.5e-9];
    second.groups.clear();
    second.load_sets.get_mut(&1).unwrap().loads.pop();
    second.passthrough.push(sf_model::Passthrough {
        dialect: sf_model::Dialect::Nastran,
        text: "PARAM,X,1\n$ y".into(),
    });
    let demo =
        ok("let a = model.add_isotropic(\"x\", 1, 0.3, 0); model.add_shell_property(\"y\", a, 1);")
            .model;
    for (from, to) in [
        (Default::default(), first.clone()),
        (first.clone(), second.clone()),
        (second, demo),
        (first, Default::default()),
    ] {
        let script = sf_script::record::changes(&from, &to).join("\n");
        let dir = Dir::new("replay");
        let host = Rc::new(RefCell::new(MemoryHost {
            model: from,
            ..MemoryHost::default()
        }));
        assert_eq!(run(&host, &script, &options(&dir.0)), Ok(()), "{script}");
        assert_eq!(host.borrow().model, to, "{script}");
    }
}

#[test]
fn the_reference_is_up_to_date() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/scripting-api.md");
    let now = sf_script::docs::markdown();
    if std::env::var_os("SF_SCRIPT_BLESS").is_some() {
        std::fs::write(&path, &now).unwrap();
    }
    let kept = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(kept == now, "docs/scripting-api.md is out of date: run `cargo test -p sf-script` with SF_SCRIPT_BLESS=1");
}

#[test]
fn every_registered_function_is_in_the_reference() {
    let reference = sf_script::docs::markdown();
    for d in sf_script::documented() {
        let name = if d.object.is_empty() {
            d.signature.to_string()
        } else {
            format!("{}.{}", d.object, d.signature)
        };
        assert!(reference.contains(&format!("### `{name}`")), "{name}");
    }
}
