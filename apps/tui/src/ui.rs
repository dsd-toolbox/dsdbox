//! Rendering. Uses the terminal's default fg/bg plus one accent (cyan); NO_COLOR drops the accent
//! and relies on bold/dim/reverse only. Gauges are plain block characters, no background colours.

use crate::app::*;
use crate::lineedit::LineEdit;
use crate::model::*;
use crate::runs;
use crate::upsample::{self, Target, KEYS};
use dsdbox_app::copy::PromptView;
use dsdbox_core::{Outcome, Run};
use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph, Row, Table, TableState, Wrap},
    Frame,
};

struct Th {
    color: bool,
    ascii: bool,
}
impl Th {
    fn g(&self, uni: &'static str, asc: &'static str) -> &'static str {
        if self.ascii {
            asc
        } else {
            uni
        }
    }
    /// A text of the app model, for this terminal.
    fn words(&self, s: &str) -> String {
        if self.ascii {
            s.replace('…', "...").replace('·', "-")
        } else {
            s.to_string()
        }
    }
    fn border(&self) -> ratatui::symbols::border::Set<'static> {
        if self.ascii {
            ratatui::symbols::border::Set {
                top_left: "+",
                top_right: "+",
                bottom_left: "+",
                bottom_right: "+",
                vertical_left: "|",
                vertical_right: "|",
                horizontal_top: "-",
                horizontal_bottom: "-",
            }
        } else {
            ratatui::symbols::border::ROUNDED
        }
    }
    fn block(&self, style: Style) -> Block<'static> {
        Block::bordered().border_set(self.border()).border_style(style)
    }
    fn accent(&self) -> Style {
        if self.color {
            Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD)
        } else {
            Style::new().add_modifier(Modifier::BOLD)
        }
    }
    fn dim(&self) -> Style {
        Style::new().add_modifier(Modifier::DIM)
    }
    fn bold(&self) -> Style {
        Style::new().add_modifier(Modifier::BOLD)
    }
    fn sel(&self) -> Style {
        Style::new().add_modifier(Modifier::REVERSED)
    }
    fn key(&self) -> Style {
        self.accent()
    }
}

fn gauge(th: &Th, pct: f64, w: usize) -> String {
    let inner = w.saturating_sub(5).max(3);
    let n = ((pct / 100.0) * inner as f64).round() as usize;
    format!(
        "{}{} {:>3}%",
        th.g("█", "#").repeat(n.min(inner)),
        th.g("░", "-").repeat(inner - n.min(inner)),
        pct.round() as u32
    )
}

fn trunc(th: &Th, s: &str, w: usize) -> String {
    if s.chars().count() <= w {
        s.to_string()
    } else if th.ascii && w > 3 {
        let t: String = s.chars().take(w - 3).collect();
        format!("{}...", t)
    } else if w > 1 && !th.ascii {
        let t: String = s.chars().take(w - 1).collect();
        format!("{}…", t)
    } else {
        s.chars().take(w).collect()
    }
}

fn center(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    }
}

pub fn draw(f: &mut Frame, app: &mut App) {
    let th = Th {
        color: app.color,
        ascii: app.ascii,
    };
    let area = f.area();
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(3), Constraint::Length(1)])
        .split(area);
    let nav_w = if area.width >= 70 {
        20
    } else if area.width >= 50 {
        16
    } else {
        12
    };
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(nav_w), Constraint::Min(10)])
        .split(rows[0]);
    draw_nav(f, app, &th, cols[0]);
    draw_main(f, app, &th, cols[1]);
    draw_status(f, app, &th, rows[1]);
    match &mut app.overlay {
        Overlay::Help => draw_help(f, &app.model, &th, area),
        Overlay::FirstSteps => draw_first_steps(f, app.model.out_dir(), &th, area),
        Overlay::Details(d) => draw_details(f, d, &th, area),
        Overlay::Name(e) => draw_name(f, e, &th, area),
        Overlay::Sure(s) => draw_sure(f, s, &th, area),
        Overlay::Browser(b) => draw_browser(f, b, &th, area),
        Overlay::Ps3(e) => draw_ps3(f, e, app.model.disc.view.ps3_note, &th, area),
        Overlay::None => {}
    }
    if let Some(p) = app.prompt() {
        draw_prompt(f, p, app.marked_answer(p), &th, area);
    }
}

fn input_line<'a>(th: &Th, label: &'a str, e: &LineEdit, active: bool) -> Line<'a> {
    let (a, b) = e.split();
    let mut v = vec![Span::styled(label, th.dim()), Span::raw(a.to_string())];
    if active {
        let mut rest = b.chars();
        match rest.next() {
            Some(c) => {
                v.push(Span::styled(c.to_string(), th.sel()));
                v.push(Span::raw(rest.as_str().to_string()));
            }
            None => v.push(Span::styled(" ", th.sel())),
        }
    } else {
        v.push(Span::raw(b.to_string()));
    }
    Line::from(v)
}

fn draw_ps3(f: &mut Frame, e: &Ps3Edit, note: &str, th: &Th, area: Rect) {
    let r = center(area, 50, 10);
    f.render_widget(Clear, r);
    let blk = th.block(th.accent()).title(" PS3 / SACD Ripper ");
    let inner = blk.inner(r);
    f.render_widget(blk, r);
    let mut lines = vec![
        input_line(th, "Address  ", &e.host, e.field == 0),
        input_line(th, "Port     ", &e.port, e.field == 1),
        Line::raw(""),
        Line::styled(
            format!("Tab switches field   {}{} move cursor", th.g("←", "<"), th.g("→", ">")),
            th.dim(),
        ),
        Line::styled("Enter connect   Esc cancel", th.dim()),
    ];
    lines.extend(wrap(note, inner.width as usize).into_iter().map(|l| Line::styled(l, th.dim())));
    f.render_widget(Paragraph::new(lines), inner);
}

