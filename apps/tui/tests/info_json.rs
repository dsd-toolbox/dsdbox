//! `dsdbox info --json`: the output must match docs/info-json.schema.json (schema 1), and one disc has a golden file.
//!
//! The schema is checked with the small validator below, which covers exactly the keywords the schema file uses
//! (type, const, enum, minimum, required, properties, additionalProperties, items, oneOf, $ref to #/$defs). It fails
//! on any keyword it does not know, so the schema file cannot grow past what is checked here unnoticed.

use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn info_json(iso: &str) -> Value {
    let o = Command::new(env!("CARGO_BIN_EXE_dsdbox"))
        .args(["info", "--json", root().join("testdata").join(iso).to_str().unwrap()])
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    serde_json::from_slice(&o.stdout).expect("JSON")
}

fn type_ok(t: &str, v: &Value) -> bool {
    match t {
        "object" => v.is_object(),
        "array" => v.is_array(),
        "string" => v.is_string(),
        "boolean" => v.is_boolean(),
        "null" => v.is_null(),
        "integer" => v.is_i64() || v.is_u64(),
        "number" => v.is_number(),
        other => panic!("unknown type {other}"),
    }
}

/// Returns the list of violations of `schema` by `v`.
fn validate(root: &Value, schema: &Value, v: &Value, at: &str, errs: &mut Vec<String>) {
    let s = schema.as_object().expect("schema object");
    for (k, kv) in s {
        match k.as_str() {
            "$schema" | "$id" | "title" | "$defs" => {}
            "$ref" => {
                let name = kv.as_str().unwrap().strip_prefix("#/$defs/").expect("local ref");
                validate(root, &root["$defs"][name], v, at, errs);
            }
            "type" => {
                let ok = match kv {
                    Value::String(t) => type_ok(t, v),
                    Value::Array(ts) => ts.iter().any(|t| type_ok(t.as_str().unwrap(), v)),
                    _ => panic!("bad type"),
                };
                if !ok {
                    errs.push(format!("{at}: type {kv} expected, got {v}"));
                }
            }
            "const" => {
                if v != kv {
                    errs.push(format!("{at}: expected {kv}, got {v}"));
                }
            }
            "enum" => {
                if !kv.as_array().unwrap().contains(v) {
                    errs.push(format!("{at}: {v} not in {kv}"));
                }
            }
            "minimum" => {
                if v.as_f64().is_some_and(|n| n < kv.as_f64().unwrap()) {
                    errs.push(format!("{at}: {v} below {kv}"));
                }
            }
            "required" => {
                if let Some(o) = v.as_object() {
                    for r in kv.as_array().unwrap() {
                        if !o.contains_key(r.as_str().unwrap()) {
                            errs.push(format!("{at}: missing {r}"));
                        }
                    }
                }
            }
            "properties" => {
                if let Some(o) = v.as_object() {
                    for (name, sub) in kv.as_object().unwrap() {
                        if let Some(x) = o.get(name) {
                            validate(root, sub, x, &format!("{at}/{name}"), errs);
                        }
                    }
                }
            }
            "additionalProperties" => {
                if let Some(o) = v.as_object() {
                    let props = s.get("properties").and_then(Value::as_object);
                    for (name, x) in o {
                        if props.is_some_and(|p| p.contains_key(name)) {
                            continue;
                        }
                        match kv {
                            Value::Bool(false) => errs.push(format!("{at}: unexpected member {name}")),
                            Value::Object(_) => validate(root, kv, x, &format!("{at}/{name}"), errs),
                            _ => {}
                        }
                    }
                }
            }
            "items" => {
                if let Some(a) = v.as_array() {
                    for (i, x) in a.iter().enumerate() {
                        validate(root, kv, x, &format!("{at}/{i}"), errs);
                    }
                }
            }
            "oneOf" => {
                let n = kv
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|sub| {
                        let mut e = Vec::new();
                        validate(root, sub, v, at, &mut e);
                        e.is_empty()
                    })
                    .count();
                if n != 1 {
                    errs.push(format!("{at}: {n} of oneOf match"));
                }
            }
            other => panic!("the test validator does not know the keyword {other}"),
        }
    }
}

fn schema() -> Value {
    let p = root().join("docs/info-json.schema.json");
    serde_json::from_slice(&std::fs::read(p).unwrap()).expect("schema is JSON")
}

fn check(doc: &Value) -> Vec<String> {
    let s = schema();
    let mut errs = Vec::new();
    validate(&s, &s, doc, "", &mut errs);
    errs
}

