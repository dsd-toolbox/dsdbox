//! Every `Effect` is carried out by the desktop and by the terminal app. The compiler asks for a match arm, but takes an
//! empty one, a `_ =>` or an "unsupported" answer, and the click then does nothing. So this reads the sources.
//! The other names of the desktop app (commands, events) are checked in apps/tauri/tests/shell-contract.test.js.

const MODEL: &str = include_str!("../src/copy.rs");
const LIBRARY_MODEL: &str = include_str!("../src/library.rs");
const DESKTOP: &str = include_str!("../../../apps/tauri/src-tauri/src/copy_page.rs");
/// The Library page is in the desktop app only.
const DESKTOP_LIBRARY: &str = include_str!("../../../apps/tauri/src-tauri/src/library_page.rs");
const TERMINAL: &str = include_str!("../../../apps/tui/src/core_engine.rs");
/// The terminal's screen, which shows the notices itself.
const TERMINAL_SCREEN: &str = include_str!("../../../apps/tui/src/model.rs");

/// An effect and the calls that carry it out.
type Wanted = (&'static str, &'static [&'static str]);

/// What has to be in the handler of each effect. A new effect gets a line here.
const ENGINE: [Wanted; 8] = [
    ("Probe", &[".probe_iso(", ".probe_ps3("]),
    ("Lookup", &[".lookup_iso(", ".lookup_ps3("]),
    ("CancelLookup", &[".lookup_cancel("]),
    ("CheckExisting", &[".check_existing("]),
    ("Submit", &[".submit("]),
    ("Cancel", &[".cancel("]),
    ("Play", &[".play_iso(", ".play_ps3("]),
    ("StopPlaying", &[".stop_playing("]),
];
const DESKTOP_NOTICE: Wanted = ("Notice", &[".emit(\"notice\""]);
const TERMINAL_NOTICE: Wanted = ("Notice", &["self.notice = Some("]);
const LIBRARY: [Wanted; 5] = [
    ("FindSacdfs", &[".find_sacdfs("]),
    ("Mount", &[".mount.start("]),
    ("Unmount", &[".mount.stop("]),
    ("ReadLogin", &[".login_mount("]),
    ("SetLogin", &[".set_login_mount("]),
];

/// The source without its tests and `//` comments.
fn code(source: &str) -> String {
    let source = source.split("#[cfg(test)]\nmod ").next().unwrap();
    source.lines().map(|l| l.split("//").next().unwrap().to_owned() + "\n").collect()
}

fn ident(text: &str) -> &str {
    text.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap()
}

/// The variants of `Effect`, by the layout rustfmt gives them.
fn effects(model: &str) -> Vec<String> {
    let model = code(model);
    let body = model.split("pub enum Effect {\n").nth(1).expect("enum Effect");
    let body = body.split("\n}").next().unwrap();
    let variants = body.lines().filter_map(|l| l.strip_prefix("    ")).map(ident);
    variants.filter(|v| !v.is_empty()).map(str::to_owned).collect()
}

/// The match arms of `effect`, and the free functions of the file that they call.
fn handler(source: &str, effect: &str) -> String {
    let arms: String = source
        .split("Effect::")
        .skip(1)
        .filter(|arm| ident(arm) == effect)
        .map(|arm| arm.split("\n    }\n").next().unwrap()) // the last arm ends with its method
        .collect();
    let functions = source.split("\nfn ").skip(1).map(|f| f.split("\n}\n").next().unwrap());
    let called: String = functions.filter(|f| arms.contains(&format!("{}(", ident(f)))).collect();
    arms + &called
}

/// What `source` leaves out of `wanted`, as "Effect: call".
fn missing(source: &str, wanted: &[Wanted]) -> Vec<String> {
    let source = code(source);
    let mut out = vec![];
    for (effect, calls) in wanted {
        let handler = handler(&source, effect);
        out.extend(calls.iter().filter(|c| !handler.contains(**c)).map(|c| format!("{effect}: {c}")));
    }
    out
}

/// Each front end's sources with what they have to handle.
fn shells() -> [(&'static str, &'static str, Vec<Wanted>); 4] {
    let mut desktop = ENGINE.to_vec();
    desktop.push(DESKTOP_NOTICE);
    [
        ("desktop", DESKTOP, desktop),
        ("desktop Library page", DESKTOP_LIBRARY, LIBRARY.to_vec()),
        ("terminal", TERMINAL, ENGINE.to_vec()),
        ("terminal screen", TERMINAL_SCREEN, vec![TERMINAL_NOTICE]),
    ]
}

#[test]
fn every_effect_is_in_the_table() {
    let mut table: Vec<_> = ENGINE.iter().map(|(effect, _)| *effect).collect();
    table.push(DESKTOP_NOTICE.0);
    assert_eq!(effects(MODEL), table, "the effects of copy.rs and the table of this test");
    let table = LIBRARY.map(|(effect, _)| effect);
    assert_eq!(
        effects(LIBRARY_MODEL),
        table,
        "the effects of library.rs and the table of this test"
    );
}

#[test]
fn both_apps_carry_out_every_effect() {
    for (name, source, wanted) in shells() {
        assert_eq!(missing(source, &wanted), Vec::<String>::new(), "not handled by the {name} app");
    }
}

/// The check itself: any one handler that goes away is noticed.
#[test]
fn a_dropped_handler_is_found() {
    for (name, source, wanted) in shells() {
        for (effect, calls) in &wanted {
            for call in *calls {
                let found = missing(&source.replace(call, "nothing("), &wanted);
                assert_eq!(found, [format!("{effect}: {call}")], "{name}");
            }
            // the arm is gone and a `_ => {}` took its place
            let gone = source
                .replace(&format!("Effect::{effect}("), "_(")
                .replace(&format!("Effect::{effect} "), "_ ");
            let all: Vec<_> = calls.iter().map(|call| format!("{effect}: {call}")).collect();
            assert_eq!(missing(&gone, &wanted), all, "{name}");
        }
    }
}