fn draw_nav(f: &mut Frame, app: &mut App, th: &Th, area: Rect) {
    let focused = app.focus == Focus::Nav;
    let blk = th
        .block(if focused { th.accent() } else { th.dim() })
        .title(Span::styled(" dsdbox ", if focused { th.accent() } else { th.bold() }));
    let inner = blk.inner(area);
    f.render_widget(blk, area);
    app.nav_rect = (area.x + area.width, inner.y, PAGES.len() as u16);
    let mut lines = vec![];
    for (i, p) in PAGES.iter().enumerate() {
        let cur = *p == app.model.page;
        let label = format!(" {} {}", i + 1, p.title());
        let label = trunc(th, &label, inner.width as usize);
        let style = if cur && focused {
            th.sel()
        } else if cur {
            th.accent()
        } else {
            Style::new()
        };
        let pad = " ".repeat((inner.width as usize).saturating_sub(label.chars().count()));
        lines.push(Line::styled(
            format!("{}{}", label, if cur && focused { pad } else { String::new() }),
            style,
        ));
    }
    f.render_widget(Paragraph::new(lines), inner);
}

fn draw_status(f: &mut Frame, app: &App, th: &Th, area: Rect) {
    let ud = th.g("↑↓", "Up/Dn");
    let hint: Vec<(&str, &str)> = match (&app.overlay, app.focus) {
        _ if app.prompt().is_some() => vec![(ud, "move"), ("Enter", "choose"), ("Esc", "cancel")],
        (Overlay::Browser(b), _) if b.in_input => vec![("Tab", "complete"), ("Enter", "open/add"), ("Esc", "list")],
        (Overlay::Browser(b), _) if b.purpose.multi() => vec![
            ("type", "find"),
            (ud, "move"),
            ("Space/Ins", "mark"),
            ("Ctrl+A", "all"),
            ("Enter", "add"),
            (th.g("←", "<"), "up"),
            ("/", "path"),
            ("Esc", "clear/close"),
        ],
        (Overlay::Browser(b), _) if b.purpose == Purpose::OutDir => vec![
            ("type", "find"),
            (ud, "move"),
            ("Enter", "open"),
            ("Ctrl+O", "choose"),
            (th.g("←", "<"), "up"),
            ("Esc", "clear/close"),
        ],
        (Overlay::Browser(_), _) => vec![
            ("type", "find"),
            (ud, "move"),
            ("Enter", "open/pick"),
            (th.g("←", "<"), "up"),
            ("/", "type path"),
            ("Esc", "clear/close"),
        ],
        (Overlay::Ps3(_), _) => vec![("Tab", "field"), ("Enter", "connect"), ("Esc", "cancel")],
        (Overlay::Help, _) => vec![("f", "first steps"), ("any other key", "close")],
        (Overlay::FirstSteps, _) => vec![("1-5", "go to page"), ("any other key", "close")],
        (Overlay::Details(_), _) => vec![(ud, "scroll"), ("Esc", "close")],
        (Overlay::Name(_), _) => vec![("Enter", "save"), ("Esc", "cancel")],
        (Overlay::Sure(_), _) => vec![("y", "remove"), ("Esc", "keep")],
        (_, Focus::Nav) => vec![
            (ud, "page"),
            ("Tab/Enter", "to page"),
            ("1-5", "jump"),
            ("?", "help"),
            ("q", "quit"),
        ],
        (_, Focus::Main) => match app.model.page {
            Page::Disc if app.model.disc.listening() => vec![
                (ud, "field"),
                ("Space", if app.model.disc.playing() { "stop" } else { "play" }),
                ("Enter", "choose"),
                ("t", "source"),
                ("i/e", "ISO/PS3"),
                ("c", "connect"),
                ("o", "output"),
                ("f", "format"),
                ("a", "area"),
                ("x", "cancel"),
                ("?", "help"),
            ],
            Page::Disc => vec![
                (ud, "field"),
                ("Enter", "choose"),
                ("t", "source"),
                ("i/e", "ISO/PS3"),
                ("c", "connect"),
                ("o", "output"),
                ("f", "format"),
                ("a", "area"),
                ("Enter", "copy"),
                ("x", "cancel"),
                ("?", "help"),
            ],
            Page::Upsample => vec![
                ("a", "add"),
                ("o", "output"),
                ("p", "preset"),
                ("f/n/u/g", "settings"),
                ("s", "start"),
                ("c", "cancel"),
                ("r", "retry"),
                ("x", "clear"),
                ("?", "help"),
            ],
            Page::Convert => vec![
                ("a", "add"),
                ("o", "output"),
                ("p", "preset"),
                ("s", "start"),
                ("c", "cancel"),
                ("r", "retry"),
                ("x", "clear"),
                ("?", "help"),
            ],
            Page::Results => vec![
                (ud, "select"),
                ("Enter", "details"),
                ("n", "name"),
                ("r", "run again"),
                ("o", "folder"),
                ("d", "remove"),
                ("?", "help"),
            ],
            Page::Measure => vec![
                ("v", "converter"),
                ("p", "profile"),
                ("r", "run"),
                ("x", "cancel"),
                ("Tab", "nav"),
                ("?", "help"),
            ],
        },
    };
    let mut spans = vec![];
    for (k, v) in hint {
        spans.push(Span::styled(k, th.key()));
        spans.push(Span::styled(format!(" {}  ", v), th.dim()));
    }
    let toast = app.toast.as_ref().map(|t| t.0.clone());
    let tw = toast
        .as_ref()
        .map(|t| t.chars().count() + 2)
        .unwrap_or(0)
        .min(area.width as usize / 2);
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(1), Constraint::Length(tw as u16)])
        .split(area);
    f.render_widget(Paragraph::new(Line::from(spans)), cols[0]);
    if let Some(t) = toast {
        f.render_widget(
            Paragraph::new(Line::styled(format!(" {}", trunc(th, &t, tw.saturating_sub(1))), th.accent())).alignment(Alignment::Right),
            cols[1],
        );
    }
}