#[test]
fn info_json_of_the_test_iso_matches_the_schema() {
    let doc = info_json("full-text.iso");
    let errs = check(&doc);
    assert!(errs.is_empty(), "{errs:#?}");
    assert_eq!(doc["schema"], 1);
}

#[test]
fn the_validator_rejects_a_changed_document() {
    let good = info_json("full-text.iso");
    let mut extra = good.clone();
    extra["disc"]["new_member"] = Value::from(1);
    assert!(!check(&extra).is_empty());
    let mut missing = good.clone();
    missing["disc"].as_object_mut().unwrap().remove("areas");
    assert!(!check(&missing).is_empty());
    let mut wrong = good.clone();
    wrong["disc"]["areas"][0]["tracks"][0]["number"] = Value::from("1");
    assert!(!check(&wrong).is_empty());
    let mut v2 = good;
    v2["schema"] = Value::from(2);
    assert!(!check(&v2).is_empty());
}

#[test]
fn info_json_carries_the_fields_pysacd_exposed() {
    let d = info_json("full-text.iso");
    let disc = &d["disc"];
    for k in [
        "album_genres",
        "disc_genres",
        "locales",
        "text",
        "date",
        "areas",
        "hybrid",
        "album_set_size",
    ] {
        assert!(disc.get(k).is_some(), "disc.{k}");
    }
    let a = &disc["areas"][0];
    for k in ["playtime", "locales", "text", "tracks", "audio_start_lsn", "audio_end_lsn", "kind"] {
        assert!(a.get(k).is_some(), "area.{k}");
    }
    let t = &a["tracks"][0];
    for k in ["start", "duration", "isrc", "genre", "text", "start_lsn", "length_sectors"] {
        assert!(t.get(k).is_some(), "track.{k}");
    }
    assert_eq!(
        t["start"]["total_frames"],
        t["start"]["minutes"].as_u64().unwrap() * 4500
            + t["start"]["seconds"].as_u64().unwrap() * 75
            + t["start"]["frames"].as_u64().unwrap()
    );
}

#[test]
fn info_json_of_the_test_iso_is_the_golden_file() {
    let mut doc = info_json("full-text.iso");
    // The path is where the checkout is; the rest is the disc.
    doc["path"] = Value::from("testdata/full-text.iso");
    let got = serde_json::to_string_pretty(&doc).unwrap() + "\n";
    let golden = root().join("apps/tui/tests/golden/full-text.info.json");
    if std::env::var_os("DSDBOX_BLESS").is_some() {
        std::fs::write(&golden, &got).unwrap();
    }
    let want = std::fs::read_to_string(&golden).expect("golden file");
    assert_eq!(
        got, want,
        "run with DSDBOX_BLESS=1 to rewrite the golden file after a deliberate change (and bump the schema if the shape changed)"
    );
}

fn run_info(args: &[&str]) -> (std::process::ExitStatus, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_dsdbox"))
        .arg("info")
        .arg("--json")
        .args(args)
        .output()
        .unwrap();
    (o.status, String::from_utf8_lossy(&o.stdout).into_owned())
}

#[test]
fn several_images_given_always_give_an_array_even_when_only_one_can_be_read() {
    let good = root().join("testdata/full-text.iso");
    let good = good.to_str().unwrap();
    let (st, out) = run_info(&[good, "/no/such/image.iso"]);
    assert_eq!(st.code(), Some(1));
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v.as_array().map(Vec::len), Some(1), "{out}");
    let (st, out) = run_info(&[good, good]);
    assert!(st.success());
    assert_eq!(serde_json::from_str::<Value>(&out).unwrap().as_array().map(Vec::len), Some(2));
    let (st, out) = run_info(&["/no/such/image.iso", "/no/such/other.iso"]);
    assert_eq!(st.code(), Some(1));
    assert_eq!(serde_json::from_str::<Value>(&out).unwrap().as_array().map(Vec::len), Some(0));
}

#[test]
fn one_image_given_gives_an_object_or_nothing() {
    let good = root().join("testdata/full-text.iso");
    let (st, out) = run_info(&[good.to_str().unwrap()]);
    assert!(st.success());
    let v: Value = serde_json::from_str(&out).unwrap();
    assert!(v.is_object());
    assert_eq!(v["path"], good.to_str().unwrap());
    let (st, out) = run_info(&["/no/such/image.iso"]);
    assert_eq!(st.code(), Some(1));
    assert!(out.trim().is_empty(), "{out}");
}