fn draw_main(f: &mut Frame, app: &mut App, th: &Th, area: Rect) {
    let focused = app.focus == Focus::Main;
    let page = app.model.page;
    let blk = th.block(if focused { th.accent() } else { th.dim() }).title(Span::styled(
        format!(" {} ", page.title()),
        if focused { th.accent() } else { th.bold() },
    ));
    let inner = blk.inner(area);
    f.render_widget(blk, area);
    let inner = Rect {
        x: inner.x + 1,
        width: inner.width.saturating_sub(2),
        ..inner
    };
    let parts = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(1)])
        .split(inner);
    f.render_widget(
        Paragraph::new(Line::styled(trunc(th, page.subtitle(), parts[0].width as usize), th.dim())),
        parts[0],
    );
    let body = parts[1];
    match page {
        Page::Disc => draw_disc(f, app, th, body),
        Page::Convert | Page::Upsample => draw_queue(f, app, th, body, focused),
        Page::Results => draw_results(f, app, th, body, focused),
        Page::Measure => draw_measure(f, app, th, body),
    }
}

fn btn<'a>(th: &Th, key: &'a str, label: &'a str, on: bool) -> Vec<Span<'a>> {
    if on {
        vec![Span::styled(format!("[{}]", key), th.key()), Span::raw(format!(" {}   ", label))]
    } else {
        vec![Span::styled(format!("[{}] {}   ", key, label), th.dim())]
    }
}

fn pick(th: &Th, s: &str) -> String {
    format!("{} {} {}", th.g("◂", "<"), s, th.g("▸", ">"))
}

/// Breaks a text into lines of at most `w` characters, at spaces.
fn wrap(s: &str, w: usize) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for word in s.split_whitespace() {
        match out.last_mut() {
            Some(l) if l.chars().count() + 1 + word.chars().count() <= w => {
                l.push(' ');
                l.push_str(word);
            }
            _ => out.push(word.to_string()),
        }
    }
    out
}

/// What the waiting files will take, and the most important warning, if there is one.
fn estimate_text(m: &Model) -> Option<(String, Option<String>)> {
    let e = m.estimate()?;
    let files = |n: usize| if n == 1 { "file" } else { "files" };
    let mut s = format!("Estimated output: {}, {}", fmt_size(e.bytes), fmt_long(e.seconds));
    if let Some(free) = e.free {
        s.push_str(&format!("; {} free", fmt_size(free)));
    }
    let unknown = e.files.iter().filter(|f| !f.known).count();
    if unknown > 0 {
        s.push_str(&format!("; {unknown} {} of unknown length not counted", files(unknown)));
    }
    s.push('.');
    let to = m.upsample_target();
    let long = e.files.iter().filter(|f| upsample::too_long(to, f)).count();
    let warn = if long > 0 {
        let are = if long == 1 { "is" } else { "are" };
        let advice = if matches!(to, Target::Pcm(_)) {
            "Choose a lower rate or split the file."
        } else {
            "Split the file."
        };
        Some(format!(
            "{long} {} {are} too long and will fail: this needs a WAV file above 4 GB. {advice}",
            files(long)
        ))
    } else if !e.fits {
        Some("This does not fit on the disk. Choose another folder, a lower rate or fewer files.".into())
    } else if e.large {
        Some("This is more than 20 GB.".into())
    } else {
        None
    };
    Some((s, warn))
}

/// One line about the selected Upsample file: what it will take, or what the limiter did.
fn selected_text(m: &Model, row: usize) -> Option<String> {
    let it = m.upsample.files.get(row)?;
    if let (State::Done, Some(c)) = (it.state, &it.counts) {
        return Some(c.clone());
    }
    let e = m.file_estimate(row)?;
    Some(if !e.known {
        "length unknown".into()
    } else if upsample::too_long(m.upsample_target(), e) {
        "too long".into()
    } else if e.bytes == 0 {
        "already there, will be skipped".into()
    } else {
        format!("{}, {}", fmt_size(e.bytes), fmt_long(e.seconds))
    })
}

fn mark(th: &Th, s: State) -> &'static str {
    match s {
        State::Done => th.g("✓ ", "+ "),
        State::Failed => th.g("✗ ", "x "),
        State::Cancelled => th.g("– ", "- "),
        State::Running => th.g("▶ ", "> "),
        State::Queued => th.g("· ", ". "),
    }
}

fn draw_queue(f: &mut Frame, app: &mut App, th: &Th, area: Rect, focused: bool) {
    let page = app.model.page;
    let si = if page == Page::Convert { 0 } else { 1 };
    let q = app.model.queue(page).unwrap();
    let wide = area.width >= 84;
    let up = page == Page::Upsample;
    // the Upsample page has longer labels
    let lw = if up { 22 } else { 8 };
    let mut head = vec![Line::from(vec![
        Span::styled(format!("{:<lw$}", "Preset"), th.dim()),
        Span::styled(pick(th, q.preset_name()), th.bold()),
        Span::styled("   (p)", th.dim()),
    ])];
    let w = area.width as usize;
    if up {
        let to = app.model.upsample_target();
        for key in KEYS {
            let Some(words) = app.model.upsample_set.chosen(to, key) else {
                continue;
            };
            head.push(Line::from(vec![
                Span::styled(format!("{:<lw$}", key.label(to)), th.dim()),
                Span::raw(pick(th, &trunc(th, words, w.saturating_sub(lw + 10)))),
                Span::styled(format!("   ({})", key.letter()), th.dim()),
            ]));
        }
    }
    {
        let od = match app.model.out_dir() {
            "" => "Not chosen (default used)",
            d => d,
        };
        head.push(Line::from(vec![
            Span::styled(format!("{:<lw$}", "Output"), th.dim()),
            Span::raw(trunc(th, od, w.saturating_sub(lw + if up { 6 } else { 4 }))),
            Span::styled("   (o)", th.dim()),
        ]));
    }
    let sel = app.sel[si].min(q.files.len().saturating_sub(1));
    let selected = if up { selected_text(&app.model, sel) } else { None };
    if up {
        if matches!(app.model.upsample_target(), Target::Pcm(_)) {
            head.push(Line::styled(
                trunc(th, "PCM output is 24-bit and needs a DSD64 input (DSF or DFF).", w),
                th.dim(),
            ));
        }
        if let Some((text, warn)) = estimate_text(&app.model) {
            head.extend(wrap(&text, w).into_iter().map(Line::raw));
            head.extend(warn.iter().flat_map(|s| wrap(s, w)).map(|l| Line::styled(l, th.accent())));
        } else if app.model.estimating() {
            head.push(Line::styled(format!("Estimating{}", th.g("…", "...")), th.dim()));
        }
    }
    // the files need the space more on a small terminal
    if !up || area.height >= 18 {
        head.push(Line::raw(""));
    }
    let hh = head.len() as u16;
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(hh),
            Constraint::Length(if area.width >= 84 { 2 } else { 3 }),
            Constraint::Min(2),
            Constraint::Length(u16::from(selected.is_some())),
        ])
        .split(area);
    f.render_widget(Paragraph::new(head), rows[0]);
    if let (Some(s), Some(it)) = (selected, q.files.get(sel)) {
        let name = trunc(th, &it.name, w.saturating_sub(s.chars().count() + 2));
        f.render_widget(
            Paragraph::new(Line::from(vec![Span::styled(format!("{name}: "), th.dim()), Span::raw(s)])),
            rows[3],
        );
    }

    if q.files.is_empty() {
        f.render_widget(
            Paragraph::new(vec![
                Line::styled("The queue is empty.", th.dim()),
                Line::from(vec![Span::raw("Press "), Span::styled("a", th.key()), Span::raw(" to add files.")]),
            ]),
            rows[2],
        );
    } else {
        let gw: u16 = if wide { 17 } else { 15 };
        let mut widths = vec![Constraint::Min(12), Constraint::Length(8)];
        let mut hdr = vec!["Name", "Size"];
        if wide {
            widths.push(Constraint::Length(23));
            hdr.push("Preset");
        }
        widths.push(Constraint::Length(gw));
        widths.push(Constraint::Length(11));
        hdr.push("Progress");
        hdr.push("State");
        let trows: Vec<Row> = q
            .files
            .iter()
            .map(|it| {
                let mut c = vec![it.name.clone(), fmt_size(it.size)];
                if wide {
                    c.push(it.preset.clone().unwrap_or_else(|| q.preset_name().to_string()));
                }
                c.push(gauge(th, it.pct, gw as usize));
                c.push(format!("{}{}", mark(th, it.state), it.state.label()));
                Row::new(c)
            })
            .collect();
        let t = Table::new(trows, widths)
            .header(Row::new(hdr).style(th.accent()))
            .row_highlight_style(if focused { th.sel() } else { Style::new() })
            .column_spacing(1);
        let mut ts = TableState::default().with_selected(Some(sel));
        f.render_stateful_widget(t, rows[2], &mut ts);
    }
    let mut sp = vec![];
    sp.extend(btn(th, "s", "Start", !q.running && q.has(State::Queued)));
    sp.extend(btn(th, "c", "Cancel", q.running));
    sp.extend(btn(th, "r", "Retry", q.has(State::Failed) || q.has(State::Cancelled)));
    sp.extend(btn(th, "x", "Remove completed", q.has(State::Done)));
    sp.extend(btn(th, "d", "Remove", !q.files.is_empty()));
    sp.extend(btn(th, "a", "Add files", true));
    if q.has(State::Failed) {
        sp.extend(btn(th, "e", "Show error", true));
    }
    f.render_widget(Paragraph::new(Line::from(sp)).wrap(Wrap { trim: true }), rows[1]);
}

fn kv<'a>(th: &Th, k: &'a str, v: Span<'a>) -> Line<'a> {
    Line::from(vec![Span::styled(format!("{:<18}", k), th.dim()), v])
}

fn draw_disc(f: &mut Frame, app: &mut App, th: &Th, area: Rect) {
    let d = &app.model.disc;
    let v = &d.view;
    // the focused row's label is highlighted, with a pointer, so Enter's target is visible
    let lab = |row: DiscRow, text: &'static str| -> Span<'static> {
        if d.row == row {
            Span::styled(format!("{}{}", th.g("▸", ">"), text), th.sel())
        } else {
            Span::styled(format!(" {}", text), th.dim())
        }
    };
    let mut tabs = vec![];
    for s in &v.sources {
        tabs.push(Span::styled(format!(" {} ", s.label), if s.selected { th.sel() } else { th.dim() }));
        tabs.push(Span::raw(" "));
    }
    tabs.push(Span::styled("  (t)", th.dim()));
    let mut head = vec![Line::from(tabs), Line::raw("")];
    let w = area.width as usize;
    let reading = vec![Span::styled(th.words(&v.hint), th.accent())];
    if !d.ps3() {
        head.push(Line::from(vec![
            lab(DiscRow::Source, "ISO     "),
            Span::raw(if v.iso_path.is_empty() {
                "No ISO chosen".to_string()
            } else {
                trunc(th, &v.iso_path, w.saturating_sub(24))
            }),
            Span::styled("   (Enter or i) browse", th.dim()),
        ]));
        head.push(Line::from(if v.loading {
            reading
        } else {
            btn(th, "c", "Read again", !v.iso_path.is_empty())
        }));
    } else {
        head.push(Line::from(vec![
            lab(DiscRow::Source, "Address "),
            Span::raw(if v.host.is_empty() {
                "(not set)".to_string()
            } else {
                v.host.clone()
            }),
            Span::styled("  Port ", th.dim()),
            Span::raw(v.port.clone()),
            Span::styled("   (e) edit", th.dim()),
        ]));
        head.push(Line::from(if v.loading {
            reading
        } else {
            let mut b = btn(th, "c", "Connect", true);
            if v.disc.is_some() {
                b.push(Span::styled(format!("{} connected", th.g("●", "*")), th.accent()));
            }
            b
        }));
    }
    if let Some(l) = v.disc.as_ref().map(|i| &i.lookup).filter(|l| !l.is_empty()) {
        head.push(Line::styled(trunc(th, &th.words(l), w.saturating_sub(2)), th.dim()));
    }
    head.push(Line::raw(""));
    let hh = head.len() as u16;
    let foot_h = if v.progress.is_some() || v.result.is_some() { 4 } else { 3 };
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(hh), Constraint::Min(0), Constraint::Length(foot_h)])
        .split(area);
    f.render_widget(Paragraph::new(head), rows[0]);
    if let (Some(info), true) = (&v.disc, rows[1].height >= 3) {
        let blk = th.block(th.dim()).title(Span::styled(" Disc ", th.bold()));
        let inner = blk.inner(rows[1]);
        f.render_widget(blk, rows[1]);
        let fact = |label: &str, text: &str| {
            let text = trunc(th, text, (inner.width as usize).saturating_sub(9));
            Line::from(vec![Span::styled(format!("{label:<9}"), th.dim()), Span::raw(text)])
        };
        let mut lines = vec![Line::styled(info.title.clone(), th.bold())];
        if !info.artist.is_empty() {
            lines.push(fact("Artist", &info.artist));
        }
        lines.push(fact("Areas", &info.areas));
        if !info.shown.is_empty() {
            let areas: Vec<String> = info
                .shown
                .iter()
                .map(|a| format!("{}: {}, {}", a.name, a.count, a.length))
                .collect();
            lines.push(fact("To copy", &areas.join("; ")));
        }
        if !info.note.is_empty() {
            lines.push(Line::styled(th.words(&info.note), th.dim()));
        }
        let tracks = d.tracks();
        let tr_rows = (inner.height as usize).saturating_sub(lines.len() + 1);
        if tr_rows >= 2 && !tracks.is_empty() {
            lines.push(Line::styled(
                format!("{:<3} {:<18} {:<13} {}", "#", "Title", "Area", "Length"),
                th.accent(),
            ));
            // the marked track stays in sight
            let top = (d.track + 1).saturating_sub(tr_rows);
            for (i, (area, t)) in tracks.into_iter().enumerate().skip(top).take(tr_rows) {
                let mark = if t.play.is_some() && d.track == i { th.g("▸", ">") } else { " " };
                let mut line = Line::raw(format!(
                    "{:<3}{}{:<18} {:<13} {}",
                    t.number,
                    mark,
                    trunc(th, &t.title, 18),
                    area.name,
                    t.length
                ));
                if let Some(status) = t.play.as_ref().map(|p| p.status).filter(|s| !s.is_empty()) {
                    line.push_span(Span::styled(format!(" {} {}", th.g("▶", "*"), th.words(status)), th.accent()));
                }
                if d.row == DiscRow::Track && d.track == i {
                    line = line.style(th.sel());
                }
                lines.push(line);
            }
        }
        f.render_widget(Paragraph::new(lines), inner);
    } else if v.disc.is_none() && !v.loading {
        let style = if v.failed { th.accent() } else { th.dim() };
        f.render_widget(
            Paragraph::new(Line::styled(th.words(&v.hint), style)).wrap(Wrap { trim: true }),
            rows[1],
        );
    }
    let od = if v.out_dir.is_empty() { "default" } else { &v.out_dir };
    let area_txt = match chosen(d.areas()) {
        "" => String::new(),
        a => format!(
            "{}Area {}  (a)   ",
            if d.row == DiscRow::Area { th.g("▸", ">") } else { "" },
            pick(th, a)
        ),
    };
    let mut foot = vec![
        Line::from(vec![
            lab(DiscRow::Output, "Output  "),
            Span::raw(trunc(th, od, w.saturating_sub(12))),
            Span::styled("   (o)", th.dim()),
        ]),
        Line::from(
            vec![
                lab(DiscRow::Format, "Format  "),
                Span::styled(pick(th, chosen(&v.formats)), th.bold()),
                Span::styled("  (f)    ", th.dim()),
            ]
            .into_iter()
            .chain(std::iter::once(Span::styled(
                area_txt,
                if d.row == DiscRow::Area { th.sel() } else { th.dim() },
            )))
            .chain(std::iter::once(if d.row == DiscRow::Copy {
                Span::styled(th.g("▸", ">").to_string(), th.sel())
            } else {
                Span::raw(" ")
            }))
            .chain(btn(th, "y", "Copy", v.can_copy))
            .chain(btn(th, "x", "Cancel", v.can_cancel))
            .collect::<Vec<_>>(),
        ),
    ];
    if let Some(p) = &v.progress {
        // the gauge is always shown; what is going on follows it (the gauge has the percentage already)
        let gw = if w >= 84 { 50 } else { w / 3 + 5 };
        let label = if p.pct.is_none() || !v.can_cancel { p.label.as_str() } else { "" };
        let words: Vec<&str> = [label, &p.message].into_iter().filter(|s| !s.is_empty()).collect();
        foot.insert(
            0,
            Line::from(vec![
                Span::styled("Copying  ", th.dim()),
                Span::raw(gauge(th, p.pct.unwrap_or(0.0), gw)),
                Span::styled(
                    format!("  {}", trunc(th, &th.words(&words.join(" ")), w.saturating_sub(gw + 12))),
                    th.dim(),
                ),
            ]),
        );
    } else if let Some(r) = &v.result {
        let text = [r.text.as_str(), &r.folder]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();
        let line = format!("{}{}: {}", mark(th, r.state), r.label, th.words(&text.join(" - ")));
        foot.insert(0, Line::styled(trunc(th, &line, w), th.accent()));
    }
    f.render_widget(Paragraph::new(foot), rows[2]);
}

/// The question about files that are there already.
fn draw_prompt(f: &mut Frame, p: &PromptView, marked: usize, th: &Th, area: Rect) {
    let w = 64.min(area.width);
    let tw = (w as usize).saturating_sub(4);
    let mut lines: Vec<Line> = wrap(&th.words(&p.text), tw)
        .into_iter()
        .map(|l| Line::raw(format!(" {}", trunc(th, &l, tw))))
        .collect();
    lines.push(Line::raw(""));
    for (i, c) in p.choices.iter().enumerate() {
        lines.push(if i == marked {
            Line::styled(format!(" {} {} ", th.g("▸", ">"), c.label), th.sel())
        } else {
            Line::raw(format!("   {}", c.label))
        });
    }
    lines.push(Line::raw(""));
    lines.extend(wrap(p.hint, tw).into_iter().map(|l| Line::styled(format!(" {l}"), th.dim())));
    lines.push(Line::styled(format!(" Enter choose   Esc {}", p.cancel), th.dim()));
    let r = center(area, w, lines.len() as u16 + 2);
    f.render_widget(Clear, r);
    let blk = th.block(th.accent()).title(Span::styled(format!(" {} ", p.title), th.accent()));
    let inner = blk.inner(r);
    f.render_widget(blk, r);
    f.render_widget(Paragraph::new(lines), inner);
}

fn draw_results(f: &mut Frame, app: &mut App, th: &Th, area: Rect, focused: bool) {
    let r = &app.model.runs;
    let w = area.width as usize;
    let Some(list) = &r.list else {
        f.render_widget(Paragraph::new(Line::styled(th.words("Loading…"), th.dim())), area);
        return;
    };
    let mut head = vec![Line::from(vec![
        Span::styled("Keep    ", th.dim()),
        Span::styled(pick(th, &runs::keep_words(list.keep)), th.bold()),
        Span::styled("   (m)   Runs you name stay.", th.dim()),
    ])];
    let mut warn = |s: &str| head.extend(wrap(s, w).into_iter().map(|l| Line::styled(l, th.accent())));
    if list.over > 0 {
        warn(&format!("{} Press t to remove the oldest.", list.over_text));
    }
    if !list.problem.is_empty() {
        warn(&list.problem);
    }
    if let Some(a) = r.again.first() {
        let more = match r.again.len() - 1 {
            0 => String::new(),
            n => format!(", {n} more waiting"),
        };
        let tail = format!(" {:.0}%{more}   (x cancels)", a.pct);
        let title = trunc(th, &a.title, w.saturating_sub(tail.len() + 13));
        head.push(Line::raw(format!("Running now: {title}{tail}")));
    }
    head.push(Line::raw(""));
    let parts = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(head.len() as u16), Constraint::Min(2)])
        .split(area);
    f.render_widget(Paragraph::new(head), parts[0]);
    if list.runs.is_empty() {
        let text = "Nothing yet. When a job finishes, it shows up here: what it did, how long it took and where the files are.";
        f.render_widget(Paragraph::new(Line::styled(text, th.dim())).wrap(Wrap { trim: true }), parts[1]);
        return;
    }
    let (settings, took) = (area.width >= 70, area.width >= 84);
    let mut widths = vec![Constraint::Min(14)];
    let mut hdr = vec!["Run"];
    if settings {
        widths.push(Constraint::Length(22));
        hdr.push("Settings");
    }
    widths.push(Constraint::Length(13));
    hdr.push("Finished");
    if took {
        widths.push(Constraint::Length(11));
        hdr.push("Took");
    }
    widths.push(Constraint::Length(11));
    hdr.push("Outcome");
    let now = now();
    let rows = list.runs.iter().map(|r| {
        let mut c = vec![runs::title(r).to_string()];
        if settings {
            c.push(r.result.preset.clone());
        }
        c.push(runs::ago(r.ended, now));
        if took {
            c.push(runs::took(r.result.duration_ms));
        }
        c.push(outcome(th, r));
        Row::new(c)
    });
    let t = Table::new(rows, widths)
        .header(Row::new(hdr).style(th.accent()))
        .row_highlight_style(if focused { th.sel() } else { Style::new() });
    let mut ts = TableState::default().with_selected(Some(r.sel));
    f.render_stateful_widget(t, parts[1], &mut ts);
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn outcome(th: &Th, r: &Run) -> String {
    let s = match r.result.outcome {
        Outcome::Done => State::Done,
        Outcome::Failed(_) => State::Failed,
        Outcome::Cancelled => State::Cancelled,
    };
    format!("{}{}", mark(th, s), s.label())
}

/// One kept run in full.
fn draw_details(f: &mut Frame, d: &mut Details, th: &Th, area: Rect) {
    let (run, res) = (&d.run, &d.run.result);
    let w = 76.min(area.width);
    let vw = (w as usize).saturating_sub(4 + 17).max(8);
    let mut lines: Vec<Line> = vec![];
    // long values go on in the next line; a path has no spaces to break at
    let mut fact = |name: &str, value: &str| {
        let mut name = name;
        for part in wrap(value, vw) {
            let chars: Vec<char> = part.chars().collect();
            for piece in chars.chunks(vw) {
                lines.push(Line::from(vec![
                    Span::styled(format!(" {name:<17}"), th.dim()),
                    Span::raw(piece.iter().collect::<String>()),
                ]));
                name = "";
            }
        }
    };
    if !run.name.is_empty() {
        fact("File", &res.name);
    }
    fact("Job", res.kind.label());
    fact("Input", &res.input);
    fact("Outcome", &outcome(th, run));
    fact("", runs::why(run));
    let at = dsdbox_core::support_log::utc(std::time::UNIX_EPOCH + std::time::Duration::from_secs(run.ended));
    let at = at.replace('T', " ");
    let day = at.get(..16).unwrap_or(&at);
    fact("Finished", &format!("{}, at {day} UTC", runs::ago(run.ended, now())));
    fact("Took", &runs::took(res.duration_ms));
    fact("Folder", &res.out_dir);
    for (i, file) in res.outputs.iter().take(20).enumerate() {
        let name = std::path::Path::new(file)
            .file_name()
            .map_or(file.clone(), |n| n.to_string_lossy().into_owned());
        fact(if i == 0 { "Files" } else { "" }, &name);
    }
    if res.outputs.len() > 20 {
        fact("", &format!("and {} more", res.outputs.len() - 20));
    }
    for (name, value) in runs::settings(&run.spec) {
        fact(name, &value);
    }
    let r = center(area, w, lines.len() as u16 + 4);
    f.render_widget(Clear, r);
    let name = trunc(th, runs::title(run), (w as usize).saturating_sub(6));
    let blk = th.block(th.accent()).title(Span::styled(format!(" {name} "), th.accent()));
    let inner = blk.inner(r);
    f.render_widget(blk, r);
    let parts = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(2)])
        .split(inner);
    d.top = d.top.min((lines.len() as u16).saturating_sub(parts[0].height));
    f.render_widget(Paragraph::new(lines).scroll((d.top, 0)), parts[0]);
    let keys = " n name   r run again   o folder   d remove   Esc close";
    f.render_widget(Paragraph::new(vec![Line::raw(""), Line::styled(keys, th.dim())]), parts[1]);
}

/// A small dialog: a title and lines.
fn draw_box(f: &mut Frame, title: &str, lines: Vec<Line>, th: &Th, area: Rect) {
    let r = center(area, 68, lines.len() as u16 + 2);
    f.render_widget(Clear, r);
    let blk = th.block(th.accent()).title(Span::styled(format!(" {title} "), th.accent()));
    let inner = blk.inner(r);
    f.render_widget(blk, r);
    f.render_widget(Paragraph::new(lines), inner);
}

fn draw_name(f: &mut Frame, e: &NameEdit, th: &Th, area: Rect) {
    let lines = vec![
        Line::styled(format!(" {}", trunc(th, &e.file, 62)), th.dim()),
        input_line(th, " Name  ", &e.input, true),
        Line::raw(""),
        Line::styled(" Enter save   Esc cancel   An empty name takes the name away.", th.dim()),
    ];
    draw_box(f, "Name this run", lines, th, area);
}

fn draw_sure(f: &mut Frame, s: &Sure, th: &Th, area: Rect) {
    let tw = 64.min(area.width as usize).saturating_sub(4);
    let (title, yes) = match s {
        Sure::Remove { title, .. } => (
            format!("Remove {}?", trunc(th, title, tw.saturating_sub(10))),
            "remove it".to_string(),
        ),
        Sure::Oldest(n) => (
            format!("Remove the {} without a name?", runs::oldest_runs(*n)),
            format!("remove {}", runs::some_runs(*n)),
        ),
    };
    let text = "This takes the list entry away. The files that were made stay where they are.";
    let mut lines: Vec<Line> = wrap(text, tw).into_iter().map(|l| Line::raw(format!(" {l}"))).collect();
    lines.push(Line::raw(""));
    lines.push(Line::styled(format!(" y {yes}   Esc keep"), th.dim()));
    draw_box(f, &title, lines, th, area);
}

fn draw_first_steps(f: &mut Frame, out_dir: &str, th: &Th, area: Rect) {
    let tw = 64.min(area.width as usize).saturating_sub(2);
    let mut lines: Vec<Line> = vec![];
    let mut text = |s: &str| {
        lines.extend(wrap(s, tw).into_iter().map(|l| Line::raw(format!(" {l}"))));
        lines.push(Line::raw(""));
    };
    text("dsdbox works with DSD, the sound format of Super Audio CDs. DSD files end in .dsf or .dff.");
    text("Not sure? Press 2 for Convert, a to add your files and s to start. The files you add are only read.");
    text(&format!("New files go to {out_dir}. Press o on a page to change that."));
    let page = |key: &'static str, name: &'static str, what: &'static str| {
        Line::from(vec![
            Span::styled(format!(" {key} "), th.key()),
            Span::styled(format!("{name:<12}"), th.bold()),
            Span::raw(what),
        ])
    };
    lines.extend([
        page("1", "Copy a disc", "get the tracks out of an .iso, or a disc in a PS3"),
        page("2", "Convert", "make FLAC, WAV or other files for ordinary players"),
        page("3", "Upsample", "make DSD files with a higher rate"),
        page("4", "Measure", "check what a converter does to your files"),
        page("5", "Results", "every finished job, to look up or run again"),
        Line::raw(""),
        Line::styled(" Any other key closes this. To see it again, press ? and then f.", th.dim()),
    ]);
    draw_box(f, "What do you want to do?", lines, th, area);
}

fn draw_measure(f: &mut Frame, app: &mut App, th: &Th, area: Rect) {
    let m = &app.model.measure;
    let w = area.width as usize;
    let mut lines = vec![];
    if app.model.converters.is_empty() {
        lines.push(Line::from(vec![
            Span::styled("Converters  ", th.dim()),
            Span::raw("none available"),
        ]));
        if let Some(n) = &app.model.measure_note {
            lines.push(Line::styled(n.clone(), th.accent()));
        }
    } else {
        lines.push(Line::from(
            std::iter::once(Span::styled("Converters  ", th.dim()))
                .chain(app.model.converters.iter().enumerate().map(|(i, c)| {
                    if i == m.converter {
                        Span::styled(format!("[{}] ", c), th.sel())
                    } else {
                        Span::styled(format!("[{}] ", c), th.bold())
                    }
                }))
                .chain(std::iter::once(Span::styled(" (v)", th.dim())))
                .collect::<Vec<_>>(),
        ));
    }
    lines.push(Line::raw(""));
    let radio = |on: bool, s: &str| {
        Span::styled(
            format!("({}) {}   ", if on { th.g("•", "*") } else { " " }, s),
            if on { th.bold() } else { th.dim() },
        )
    };
    let running = m.job.is_some();
    let mut prof = vec![Span::styled("Profile  ", th.dim())];
    for (i, p) in app.model.profiles.iter().enumerate() {
        prof.push(radio(m.profile == i, p));
    }
    prof.push(Span::styled("(p)   ", th.dim()));
    prof.extend(btn(th, "r", "Run", !running && !app.model.converters.is_empty()));
    prof.extend(btn(th, "x", "Cancel", running));
    lines.push(Line::from(prof));
    lines.push(Line::raw(""));
    if let (Some(p), true) = (m.pct, running) {
        lines.push(Line::raw(gauge(th, p, w.min(50))));
        lines.push(Line::styled(format!("Measuring{}", th.g("…", "...")), th.dim()));
    }
    if let Some(e) = &m.err {
        lines.push(Line::styled(format!("{} {}", th.g("✗", "x"), e), th.accent()));
    }
    if let Some(r) = &m.result {
        lines.push(Line::styled(format!("Result: {}", r.subject), th.bold()));
        lines.push(Line::raw(""));
        for (k, v) in &r.rows {
            lines.push(kv(th, k, Span::raw(v.clone())));
        }
        lines.push(kv(
            th,
            "Verdict",
            Span::styled(format!("{} {}", th.g("✓", "+"), r.verdict), th.accent()),
        ));
    }
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
}

fn draw_help(f: &mut Frame, m: &Model, th: &Th, area: Rect) {
    let r = center(area, 78, 26);
    f.render_widget(Clear, r);
    let blk = th.block(th.accent()).title(" Keys ");
    let inner = blk.inner(r);
    f.render_widget(blk, r);
    let k = |a: &'static str, b: &'static str| Line::from(vec![Span::styled(format!("{:<14}", a), th.key()), Span::raw(b)]);
    let mut lines = vec![
        k("1-5", "go to page in nav order"),
        k("Tab", "switch between page list and page"),
        k("arrows / hjkl", "move; left / right = back to list / into page"),
        k("Esc", "close dialog, or back to the page list"),
        k("?", "this help; then f for the first steps"),
        k("q, Ctrl-C", "quit"),
        Line::raw(""),
        k("a / o / p", "queues: add files / output folder / preset"),
        k("f n u g", "Upsample: format, noise shaping, cutoff, gain (capitals: back)"),
        k("s c r x d e", "start, cancel, retry, clear done, remove row, show error"),
        k("t i e c f a o", "disc: source, ISO, PS3, connect, format, area, output"),
        if m.engine.can_listen() {
            k("Enter Space x", "disc: start the copy, play or stop the marked track, cancel")
        } else {
            k("Enter", "disc: start the copy; x cancels")
        },
        k("v p r x", "Measure: converter, profile, run, cancel"),
        k("Enter n r o d", "Results: details, name, run again, folder, remove"),
        k("m t x", "Results: how many to keep, remove the oldest, cancel"),
        Line::raw(""),
        Line::styled("File browser: arrows/hjkl move, Enter opens a folder or adds a file.", th.dim()),
        Line::styled("Space marks files (A marks all, u clears), Enter adds every marked file.", th.dim()),
        Line::styled("/ types a path: arrows, Home, End, Ctrl-A/E/U/W edit; Tab completes.", th.dim()),
        Line::styled("c picks the current folder when choosing the output folder.", th.dim()),
        Line::raw(""),
    ];
    lines.push(Line::styled(
        if m.engine.is_real() {
            "Work runs on dsdbox-core."
        } else {
            "Demo mode: all work is simulated with timers."
        },
        th.dim(),
    ));
    f.render_widget(Paragraph::new(lines), inner);
}

fn draw_browser(f: &mut Frame, b: &Browser, th: &Th, area: Rect) {
    let r = if area.width >= 90 && area.height >= 26 {
        center(area, area.width * 3 / 4, area.height * 3 / 4)
    } else {
        center(area, area.width, area.height.saturating_sub(1))
    };
    f.render_widget(Clear, r);
    let title = match b.purpose {
        Purpose::Files => " Add DSF / DFF files ",
        Purpose::PcmFiles => " Add DSD or PCM files ",
        Purpose::OutDir => " Choose output folder ",
        Purpose::Iso => " Choose ISO file ",
    };
    let blk = th.block(th.accent()).title(Span::styled(title, th.accent()));
    let inner = blk.inner(r);
    f.render_widget(blk, r);
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .split(inner);
    let cur = if b.in_input {
        input_line(th, "Path ", &b.input, true)
    } else {
        Line::from(vec![
            Span::styled("Dir  ", th.dim()),
            Span::raw(trunc(th, &b.dir.display().to_string(), (rows[0].width as usize).saturating_sub(6))),
        ])
    };
    f.render_widget(Paragraph::new(cur), rows[0]);
    f.render_widget(
        Paragraph::new(Line::styled(
            if b.in_input {
                "Tab completes, Enter opens or adds, Esc back to list".to_string()
            } else if b.query.is_empty() {
                "Type to find   / type a path".to_string()
            } else {
                format!(
                    "Find: {}{}   {} of {}   Esc clears",
                    b.query,
                    th.g("▏", "_"),
                    b.shown.len(),
                    b.entries.len()
                )
            },
            if b.query.is_empty() || b.in_input { th.dim() } else { th.accent() },
        )),
        rows[1],
    );
    let h = rows[2].height as usize;
    let top = if b.sel >= h { b.sel + 1 - h } else { 0 };
    let mut lines = vec![];
    for (i, e) in b.shown.iter().enumerate().skip(top).take(h) {
        let name = if e.is_dir { format!("{}/", e.name) } else { e.name.clone() };
        let size = if e.is_dir { String::new() } else { fmt_size(e.size) };
        let w = rows[2].width as usize;
        let mark = if !e.is_dir && b.marked.contains(&b.dir.join(&e.name)) {
            th.g("✓ ", "* ")
        } else {
            "  "
        };
        let l = format!(
            "{}{:<width$}{:>9} ",
            mark,
            trunc(th, &name, w.saturating_sub(14)),
            size,
            width = w.saturating_sub(13)
        );
        let st = if i == b.sel && !b.in_input {
            th.sel()
        } else if e.is_dir {
            th.accent()
        } else {
            Style::new()
        };
        lines.push(Line::styled(l, st));
    }
    f.render_widget(Paragraph::new(lines), rows[2]);
    let foot = match b.purpose {
        Purpose::OutDir => "Ctrl+O choose this folder   Enter open folder   Esc close".to_string(),
        Purpose::Files | Purpose::PcmFiles => format!(
            "Space/Ins mark   Ctrl+A all   Enter add   Esc close   {} marked, {} added",
            b.marked.len(),
            b.added
        ),
        _ => "Enter pick   Esc close".to_string(),
    };
    f.render_widget(Paragraph::new(Line::styled(foot, th.dim())), rows[3]);
}
