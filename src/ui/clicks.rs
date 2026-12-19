//! Clicks through the app without a window, on the made-up practice manual.
//! Nothing here opens another program (printing and spreadsheets are left out).

use super::*;
use egui::accesskit::Role;
use egui::{Event, Pos2, Vec2};

struct Rig {
    ctx: egui::Context,
    app: App,
    frame: eframe::Frame,
    time: f64,
    /// What is on screen: kind, name, middle.
    seen: Vec<(Role, String, Pos2)>,
    /// The mouse pointer the last frame asked for.
    cursor: egui::CursorIcon,
    /// Files let go over the window with the next frame.
    dropping: Vec<egui::DroppedFileHandle>,
    dir: PathBuf,
    /// The words drawn in the last frame (what is on screen, not what is named for screen readers).
    painted: String,
    /// The size of the window the frames are drawn in.
    size: egui::Vec2,
}

#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

impl Rig {
    fn new(name: &str) -> Rig {
        Rig::build(name, false)
    }

    /// The same, drawn in the touch layout.
    fn touch(name: &str) -> Rig {
        Rig::build(name, true)
    }

    fn build(name: &str, touch: bool) -> Rig {
        let dir = std::env::temp_dir().join(format!("tm-clicks-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let options = Options { data_dir: Some(dir.clone()), touch, ..Default::default() };
        let app = App::new(&ctx, options);
        let frame = eframe::Frame::_new_kittest();
        let cursor = egui::CursorIcon::Default;
        let dropping = Vec::new();
        let mut rig = Rig { ctx, app, frame, time: 0.0, seen: Vec::new(), cursor, dropping, dir, painted: String::new(), size: vec2(1860.0, 1050.0) };
        rig.settle();
        rig
    }

    fn step(&mut self, events: Vec<Event>) {
        self.time += 0.05;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            dropped_files: std::mem::take(&mut self.dropping),
            ..Default::default()
        };
        let (app, frame) = (&mut self.app, &mut self.frame);
        let mut out = self.ctx.run_ui(input, |ui| eframe::App::ui(app, ui, frame));
        // No window here, so the textures are thrown away.
        out.textures_delta.clear();
        self.cursor = out.platform_output.cursor_icon;
        fn words(shape: &egui::epaint::Shape, into: &mut String) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    into.push_str(t.galley.text());
                    into.push('\n');
                }
                egui::epaint::Shape::Vec(list) => list.iter().for_each(|s| words(s, into)),
                _ => {}
            }
        }
        self.painted.clear();
        for clipped in &out.shapes {
            words(&clipped.shape, &mut self.painted);
        }
        if let Some(update) = out.platform_output.accesskit_update {
            self.seen = update
                .nodes
                .iter()
                .filter_map(|(_, n)| {
                    let b = n.bounds()?;
                    let name = n.label().or(n.value()).unwrap_or_default().to_string();
                    let middle = pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
                    Some((n.role(), name, middle))
                })
                .collect();
        }
    }

    /// Let loading finish and the screen come to rest.
    fn settle(&mut self) {
        for i in 0..400 {
            self.step(Vec::new());
            if i >= 8 && !self.app.busy() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the app never came to rest");
    }

    fn find(&self, name: &str) -> Option<Pos2> {
        let exact = self.seen.iter().find(|n| n.1 == name && n.0 != Role::Label);
        exact.or_else(|| self.seen.iter().find(|n| n.1.contains(name))).map(|n| n.2)
    }

    fn names(&self) -> String {
        let named = self.seen.iter().filter(|n| !n.1.is_empty());
        named.map(|n| format!("{:?} {:?}", n.0, n.1)).collect::<Vec<_>>().join("\n")
    }

    fn click_at(&mut self, pos: Pos2) {
        let button = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        // Far enough apart in time that two clicks are not read as one double click.
        self.time += 1.0;
        self.step(vec![Event::PointerMoved(pos)]);
        self.step(vec![button(true)]);
        self.step(vec![button(false)]);
        self.settle();
    }

    /// Press and let go of the right button.
    fn right_click_at(&mut self, pos: Pos2) {
        let button = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Default::default(),
        };
        self.time += 1.0;
        self.step(vec![Event::PointerMoved(pos)]);
        self.step(vec![button(true)]);
        self.step(vec![button(false)]);
        self.settle();
    }

    /// Press and let go of a key, with these held.
    fn key(&mut self, key: egui::Key, modifiers: egui::Modifiers) {
        let event = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
        self.time += 1.0;
        // A window says which keys are held as well as which was pressed.
        self.step(vec![Event::ModifiersChanged(modifiers), event(true)]);
        self.step(vec![event(false), Event::ModifiersChanged(Default::default())]);
        self.settle();
    }

    fn press(&mut self, key: egui::Key) {
        self.key(key, egui::Modifiers::NONE);
    }

    /// Where the pointer is put, and the shape it takes there.
    fn pointer_at(&mut self, pos: Pos2) -> egui::CursorIcon {
        self.step(vec![Event::PointerMoved(pos)]);
        self.step(Vec::new());
        self.cursor
    }

    #[track_caller]
    fn click(&mut self, name: &str) {
        match self.find(name) {
            Some(pos) => self.click_at(pos),
            None => panic!("nothing called {name:?} on screen:\n{}", self.names()),
        }
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        self.time += 1.0;
        self.step(vec![Event::PointerMoved(from)]);
        self.step(vec![button(from, true)]);
        for part in [0.5, 1.0] {
            self.step(vec![Event::PointerMoved(from + (to - from) * part)]);
        }
        self.step(vec![button(to, false)]);
        self.settle();
    }

    /// Click the control of this kind whose name holds these words.
    #[track_caller]
    fn click_a(&mut self, role: Role, name: &str) {
        let found = self.seen.iter().find(|n| n.0 == role && n.1.contains(name)).map(|n| n.2);
        let Some(pos) = found else { panic!("no {role:?} {name:?} on screen:\n{}", self.names()) };
        self.click_at(pos);
    }

    /// Answer a question on screen: the button of that name beside "Cancel".
    #[track_caller]
    fn answer(&mut self, name: &str) {
        let cancel = self.find("Cancel").expect("no question on screen");
        let named = self.seen.iter().filter(|n| n.0 == Role::Button && n.1 == name);
        let nearest = named.min_by(|a, b| a.2.distance(cancel).total_cmp(&b.2.distance(cancel)));
        let pos = nearest.expect("no such answer").2;
        self.click_at(pos);
    }

    #[track_caller]
    fn type_into(&mut self, role: Role, text: &str) {
        let field = self.seen.iter().find(|n| n.0 == role).map(|n| n.2);
        let Some(pos) = field else { panic!("no {role:?} on screen:\n{}", self.names()) };
        self.click_at(pos);
        self.step(vec![Event::Text(text.into())]);
        self.settle();
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The page of the manual the current tab shows.
fn here(rig: &Rig) -> String {
    match &rig.app.tab().place {
        Place::Page { doc, .. } => doc.clone(),
        other => format!("{other:?}"),
    }
}

/// Open the practice manual and its drawing page through the contents list.
fn at_the_seal_page(name: &str) -> Rig {
    let mut rig = Rig::new(name);
    rig.click("PRACTICE MANUAL");
    rig.click("Maintenance");
    rig.click("Replace the Piston Seal");
    assert!(here(&rig).ends_with("seal.xml"), "{}", here(&rig));
    rig
}

/// Click the link in the text that shows the page's drawing in the pane.
#[track_caller]
fn open_the_drawing(rig: &mut Rig) {
    let link = page(rig)
        .link_spots
        .iter()
        .find(|s| matches!(s.1, crate::doc::Link::Figure(_)))
        .map(|s| s.0.center());
    let Some(at) = link else { panic!("no figure link on screen:\n{}", rig.names()) };
    rig.click_at(at);
    assert!(page(rig).pane_open(), "the drawing pane did not open");
}

#[test]
fn contents_back_and_forward() {
    let mut rig = at_the_seal_page("contents");
    rig.click("Back");
    assert!(!here(&rig).ends_with("seal.xml"), "Back stayed put");
    rig.click("Forward");
    assert!(here(&rig).ends_with("seal.xml"));
    rig.click("Previous");
    assert!(here(&rig).ends_with("pressure.xml"), "{}", here(&rig));
    rig.click("Next");
    assert!(here(&rig).ends_with("seal.xml"), "{}", here(&rig));
}

/// The page on screen.
fn page(rig: &Rig) -> &page::PageState {
    match &rig.app.tab().view {
        View::Page(p) => p,
        _ => panic!("no page on screen"),
    }
}

fn no_trace_of(rig: &Rig, words: &[&str]) {
    let names = rig.names().to_lowercase();
    for w in words {
        assert!(!names.contains(&w.to_lowercase()), "{w:?} is on screen:\n{names}");
    }
}

#[test]
fn menus_hold_what_the_original_holds_without_bookmarks_or_form_2028() {
    let mut rig = at_the_seal_page("menus");
    let gone = ["bookmark", "2028", "feedback"];
    no_trace_of(&rig, &gone);
    for (menu, entries) in [
        ("File", &["Open", "Recent", "Select Dataset", "Select Configuration", "Print", "Print Options...", "Exit"][..]),
        ("Edit", &["Copy", "User Settings", "Configure Workspace"][..]),
        (
            "View",
            &["Normal", "Full Screen", "Table of Contents", "History", "Search", "Notes", "Document Font Size", "Application Font Size"][..],
        ),
        ("Help", &["Show Help", "User Manual", "About NexTM", "Release Notes"][..]),
    ] {
        rig.click_a(Role::MenuItem, menu);
        for e in entries {
            assert!(rig.seen.iter().any(|n| n.1 == *e), "{menu} lacks {e:?}:\n{}", rig.names());
        }
        no_trace_of(&rig, &gone);
        egui::Popup::close_all(&rig.ctx);
        rig.settle();
    }
    rig.click_a(Role::MenuItem, "View");
    rig.click("Application Font Size");
    rig.click("Very Large");
    assert_eq!(rig.app.store.app_scale, 1.2);
    for dialog in [Dialog::Help, Dialog::About, Dialog::License, Dialog::ReleaseNotes, Dialog::Settings, Dialog::PrintOptions] {
        rig.app.dialog = Some(dialog);
        rig.settle();
        no_trace_of(&rig, &["bookmark", "2028", "feedback"]);
    }
}

#[test]
fn a_link_within_a_page_shows_a_hand_and_lights_its_line() {
    let mut rig = at_the_seal_page("links");
    let spot = page(&rig)
        .link_spots
        .iter()
        .find(|s| matches!(&s.1, crate::doc::Link::Anchor(a) if a == "open-valve"))
        .map(|s| s.0.center())
        .expect("the step link is not on screen");
    rig.step(vec![Event::PointerMoved(spot)]);
    rig.step(Vec::new());
    assert_eq!(rig.cursor, egui::CursorIcon::PointingHand);
    assert_eq!(page(&rig).flashing(), None);
    rig.click_at(spot);
    assert_eq!(page(&rig).flashing(), Some("open-valve"));
    assert!(page(&rig).flash_drawn, "the highlighted line was not found on the page");
}

#[test]
fn figures_can_move_into_the_text_and_pop_out() {
    let mut rig = at_the_seal_page("figures");
    open_the_drawing(&mut rig);
    rig.click("Open in its own window");
    assert_eq!(rig.app.popouts.len(), 1);
    rig.app.popouts.clear();
    rig.settle();
    rig.click("Hide the left side");
    assert!(rig.find("Drag a box to zoom").is_none(), "the drawing stayed");
    rig.click("Bring back the left side");
    assert!(rig.find("Drag a box to zoom").is_some());
    rig.click("Hide the right side");
    rig.click("Bring back the right side");
    rig.click("Swap sides");
    assert!(rig.app.store.figures_swapped);
    rig.click("Show one above the other");
    assert!(rig.app.store.figures_stacked);
    rig.click("Display in-line figures");
    assert!(rig.app.store.figures_inline);
    assert!(rig.find("Swap sides").is_some(), "the drawing panel went away");
    assert!(rig.find("Drag a box to zoom").is_some(), "the drawing panel went away");
    rig.click_a(Role::Image, "Hand Pump");
    assert_eq!(rig.app.popouts.len(), 0, "a click on a picture opened a window");
    assert!(page(&rig).pane_open());
}

#[test]
fn a_page_opens_with_the_drawing_pane_shut_and_a_click_opens_it_beside_the_text() {
    let mut rig = at_the_seal_page("pane-shut");
    assert!(!page(&rig).pane_open(), "the pane opened by itself");
    assert!(rig.find("Zoom in").is_none());
    for _ in 0..3 {
        rig.press(egui::Key::PageDown);
    }
    assert!(!page(&rig).pane_open(), "scrolling opened the pane");
    open_the_drawing(&mut rig);
    assert!(rig.find("Zoom in").is_some());
    assert_eq!(rig.app.popouts.len(), 0);

    // With the figures in the text, a click on a picture does the same.
    let mut rig = at_the_seal_page("pane-shut-inline");
    rig.click("Display in-line figures");
    assert!(!page(&rig).pane_open(), "showing the figures opened the pane");
    rig.click_a(Role::Image, "Hand Pump");
    assert!(page(&rig).pane_open());
    assert_eq!(rig.app.popouts.len(), 0, "a click on a picture opened a window");
}

#[test]
fn hovering_over_a_link_or_picture_shows_where_it_is_in_the_manual() {
    let mut rig = at_the_seal_page("hover-path");
    let link = page(&rig)
        .link_spots
        .iter()
        .find(|s| matches!(s.1, crate::doc::Link::Figure(_)))
        .map(|s| s.0.center())
        .expect("no figure link");
    rig.step(vec![Event::PointerMoved(link)]);
    for _ in 0..30 {
        rig.time += 0.1;
        rig.step(Vec::new());
    }
    assert!(rig.seen.iter().any(|n| n.1.contains("package:///wp/pump.svg")), "{}", rig.names());

    rig.click("Display in-line figures");
    let picture = rig.seen.iter().find(|n| n.0 == Role::Image && n.1.contains("Hand Pump")).map(|n| n.2);
    rig.step(vec![Event::PointerMoved(picture.expect("no picture"))]);
    for _ in 0..30 {
        rig.time += 0.1;
        rig.step(Vec::new());
    }
    assert!(rig.seen.iter().any(|n| n.1.contains("package:///wp/pump.svg")), "{}", rig.names());
}

#[test]
fn a_right_click_on_a_link_or_picture_offers_the_ways_to_open_it() {
    let choices = [
        "Open in the side pane",
        "Open in a new pop-out window",
        "Open in a new tab",
        "Properties…",
    ];
    // A link in the text.
    let mut rig = at_the_seal_page("menu-link");
    let link = page(&rig)
        .link_spots
        .iter()
        .find(|s| matches!(s.1, crate::doc::Link::Figure(_)))
        .map(|s| s.0.center())
        .expect("no figure link");
    rig.right_click_at(link);
    for c in choices {
        assert!(rig.find(c).is_some(), "{c:?} is not offered:\n{}", rig.names());
    }
    assert!(rig.find("default program").is_none(), "{}", rig.names());
    rig.click("Open in the side pane");
    assert!(page(&rig).pane_open());
    assert_eq!(rig.app.popouts.len(), 0);

    // A picture in the text.
    let mut rig = at_the_seal_page("menu-picture");
    rig.click("Display in-line figures");
    let picture = rig.seen.iter().find(|n| n.0 == Role::Image && n.1.contains("Hand Pump")).map(|n| n.2);
    rig.right_click_at(picture.expect("no picture"));
    assert!(!page(&rig).pane_open(), "a right-click opened the pane");
    for c in choices {
        assert!(rig.find(c).is_some(), "{c:?} is not offered:\n{}", rig.names());
    }
    rig.click("Open in a new pop-out window");
    assert_eq!(rig.app.popouts.len(), 1);

    // The properties window.
    let mut rig = at_the_seal_page("menu-properties");
    rig.click("Display in-line figures");
    let picture = rig.seen.iter().find(|n| n.0 == Role::Image && n.1.contains("Hand Pump")).map(|n| n.2);
    rig.right_click_at(picture.expect("no picture"));
    rig.click("Properties…");
    assert!(matches!(rig.app.dialog, Some(Dialog::Properties { .. })), "{}", rig.names());
    for _ in 0..200 {
        rig.step(Vec::new());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    for want in ["Type", "Size", "Path in the manual", "Showing it"] {
        assert!(rig.find(want).is_some(), "{want:?} is not in the window:\n{}", rig.names());
    }
    assert!(rig.find("package:///wp/pump.svg").is_some(), "{}", rig.names());
}

#[test]
fn a_link_to_a_sheet_in_another_package_opens_that_sheet_in_the_pane() {
    let dataset = "<Dataset><Id>TWO</Id><Weapsys>Two</Weapsys><TocFilepath>toc.xml</TocFilepath></Dataset>";
    let toc = r#"<toc><tocEntry title="TWO"><tocEntry title="First" filename="wp/a.xml"/><tocEntry title="Second" filename="wp/b.xml"/></tocEntry></toc>"#;
    let a = r#"<etm><para0><title>First</title><para>See <xref figid="s2"/> for the wiring.</para></para0></etm>"#;
    let b = r#"<etm><para0><title>Second</title>
<para>Text before the figure.</para>
<figure id="fb"><title>Wiring</title>
<subfig id="s1"><title>One</title><graphic boardno="c"/></subfig>
<subfig id="s2" sheet="2"><title>Two</title><graphic boardno="c2"/></subfig>
</figure></para0></etm>"#;
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="300" viewBox="0 0 400 300">
<text x="200" y="150" font-family="Arial" font-size="40">3</text></svg>"##;
    let files = [
        ("dataset.xml", dataset),
        ("toc.xml", toc),
        ("wp/a.xml", a),
        ("wp/b.xml", b),
        ("wp/c.svg", svg),
        ("wp/c2.svg", svg),
    ];
    for (new_tab, name) in [(false, "sheet-click"), (true, "sheet-tab")] {
        let mut rig = Rig::new(name);
        std::fs::create_dir_all(&rig.dir).unwrap();
        let file = rig.dir.join("two.iads");
        std::fs::write(&file, crate::practice::package(&files).unwrap()).unwrap();
        let path = rig.app.add_manual(&file).unwrap();
        let ctx = rig.ctx.clone();
        rig.app.open_manual(&ctx, &path);
        rig.settle();
        rig.app.go(&ctx, Place::Page { manual: path, doc: "wp/a.xml".into() }, Jump::Top);
        rig.settle();
        let link = page(&rig)
            .link_spots
            .iter()
            .find(|s| matches!(s.1, crate::doc::Link::Doc { .. }))
            .map(|s| s.0.center())
            .expect("no link to the other package");
        if new_tab {
            rig.right_click_at(link);
            assert!(rig.find("default program").is_none(), "{}", rig.names());
            rig.click("Open in a new tab");
            assert_eq!(rig.app.tabs.len(), 2, "no new tab");
        } else {
            rig.click_at(link);
        }
        assert_eq!(here(&rig), "wp/b.xml");
        assert!(page(&rig).pane_open(), "the drawing pane did not open");
        assert_eq!(page(&rig).shown_sheet(), 1, "the wrong sheet is shown");
        assert!(page(&rig).flash_drawn, "the figure's line is not lit");
    }
}

#[test]
fn a_drawing_zooms_moves_and_turns() {
    let mut rig = at_the_seal_page("zoom");
    open_the_drawing(&mut rig);
    let drawing = |rig: &Rig| page(rig).drawing();
    let ((zoom, pan, turns), at) = drawing(&rig);
    assert_eq!((zoom, pan, turns), (1.0, Vec2::ZERO, 0));
    rig.click("Zoom in");
    rig.click("Zoom in");
    assert!((drawing(&rig).0 .0 - 1.44).abs() < 0.001, "{:?}", drawing(&rig));
    rig.click("Zoom out");
    assert!((drawing(&rig).0 .0 - 1.2).abs() < 0.001, "{:?}", drawing(&rig));
    rig.click("Drag to move");
    rig.drag(at.center(), at.center() + vec2(60.0, 40.0));
    let moved = drawing(&rig).0 .1;
    assert!(moved.x > 20.0 && moved.y > 10.0, "{moved:?}");
    rig.click("Rotate");
    assert_eq!(drawing(&rig).0, (1.0, Vec2::ZERO, 1));
    rig.click("Drag a box to zoom");
    rig.drag(at.center() - vec2(80.0, 80.0), at.center() + vec2(80.0, 80.0));
    assert!(drawing(&rig).0 .0 > 1.5, "{:?}", drawing(&rig));
}

#[test]
fn a_dropped_manual_is_added_and_opened() {
    let mut rig = at_the_seal_page("drop");
    let practice = rig.app.tab().place.manual().cloned().unwrap();
    let copy = rig.dir.join("dropped.iads");
    std::fs::copy(practice, &copy).unwrap();
    let before = rig.app.store.library.len();
    rig.dropping.push(std::sync::Arc::new(Dropped(copy.clone())));
    rig.settle();
    assert_eq!(rig.app.store.library.len(), before + 1);
    let open = rig.app.tab().place.manual().cloned().unwrap();
    assert!(open.ends_with("dropped.iads"), "{open:?}");

    let junk = rig.dir.join("junk.iads");
    std::fs::write(&junk, b"not a manual").unwrap();
    rig.dropping.push(std::sync::Arc::new(Dropped(junk)));
    rig.settle();
    assert_eq!(rig.app.store.library.len(), before + 1, "a broken file was listed");
}

#[test]
fn the_pdf_button_makes_a_pdf_on_the_chosen_paper() {
    let mut rig = at_the_seal_page("print");
    rig.app.store.print = crate::store::PrintOptions { paper: "Legal".into(), landscape: true };
    rig.click("Print or save as PDF");
    for _ in 0..600 {
        if rig.app.printed.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        rig.step(Vec::new());
    }
    let file = rig.app.printed.take().expect("no PDF was handed to the reader");
    assert_eq!(file.extension().and_then(|e| e.to_str()), Some("pdf"));
    let bytes = std::fs::read(&file).unwrap();
    let _ = std::fs::remove_file(file);
    assert!(bytes.starts_with(b"%PDF-"), "not a PDF");
    // Read it back the way a reader would: legal paper on its side, with ink.
    let pdf = crate::media::Pdf::open(bytes).unwrap();
    assert!(!pdf.pages.is_empty());
    assert_eq!(pdf.pages[0], (1008.0, 612.0));
    let sheet = pdf.render(0, 1.0).unwrap();
    assert!(sheet.pixels().filter(|p| p[0] < 100 && p[3] > 200).count() > 500, "the page is blank");
}

#[test]
fn imported_notes_open_their_page_and_old_notes_find_theirs() {
    let mut rig = at_the_seal_page("import");
    let old = rig.app.tab().place.manual().cloned().unwrap();
    // A note as the first version saved it.
    rig.app.store.notes.push(crate::store::Note {
        text: "from before".into(),
        page: Some(PageMark { manual: old, doc: "wp/seal.xml".into(), ..Default::default() }),
        ..Default::default()
    });
    let manual = rig.app.current_manual().unwrap();
    rig.app.place_old_notes(&manual.0, &manual.1);
    assert_eq!(rig.app.store.notes[0].document, "P0003");
    assert_eq!(rig.app.store.notes[0].dataset, "PRACTICE MANUAL");

    let file = rig.dir.join("notes.xlsx");
    let row = crate::notes_file::Row {
        dataset: "PRACTICE MANUAL".into(),
        document: "P0002".into(),
        category: "ALL".into(),
        title: "Low or No Pressure".into(),
        text: "Bleed it first".into(),
        link: crate::notes_file::link("PRACTICE MANUAL", "P0002", ""),
        author: "CHIEF".into(),
    };
    std::fs::write(&file, crate::notes_file::write(&[row])).unwrap();
    rig.app.import_notes(&file);
    rig.settle();
    assert!(rig.find("Imported 1 of 1 notes.").is_some(), "{}", rig.names());
    rig.click("OK");
    rig.click("Notes");
    rig.click("Share notes");
    assert!(rig.find("Import").is_some() && rig.find("Export").is_some(), "{}", rig.names());
    egui::Popup::close_all(&rig.ctx);
    rig.settle();
    rig.click_a(Role::Link, "Bleed it first");
    assert!(here(&rig).ends_with("pressure.xml"), "{}", here(&rig));
}

#[test]
fn a_note_is_written_and_removed() {
    let mut rig = at_the_seal_page("notes");
    rig.click("Notes");
    // No note on the page: no tray and nothing to open one with.
    assert!(rig.find("Close the notes tray").is_none(), "{}", rig.names());
    assert!(rig.find("Show the notes tray").is_none(), "{}", rig.names());
    rig.click("Add a note to this page");
    rig.click("Cancel");
    rig.click("Add");
    rig.type_into(Role::MultilineTextInput, "Check the groove");
    rig.click("Save");
    assert_eq!(rig.app.store.notes.len(), 1);
    assert_eq!(rig.app.store.notes[0].text, "Check the groove");
    rig.click("Close the notes tray");
    assert!(rig.find("Close the notes tray").is_none(), "{}", rig.names());
    // The closed tray bulges to say there is a note, and the bulge opens it.
    rig.click("Show the notes tray (1 note)");
    assert!(rig.find("Close the notes tray").is_some(), "{}", rig.names());
    rig.click("Close the notes tray");
    rig.click("Show the notes tray");
    assert!(rig.find("Close the notes tray").is_some(), "{}", rig.names());
    rig.click("Hide the notes tray");
    assert!(rig.app.store.notes_tray_closed);
    rig.click("Show the notes tray");
    rig.click_a(Role::Link, "Check the groove");
    rig.click("Edit");
    rig.click("Cancel");
    rig.click("Remove");
    // The question that follows has its own "Remove" button.
    rig.answer("Remove");
    assert!(rig.app.store.notes.is_empty(), "{}", rig.names());
}

#[test]
fn search_finds_and_opens_a_page() {
    let mut rig = Rig::new("search");
    rig.click("PRACTICE MANUAL");
    rig.click("Search");
    rig.type_into(Role::TextInput, "gauge");
    rig.click("Replace the Piston Seal");
    assert!(here(&rig).ends_with("seal.xml"), "{}", here(&rig));
}

#[test]
fn tabs() {
    let mut rig = at_the_seal_page("tabs");
    rig.click("+");
    assert_eq!((rig.app.tabs.len(), rig.app.active), (2, 1));
    rig.click("Previous tab");
    assert_eq!(rig.app.active, 0);
    rig.click("Next tab");
    assert_eq!(rig.app.active, 1);
    rig.click("List of open tabs");
    rig.click("Replace the Piston Seal");
    assert_eq!(rig.app.active, 0, "{}", rig.names());
    rig.click("Close tab");
    assert_eq!(rig.app.tabs.len(), 1);
}

#[test]
fn drawing_buttons() {
    let mut rig = at_the_seal_page("drawing");
    open_the_drawing(&mut rig);
    for button in ["Zoom in", "Zoom out", "Rotate", "Drag to move", "Drag a box to zoom"] {
        rig.click(button);
    }
    assert!(here(&rig).ends_with("seal.xml"));
}

#[test]
fn panel_pin_and_close() {
    let mut rig = Rig::new("pin");
    rig.click("PRACTICE MANUAL");
    rig.click("Pin panel");
    rig.click("Maintenance");
    rig.click("Replace the Piston Seal");
    assert!(rig.app.panel.is_none(), "an unpinned panel stayed open");
    rig.click("Table of contents");
    rig.click("Close panel");
    assert!(rig.app.panel.is_none());
}

#[test]
fn help_menus_and_favourites() {
    let mut rig = Rig::new("help");
    rig.click("Favorite");
    assert!(rig.app.store.library[0].favorite);
    rig.click("Help");
    assert!(rig.app.dialog.is_some() || egui::Popup::is_any_open(&rig.ctx));
    egui::Popup::close_all(&rig.ctx);
    rig.app.dialog = None;
    rig.settle();
    rig.click_a(Role::MenuItem, "View");
    rig.click("Document Font Size");
    rig.click("Very Large");
    assert!(rig.app.store.text_scale > 1.0);
    egui::Popup::close_all(&rig.ctx);
    rig.settle();
    rig.click_a(Role::Link, "Remove");
    rig.answer("Remove");
    assert!(rig.app.store.library.is_empty(), "{}", rig.names());
}

/// A made-up manual with every kind of clickable place on a drawing.
fn at_a_page_with_spots(name: &str, page_file: &str) -> Rig {
    let dataset = "<Dataset><Id>SPOTS</Id><Weapsys>Spots</Weapsys><TocFilepath>toc.xml</TocFilepath></Dataset>";
    let toc = r#"<toc><tocEntry title="SPOTS"><tocEntry title="Wiring" filename="wp/wiring.xml"/>
<tocEntry title="Second" filename="wp/second.xml"/><tocEntry title="Target" filename="wp/target.xml"/>
<tocEntry title="Parts" filename="wp/parts.xml"/></tocEntry></toc>"#;
    let figure = |id: &str, art: &str| {
        format!(r#"<figure id="{id}"><title>Drawing {art}</title><graphic boardno="{art}"/></figure>"#)
    };
    let (wiring, second) = (figure("fa", "a"), figure("fb", "b"));
    let a = r##"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="300" viewBox="0 0 400 300">
<a href="b.svg#R2"><polygon class="iads_hotspot" points="20,20 80,20 80,60 20,60" id="h1"/></a>
<a href="target.xml#stop"><polygon class="iads_hotspot" points="20,100 80,100 80,140 20,140" id="h2"/></a>
<a><menu-item href="target.xml">The target page</menu-item><menu-item href="b.svg">The other drawing</menu-item>
<polygon class="iads_hotspot" points="20,180 80,180 80,220 20,220" id="h3"/></a></svg>"##;
    let b = r##"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="300" viewBox="0 0 400 300">
<a><polygon class="iads_region" points="100,100 300,100 300,200 100,200" id="R2"/></a></svg>"##;
    let c = r##"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="300" viewBox="0 0 400 300">
<text x="200" y="150" font-family="Arial" font-size="40">3</text></svg>"##;
    let target = r#"<maintwp><proc><step1 id="stop"><para>Stop here.</para></step1></proc></maintwp>"#;
    let parts = r#"<plwp><figure id="pf"><title>Parts</title><graphic boardno="c"/></figure>
<para0><title>ABOUT</title><para>Look for the seal <callout assocfig="pf" label="3"/>.</para></para0>
<pi.item id="i3"><callout assocfig="pf" label="3"/><name>SEAL</name><partno>X1</partno></pi.item></plwp>"#;
    let files = [
        ("dataset.xml", dataset),
        ("toc.xml", toc),
        ("wp/wiring.xml", wiring.as_str()),
        ("wp/second.xml", second.as_str()),
        ("wp/target.xml", target),
        ("wp/parts.xml", parts),
        ("wp/a.svg", a),
        ("wp/b.svg", b),
        ("wp/c.svg", c),
    ];
    let mut rig = Rig::new(name);
    std::fs::create_dir_all(&rig.dir).unwrap();
    let file = rig.dir.join("spots.iads");
    std::fs::write(&file, crate::practice::package(&files).unwrap()).unwrap();
    let path = rig.app.add_manual(&file).unwrap();
    let ctx = rig.ctx.clone();
    rig.app.open_manual(&ctx, &path);
    rig.settle();
    rig.app.go(&ctx, Place::Page { manual: path, doc: page_file.into() }, Jump::Top);
    rig.settle();
    open_the_drawing(&mut rig);
    rig
}

/// Click the place on the drawing that does this (`None`: opens a menu).
#[track_caller]
fn click_place(rig: &mut Rig, does: Option<viewer::Hit>) {
    let places = page(rig).places();
    let found = places.iter().find(|p| p.1 == does).map(|p| p.0.center());
    let Some(at) = found else { panic!("no place does {does:?}: {places:?}") };
    rig.click_at(at);
}

#[test]
fn places_on_a_drawing_can_be_clicked() {
    use viewer::Hit::Link;
    let mut rig = at_a_page_with_spots("spots", "wp/wiring.xml");
    click_place(&mut rig, Some(Link("b.svg#R2".into())));
    assert_eq!(here(&rig), "wp/second.xml");
    assert_eq!(page(&rig).chosen(), Some("R2"), "the named place is not lit");
    rig.click("Back");
    // A page come back to starts with its pane shut, as any page does.
    open_the_drawing(&mut rig);
    click_place(&mut rig, Some(Link("target.xml#stop".into())));
    assert_eq!(here(&rig), "wp/target.xml");
    assert_eq!(page(&rig).flashing(), Some("stop"));
    rig.click("Back");
    open_the_drawing(&mut rig);
    click_place(&mut rig, None);
    rig.click("The target page");
    assert_eq!(here(&rig), "wp/target.xml");
}

#[test]
fn callout_numbers_join_the_drawing_and_the_text() {
    let mut rig = at_a_page_with_spots("callouts", "wp/parts.xml");
    click_place(&mut rig, Some(viewer::Hit::Callout("3".into())));
    assert_eq!(page(&rig).chosen(), Some("3"));

    let mut rig = at_a_page_with_spots("callout-text", "wp/parts.xml");
    assert_eq!(page(&rig).chosen(), None);
    let link = page(&rig)
        .link_spots
        .iter()
        .find(|s| matches!(&s.1, crate::doc::Link::Callout { label, .. } if label == "3"))
        .map(|s| s.0.center())
        .expect("the callout in the text is not a link");
    rig.click_at(link);
    assert_eq!(page(&rig).chosen(), Some("3"));
}

#[test]
fn a_popped_out_figure_turns_its_sheets() {
    let mut rig = at_the_seal_page("sheets");
    let (path, manual) = rig.app.current_manual().unwrap();
    let entry = manual.pkg.find("wp/pump.svg").unwrap();
    // The practice drawing standing in for both sheets of a figure.
    let from = viewer::PopFrom {
        doc: "wp/seal.xml".into(),
        figure: "pumpfig".into(),
        callouts: Vec::new(),
        sheets: vec![Some(entry), Some(entry)],
        labels: Vec::new(),
        total: String::new(),
    };
    let title = "Figure 1. Hand Pump".to_string();
    let ctx = rig.ctx.clone();
    rig.app.apply(&ctx, Action::PopOut { manual: path, entry, title, from: Some(from) });
    rig.settle();
    assert!(rig.find("Sheet 1 of 2").is_some(), "{}", rig.names());
    rig.click("Next sheet");
    assert!(rig.find("Sheet 2 of 2").is_some(), "{}", rig.names());
    rig.click("Previous sheet");
    assert!(rig.find("Sheet 1 of 2").is_some(), "{}", rig.names());
}

/// A made-up manual with the kinds of link the newer pages use.
fn with_links(name: &str, page_file: &str) -> Rig {
    with_links_on(name, page_file, false)
}

/// The same manual, in the Touch layout if `touch`.
fn with_links_on(name: &str, page_file: &str, touch: bool) -> Rig {
    let dataset = "<Dataset><Id>LINKS</Id><Weapsys>Links</Weapsys><TocFilepath>toc.xml</TocFilepath></Dataset>";
    let toc = r#"<toc><tocEntry title="LINKS"><tocEntry title="Front" filename="wp/front.xml"/>
<tocEntry title="Parts" filename="wp/parts.xml"/><tocEntry title="Long" filename="wp/long.xml"/></tocEntry></toc>"#;
    let front = r#"<etm><para0><title>General Information</title>
<para><xref xrefid="front.scope" callout="Scope"/>.</para>
<para><xref xrefid="front.forms"/>.</para>
<para>Read <link xlink:href=".\micg\guide.pdf" xreftype="hotspot"><title>GUIDE</title></link> first.</para>
</para0><para0 id="front.scope"><title>Scope</title><para>All of it.</para></para0>
<para0 id="front.forms"><title>Forms and Records</title><para>None.</para></para0></etm>"#;
    let sheet = |n: u32| format!(r#"<subfig id="pf.s{n}"><graphic boardno="c"/></subfig>"#);
    let parts = format!(
        r#"<plwp><figure id="pf"><title>Parts</title>{}{}{}</figure>
<pi.item id="i3"><callout assocfig="pf.s1" label="3"/><qty>4</qty><callout assocfig="pf.s3" label="3"/>
<name>SEAL</name><refdes>2W6</refdes><partno>X1</partno></pi.item>
<pi.item id="i4"><callout assocfig="pf.s2" label="4"/><name>CAP</name></pi.item></plwp>"#,
        sheet(1),
        sheet(2),
        sheet(3)
    );
    let steps: String = (1..80).map(|n| format!("<para>Line number {n}.</para>")).collect();
    let long = format!("<etm><para0><title>Long</title>{steps}</para0></etm>");
    let c = r##"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="300" viewBox="0 0 400 300">
<text x="200" y="150" font-family="Arial" font-size="40">3</text></svg>"##;
    let pdf = "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]>>endobj\n\
trailer<</Root 1 0 R>>\n%%EOF";
    let files = [
        ("dataset.xml", dataset),
        ("toc.xml", toc),
        ("wp/front.xml", front),
        ("wp/parts.xml", parts.as_str()),
        ("wp/long.xml", long.as_str()),
        ("wp/c.svg", c),
        ("wp/micg/guide.pdf", pdf),
    ];
    let mut rig = if touch { Rig::touch(name) } else { Rig::new(name) };
    std::fs::create_dir_all(&rig.dir).unwrap();
    let file = rig.dir.join("links.iads");
    std::fs::write(&file, crate::practice::package(&files).unwrap()).unwrap();
    let path = rig.app.add_manual(&file).unwrap();
    let ctx = rig.ctx.clone();
    rig.app.open_manual(&ctx, &path);
    rig.settle();
    rig.app.go(&ctx, Place::Page { manual: path, doc: page_file.into() }, Jump::Top);
    rig.settle();
    rig
}

#[test]
fn a_reference_reads_its_own_words_or_its_targets() {
    let mut rig = with_links("named-links", "wp/front.xml");
    assert!(rig.find("Forms and Records").is_some(), "{}", rig.names());
    rig.click_a(Role::Link, "Scope");
    assert_eq!(page(&rig).flashing(), Some("front.scope"));
}

#[test]
fn a_pdf_link_opens_beside_the_text() {
    let mut rig = with_links("pdf-link", "wp/front.xml");
    let entry = rig.app.current_manual().unwrap().1.pkg.find("wp/micg/guide.pdf");
    rig.click_a(Role::Link, "GUIDE");
    assert_eq!(page(&rig).open_entry(), entry);
    assert!(rig.find("Open in external viewer").is_some(), "{}", rig.names());
    rig.click("Close this file");
    assert_eq!(page(&rig).open_entry(), None);
    rig.click_a(Role::Link, "GUIDE");
    rig.press(egui::Key::Escape);
    assert_eq!(page(&rig).open_entry(), None);
}

#[test]
fn an_item_on_several_sheets_asks_which() {
    let mut rig = with_links("many-sheets", "wp/parts.xml");
    assert!(rig.find("3+").is_some(), "{}", rig.names());
    assert!(rig.find("4+").is_none(), "{}", rig.names());
    rig.click_a(Role::Link, "3+");
    assert!(rig.find("Sheet 3").is_some(), "{}", rig.names());
    rig.click_a(Role::Button, "Sheet 3");
    assert_eq!(page(&rig).shown_sheet(), 2);
    assert_eq!(page(&rig).chosen(), Some("3"));
    // One drawing: straight there.
    rig.click_a(Role::Link, "4");
    assert_eq!(page(&rig).shown_sheet(), 1);
}

#[test]
fn the_keyboard_scrolls_a_page_and_walks_the_contents() {
    let mut rig = with_links("scroll-keys", "wp/long.xml");
    rig.press(egui::Key::PageDown);
    let down = page(&rig).top_block;
    assert!(down > 5, "Page Down went to {down}");
    rig.press(egui::Key::End);
    assert!(page(&rig).top_block > down);
    rig.press(egui::Key::Home);
    assert_eq!(page(&rig).top_block, 0);
    rig.press(egui::Key::Space);
    assert!(page(&rig).top_block > 5);
    rig.key(egui::Key::Space, egui::Modifiers::SHIFT);
    assert_eq!(page(&rig).top_block, 0);

    let mut rig = at_the_seal_page("tree-keys");
    // The last press was in the contents list, so the arrows work there.
    rig.press(egui::Key::ArrowUp);
    rig.press(egui::Key::ArrowUp);
    // Troubleshooting: right opens it, right again goes into it.
    rig.press(egui::Key::ArrowRight);
    rig.press(egui::Key::ArrowRight);
    rig.press(egui::Key::Enter);
    assert!(here(&rig).ends_with("pressure.xml"), "{}\n{}", here(&rig), rig.names());
    // Ctrl+Enter shows the same entry in a new tab.
    let tabs = rig.app.tabs.len();
    rig.key(egui::Key::Enter, egui::Modifiers::CTRL | egui::Modifiers::COMMAND);
    assert_eq!(rig.app.tabs.len(), tabs + 1, "{}", rig.names());
    assert!(here(&rig).ends_with("pressure.xml"), "{}", here(&rig));
    // Left closes the fold-out around it, from the entry's parent.
    rig.press(egui::Key::ArrowLeft);
    rig.press(egui::Key::ArrowLeft);
    assert!(rig.find("Low or No Pressure  [").is_none(), "{}", rig.names());
}

#[test]
fn tab_reaches_a_link_and_enter_follows_it() {
    let mut rig = with_links("tab-link", "wp/front.xml");
    let ctx = rig.ctx.clone();
    for _ in 0..80 {
        rig.press(egui::Key::Tab);
        let focused = ctx.memory(|m| m.focused()).and_then(|f| ctx.read_response(f));
        let scope = rig.seen.iter().find(|n| n.0 == Role::Link && n.1 == "Scope").map(|n| n.2);
        if focused.zip(scope).is_some_and(|(f, at)| f.rect.contains(at)) {
            rig.press(egui::Key::Enter);
            assert_eq!(page(&rig).flashing(), Some("front.scope"));
            return;
        }
    }
    panic!("Tab never reached the link");
}

#[test]
fn menus_and_shortcuts_work_without_a_mouse() {
    let mut rig = at_the_seal_page("menu-keys");
    rig.press(egui::Key::F10);
    rig.press(egui::Key::Enter);
    assert!(egui::Popup::is_any_open(&rig.ctx), "{}", rig.names());
    assert!(rig.ctx.memory(|m| m.focused().is_some()), "no menu entry has the focus");
    rig.press(egui::Key::Escape);
    assert!(!egui::Popup::is_any_open(&rig.ctx));
    rig.key(egui::Key::H, egui::Modifiers::CTRL | egui::Modifiers::SHIFT | egui::Modifiers::COMMAND);
    assert!(rig.find("Clear History").is_some(), "{}", rig.names());
    rig.key(egui::Key::ArrowLeft, egui::Modifiers::ALT);
    assert!(!here(&rig).ends_with("seal.xml"));
    rig.press(egui::Key::F1);
    assert!(rig.find("How to use this reader").is_some(), "{}", rig.names());
    rig.press(egui::Key::Escape);
    assert!(rig.find("How to use this reader").is_none(), "{}", rig.names());
}

#[test]
fn collapse_all_closes_every_fold_out() {
    let mut rig = at_the_seal_page("collapse");
    rig.click("Collapse all");
    assert!(rig.find("Replace the Piston Seal  [").is_none(), "{}", rig.names());
    assert!(rig.seen.iter().any(|n| n.0 == Role::TreeItem && n.1.contains("Maintenance")));
}

#[test]
fn the_pointer_says_click_over_the_dividers_buttons() {
    let mut rig = at_the_seal_page("divider-pointer");
    open_the_drawing(&mut rig);
    let swap = rig.find("Swap sides").expect("no divider");
    assert_eq!(rig.pointer_at(swap), egui::CursorIcon::PointingHand);
    assert_eq!(rig.pointer_at(swap + vec2(0.0, 300.0)), egui::CursorIcon::ResizeHorizontal);
}

#[test]
fn history_saved_under_a_file_name_gets_the_page_name() {
    let mut rig = at_the_seal_page("renamed");
    let (path, manual) = rig.app.current_manual().unwrap();
    for h in &mut rig.app.store.history {
        h.title = "seal.xml".into();
    }
    rig.app.rename_history(&path, &manual);
    assert!(rig.app.store.history[0].title.starts_with("Replace the Piston Seal"));
}

/// A made-up parts list and the list of one of its parts.
fn with_parts(name: &str) -> Rig {
    let dataset = "<Dataset><Id>PARTS</Id><Weapsys>Parts</Weapsys><TocFilepath>toc.xml</TocFilepath></Dataset>";
    let toc = r#"<toc><tocEntry title="PARTS"><tocEntry filename="wp/upper.xml"/>
<tocEntry filename="wp/lower.xml"/></tocEntry></toc>"#;
    let wp = |no: &str, code: &str, title: &str, items: &str| {
        format!(
            r#"<plwp wpno="{no}"><wpidinfo><title>Group {code}: {title}</title></wpidinfo><pi.category>
<figure id="{no}_f" label="6"><title>{title}</title></figure>
<fncgrp><fnccode>{code}</fnccode><fnctitle>{title}</fnctitle></fncgrp>{items}</pi.category></plwp>"#
        )
    };
    let upper = wp(
        "R1",
        "0100",
        "Frame",
        r#"<pi.item id="R1_I_3"><callout assocfig="R1_f" label="3"/><qty>1</qty>
<smr sourcecode="XD" maintcode="OO" recovercode="O"/><partno>P-3</partno><name>BRACKET</name>
<part.breakdown.ref idref="R2"/></pi.item>"#,
    );
    let lower = wp(
        "R2",
        "0145",
        "Bracket",
        r#"<pi.item id="R2_I_1"><nha_item nha.ref="R1_I_3"/><callout assocfig="R2_f" label="1"/>
<qty>2</qty><smr sourcecode="PA" maintcode="OZ" recovercode="Z"/><partno>P-1</partno><name>SCREW</name></pi.item>
<pi.item id="R2_I_2"><callout assocfig="R2_f" label="2"/><name>NOT PROVISIONED</name></pi.item>"#,
    );
    let files = [
        ("dataset.xml", dataset),
        ("toc.xml", toc),
        ("wp/upper.xml", upper.as_str()),
        ("wp/lower.xml", lower.as_str()),
    ];
    let mut rig = Rig::new(name);
    std::fs::create_dir_all(&rig.dir).unwrap();
    let file = rig.dir.join("parts.iads");
    std::fs::write(&file, crate::practice::package(&files).unwrap()).unwrap();
    let path = rig.app.add_manual(&file).unwrap();
    let ctx = rig.ctx.clone();
    rig.app.open_manual(&ctx, &path);
    rig.settle();
    rig.app.go(&ctx, Place::Page { manual: path, doc: "wp/upper.xml".into() }, Jump::Top);
    rig.settle();
    rig
}

#[test]
fn the_arrows_move_between_a_part_and_its_assembly() {
    let mut rig = with_parts("arrows");
    assert!(rig.find("View next higher assembly").is_none(), "{}", rig.names());
    rig.click("View parts breakdown");
    assert_eq!(here(&rig), "wp/lower.xml");
    rig.click("View next higher assembly");
    assert_eq!(here(&rig), "wp/upper.xml");
    assert_eq!(page(&rig).flashing(), Some("R1_I_3"));
}

#[test]
fn the_cart_counts_its_lines_and_saves_them() {
    let mut rig = with_parts("cart");
    rig.click("View parts breakdown");
    assert!(rig.find("Parts cart").is_none(), "an empty cart shows nothing");
    // Only the provisioned part can be ordered; asking twice orders two.
    rig.click("Add to the parts cart");
    rig.click("Add to the parts cart");
    assert_eq!(rig.app.store.cart.len(), 1);
    let line = rig.app.store.cart[0].clone();
    assert_eq!((line.fig.as_str(), line.partno.as_str(), line.ordered()), ("6", "P-1", 2));
    rig.click("Parts cart");
    assert!(rig.find("Shopping Cart").is_some(), "{}", rig.names());
    rig.click("Export...");
    assert_eq!(rig.app.saved.last().map(|s| s.0.as_str()), Some("Shopping Cart Export.xlsx"));
    assert!(rig.app.store.cart.is_empty(), "the cart is cleared on export");
}

#[test]
fn the_spreadsheet_button_saves_the_pages_parts_list() {
    let mut rig = with_parts("sheet");
    rig.click("View parts breakdown");
    rig.click("Add to the parts cart");
    rig.click("Save the parts list as a spreadsheet");
    assert_eq!(rig.app.saved.last().map(|s| s.0.as_str()), Some("R2_parts_info.xlsx"));
    assert_eq!(rig.app.store.cart.len(), 1, "the cart is left alone");
}

#[test]
fn a_search_result_can_open_in_a_new_tab() {
    let mut rig = with_parts("search-tab");
    rig.app.search.set_text("screw");
    rig.app.open_search();
    rig.settle();
    let tabs = rig.app.tabs.len();
    let at = rig.find("Group 0145: Bracket").unwrap_or_else(|| panic!("{}", rig.names()));
    // The result in the side panel, not the contents entry or a tab.
    let at = rig
        .seen
        .iter()
        .filter(|n| n.0 == Role::Link && n.1.contains("Group 0145"))
        .map(|n| n.2)
        .next()
        .unwrap_or(at);
    let button = |pressed| Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Secondary,
        pressed,
        modifiers: Default::default(),
    };
    rig.time += 1.0;
    rig.step(vec![Event::PointerMoved(at)]);
    rig.step(vec![button(true)]);
    rig.step(vec![button(false)]);
    rig.settle();
    rig.click("Open in new tab");
    assert_eq!(rig.app.tabs.len(), tabs + 1, "{}", rig.names());
    assert_eq!(here(&rig), "wp/lower.xml");
}

#[test]
fn a_link_to_a_listed_form_reads_as_its_number() {
    let dataset = "<Dataset><Id>FORMS</Id><Weapsys>Forms</Weapsys><TocFilepath>toc.xml</TocFilepath></Dataset>";
    let toc = r#"<toc><tocEntry title="FORMS"><tocEntry title="Front" filename="wp/front.xml"/>
<tocEntry title="List" filename="wp/list.xml"/></tocEntry></toc>"#;
    let front = r#"<etm><para0><title>Front</title><para>Use <xref wpid="L1" itemid="F2"/>.</para></para0></etm>"#;
    let list = r#"<refwp wpno="L1"><publist><pubident id="F2"><name><extref docno="Form 99"/></name>
<title>A made-up form</title></pubident></publist></refwp>"#;
    let files = [("dataset.xml", dataset), ("toc.xml", toc), ("wp/front.xml", front), ("wp/list.xml", list)];
    let mut rig = Rig::new("listed-form");
    std::fs::create_dir_all(&rig.dir).unwrap();
    let file = rig.dir.join("forms.iads");
    std::fs::write(&file, crate::practice::package(&files).unwrap()).unwrap();
    let path = rig.app.add_manual(&file).unwrap();
    let ctx = rig.ctx.clone();
    rig.app.open_manual(&ctx, &path);
    rig.settle();
    rig.app.go(&ctx, Place::Page { manual: path, doc: "wp/front.xml".into() }, Jump::Top);
    rig.settle();
    rig.click_a(Role::Link, "Form 99");
    assert_eq!(here(&rig), "wp/list.xml");
}

#[test]
fn a_contents_entry_can_open_in_a_new_tab() {
    let mut rig = with_parts("toc-tab");
    rig.app.panel = Some(Panel::Toc);
    rig.settle();
    let entry = |rig: &Rig| {
        let row = rig.seen.iter().find(|n| n.0 == Role::TreeItem && n.1.contains("Group 0145"));
        row.map(|n| n.2).unwrap_or_else(|| panic!("{}", rig.names()))
    };
    // The right button offers it.
    let tabs = rig.app.tabs.len();
    let at = entry(&rig);
    let button = |pos, button, pressed| Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Default::default(),
    };
    rig.time += 1.0;
    rig.step(vec![Event::PointerMoved(at)]);
    rig.step(vec![button(at, egui::PointerButton::Secondary, true)]);
    rig.step(vec![button(at, egui::PointerButton::Secondary, false)]);
    rig.settle();
    rig.click("Open in new tab");
    assert_eq!(rig.app.tabs.len(), tabs + 1, "{}", rig.names());
    assert_eq!(here(&rig), "wp/lower.xml");
    // So does the middle button, and the first tab stays where it was.
    let at = entry(&rig);
    rig.time += 1.0;
    rig.step(vec![Event::PointerMoved(at)]);
    rig.step(vec![button(at, egui::PointerButton::Middle, true)]);
    rig.step(vec![button(at, egui::PointerButton::Middle, false)]);
    rig.settle();
    assert_eq!(rig.app.tabs.len(), tabs + 2);
    let first = &rig.app.tabs[tabs - 1].place;
    assert!(matches!(first, Place::Page { doc, .. } if doc == "wp/upper.xml"));
}

#[test]
fn finding_on_a_page_lights_the_word_itself() {
    let rows: String = (0..80)
        .map(|n| format!("<row><entry>dynamic row {n:02}</entry><entry>plain</entry></row>"))
        .collect();
    let wp = format!(
        r#"<gim wpno="W1"><wpidinfo><title>Words</title></wpidinfo><para>Chemical mic one</para>
<table><tgroup cols="2"><tbody>{rows}</tbody></tgroup></table><para>MIC at the end</para></gim>"#
    );
    let dataset = "<Dataset><Id>WORDS</Id><Weapsys>Words</Weapsys><TocFilepath>toc.xml</TocFilepath></Dataset>";
    let toc = r#"<toc><tocEntry title="WORDS"><tocEntry filename="wp/words.xml"/></tocEntry></toc>"#;
    let files = [("dataset.xml", dataset), ("toc.xml", toc), ("wp/words.xml", wp.as_str())];
    let mut rig = Rig::new("find-word");
    std::fs::create_dir_all(&rig.dir).unwrap();
    let file = rig.dir.join("words.iads");
    std::fs::write(&file, crate::practice::package(&files).unwrap()).unwrap();
    let path = rig.app.add_manual(&file).unwrap();
    let ctx = rig.ctx.clone();
    rig.app.open_manual(&ctx, &path);
    rig.settle();
    let words = Place::Page { manual: path, doc: "wp/words.xml".into() };
    rig.app.go(&ctx, words, Jump::Top);
    rig.settle();
    assert_eq!(here(&rig), "wp/words.xml", "{}", rig.names());

    rig.key(egui::Key::F, egui::Modifiers::CTRL | egui::Modifiers::COMMAND);
    rig.step(vec![Event::Text("mic".into())]);
    rig.settle();
    // Part of a longer word, and short, is still marked; capitals do not matter.
    let mut wanted = vec!["mical mic one".to_string(), "mic one".to_string()];
    wanted.extend((0..80).map(|n| format!("mic row {n:02}")));
    wanted.push("MIC at the end".to_string());
    // Every match in turn, down the long table and back round to the first.
    for (i, text) in wanted.iter().chain(wanted.first()).enumerate() {
        let (shown, spot) = page(&rig).found().unwrap_or_else(|| panic!("match {i} not drawn"));
        assert_eq!(&shown, text, "match {i}");
        assert!(spot.min.y > 100.0 && spot.max.y < 1050.0, "match {i} is off screen: {spot:?}");
        rig.press(egui::Key::F3);
    }
}

#[test]
fn finding_on_a_parts_list_lights_the_word() {
    let mut rig = with_parts("find-part");
    let Place::Page { manual, .. } = rig.app.tab().place.clone() else { panic!("{}", here(&rig)) };
    let ctx = rig.ctx.clone();
    rig.app.go(&ctx, Place::Page { manual, doc: "wp/lower.xml".into() }, Jump::Top);
    rig.settle();
    rig.key(egui::Key::F, egui::Modifiers::CTRL | egui::Modifiers::COMMAND);
    rig.step(vec![Event::Text("oz".into())]);
    rig.settle();
    let (shown, _) = page(&rig).found().expect("nothing marked");
    assert!(shown.to_ascii_lowercase().starts_with("oz"), "{shown}");
}

/// A made-up manual with both kinds of troubleshooting page.
fn at_troubleshooting(name: &str, page_file: &str) -> Rig {
    let dataset = "<Dataset><Id>FAULTS</Id><Weapsys>Faults</Weapsys><TocFilepath>toc.xml</TocFilepath></Dataset>";
    let toc = r#"<toc><tocEntry title="FAULTS"><tocEntry title="Tree" filename="wp/tree.xml"/>
<tocEntry title="Guided" filename="wp/guided.xml"/></tocEntry></toc>"#;
    let tree = r#"<tswp><tsproc><logicproc>
<origin origin="o"><test><step1><para>Check the battery.</para></step1></test>
<answer answerval="yes" idref="b2"/><answer answerval="no" idref="e1"/></origin>
<warning><para>High voltage here.</para></warning>
<testblock branch="b2"><test><step1><para>Check the fuse.</para></step1></test>
<answer answerval="value" value="12 VDC" idref="e1"/></testblock>
<endblock branch="e1"><step1><para>Replace the battery.</para></step1></endblock>
</logicproc></tsproc>
<followon.maintsk><proc><step1><para>Close the hood.</para></step1></proc></followon.maintsk></tswp>"#;
    let set = |value: &str| {
        format!(
            r#"<statemanipulation><variableref name="lit"/><expression><boolean><{value}/></boolean></expression></statemanipulation>"#
        )
    };
    let guided = format!(
        r#"<tswp><testwithstate><title>Power Test</title>
<reasonfortest>Not for the reader.</reasonfortest>
<interaction><binarymenu answer="yesno"><prompt>Is the light on?</prompt>
<yesstate>{}</yesstate><nostate>{}</nostate></binarymenu></interaction>
<evaluate><if><expression><variableref name="lit"/></expression>
<then><resultwithstate><para>Power is good.</para></resultwithstate></then>
<else><resultwithoutstate><para>Replace the relay.</para></resultwithoutstate></else></if></evaluate>
</testwithstate></tswp>"#,
        set("true"),
        set("false")
    );
    let files = [
        ("dataset.xml", dataset),
        ("toc.xml", toc),
        ("wp/tree.xml", tree),
        ("wp/guided.xml", guided.as_str()),
    ];
    let mut rig = Rig::new(name);
    std::fs::create_dir_all(&rig.dir).unwrap();
    let file = rig.dir.join("faults.iads");
    std::fs::write(&file, crate::practice::package(&files).unwrap()).unwrap();
    let path = rig.app.add_manual(&file).unwrap();
    let ctx = rig.ctx.clone();
    rig.app.open_manual(&ctx, &path);
    rig.settle();
    rig.app.go(&ctx, Place::Page { manual: path, doc: page_file.into() }, Jump::Top);
    rig.settle();
    rig
}

fn shown(rig: &Rig, words: &str) -> bool {
    rig.find(words).is_some()
}

#[test]
fn a_logic_tree_opens_one_answer_at_a_time() {
    let mut rig = at_troubleshooting("logic-tree", "wp/tree.xml");
    assert!(shown(&rig, "Check the battery"), "{}", rig.names());
    // A warning between two blocks is always there.
    assert!(shown(&rig, "High voltage here"), "{}", rig.names());
    assert!(!shown(&rig, "Check the fuse") && !shown(&rig, "Close the hood"));
    rig.click_a(Role::Button, "YES");
    assert!(shown(&rig, "Check the fuse"), "{}", rig.names());
    assert!(!rig.seen.iter().any(|n| n.0 == Role::Button && n.1 == "NO"), "{}", rig.names());
    // A reading is offered as the file writes it.
    rig.click_a(Role::Button, "12 VDC");
    assert!(shown(&rig, "Replace the battery") && shown(&rig, "Close the hood"), "{}", rig.names());
    rig.click_a(Role::Button, "UNDO");
    assert!(!shown(&rig, "Check the fuse") && !shown(&rig, "Replace the battery"));
    rig.click_a(Role::Button, "Show all steps");
    assert!(shown(&rig, "Check the fuse") && shown(&rig, "Close the hood"), "{}", rig.names());
    assert!(shown(&rig, "NO - GO TO STEP 3"), "{}", rig.names());
}

#[test]
fn a_diagnostic_test_shows_the_result_of_its_answer_and_keeps_it() {
    let mut rig = at_troubleshooting("diagnostic", "wp/guided.xml");
    assert!(shown(&rig, "Is the light on"), "{}", rig.names());
    assert!(!shown(&rig, "Not for the reader"));
    assert!(!shown(&rig, "Power is good") && !shown(&rig, "Replace the relay"));
    rig.click_a(Role::Button, "NO");
    assert!(shown(&rig, "Replace the relay") && !shown(&rig, "Power is good"), "{}", rig.names());
    // Another page and back again: the answer is still given.
    let ctx = rig.ctx.clone();
    let path = rig.app.tab().place.manual().unwrap().clone();
    rig.app.go(&ctx, Place::Page { manual: path.clone(), doc: "wp/tree.xml".into() }, Jump::Top);
    rig.settle();
    rig.app.go(&ctx, Place::Page { manual: path, doc: "wp/guided.xml".into() }, Jump::Top);
    rig.settle();
    assert!(shown(&rig, "Replace the relay"), "{}", rig.names());
    rig.click_a(Role::Button, "Start over");
    assert!(!shown(&rig, "Replace the relay"), "{}", rig.names());
    rig.click_a(Role::Button, "YES");
    assert!(shown(&rig, "Power is good"), "{}", rig.names());
}

#[test]
fn both_kinds_of_troubleshooting_page_print() {
    for (name, page_file) in [("print-tree", "wp/tree.xml"), ("print-guided", "wp/guided.xml")] {
        let mut rig = at_troubleshooting(name, page_file);
        rig.click("Print or save as PDF");
        for _ in 0..600 {
            if rig.app.printed.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            rig.step(Vec::new());
        }
        let file = rig.app.printed.take().expect("no PDF was handed to the reader");
        let bytes = std::fs::read(&file).unwrap();
        let _ = std::fs::remove_file(file);
        let pdf = crate::media::Pdf::open(bytes).unwrap();
        let sheet = pdf.render(0, 1.0).unwrap();
        assert!(sheet.pixels().filter(|p| p[0] < 100 && p[3] > 200).count() > 500, "blank");
    }
}

#[test]
fn scrolling_the_text_does_not_change_the_drawing_beside_it() {
    let dataset = "<Dataset><Id>TWO</Id><Weapsys>Two</Weapsys><TocFilepath>toc.xml</TocFilepath></Dataset>";
    let toc = r#"<toc><tocEntry title="TWO"><tocEntry title="Long" filename="wp/long.xml"/></tocEntry></toc>"#;
    let lines = |from: u32, to: u32| -> String {
        (from..to).map(|n| format!("<para>Line number {n}.</para>")).collect()
    };
    let long = format!(
        r#"<etm><para0><title>Long</title>
<figure id="fa"><title>First</title><graphic boardno="c"/></figure>{}
<figure id="fb"><title>Second</title><graphic boardno="c"/></figure>{}</para0></etm>"#,
        lines(1, 60),
        lines(60, 120)
    );
    let c = r##"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="300" viewBox="0 0 400 300">
<text x="200" y="150" font-family="Arial" font-size="40">3</text></svg>"##;
    let files = [
        ("dataset.xml", dataset),
        ("toc.xml", toc),
        ("wp/long.xml", long.as_str()),
        ("wp/c.svg", c),
    ];
    let mut rig = Rig::new("figure-stays");
    std::fs::create_dir_all(&rig.dir).unwrap();
    let file = rig.dir.join("two.iads");
    std::fs::write(&file, crate::practice::package(&files).unwrap()).unwrap();
    let path = rig.app.add_manual(&file).unwrap();
    let ctx = rig.ctx.clone();
    rig.app.open_manual(&ctx, &path);
    rig.settle();
    rig.app.go(&ctx, Place::Page { manual: path, doc: "wp/long.xml".into() }, Jump::Top);
    rig.settle();
    // Scrolling past the figures does not open the pane.
    rig.press(egui::Key::PageDown);
    rig.press(egui::Key::PageDown);
    rig.press(egui::Key::End);
    assert!(!page(&rig).pane_open(), "scrolling opened the pane");
    rig.press(egui::Key::Home);
    open_the_drawing(&mut rig);
    rig.press(egui::Key::PageDown);
    rig.press(egui::Key::PageDown);
    let shown = page(&rig).shown_figure();
    // All the way down, where the second figure is on screen.
    rig.press(egui::Key::End);
    assert!(page(&rig).top_block > 30, "the text did not scroll");
    assert_eq!(page(&rig).shown_figure(), shown, "the drawing followed the text");
    rig.press(egui::Key::Home);
    assert_eq!(page(&rig).shown_figure(), shown, "the drawing followed the text back");
}

#[test]
fn on_a_phone_the_menu_bar_sits_below_the_status_bar() {
    let mut rig = Rig::new("inset");
    let plain = rig.find("File").expect("the File menu").y;
    rig.app.top_inset = 36.0;
    rig.settle();
    let lowered = rig.find("File").expect("the File menu").y;
    assert!((lowered - plain - 36.0).abs() < 1.0, "{plain} then {lowered}");
}

#[test]
fn our_own_file_list_shows_manuals_then_everything_and_opens_folders() {
    let mut rig = Rig::new("filelist");
    let folder = rig.dir.join("shelf");
    std::fs::create_dir_all(folder.join("sub")).unwrap();
    std::fs::write(folder.join("book.iads"), b"x").unwrap();
    std::fs::write(folder.join("notes.txt"), b"x").unwrap();
    rig.app.dialog = Some(Dialog::PickFile {
        folder: folder.clone(),
        want: super::dialogs::Want::Manual,
        show_all: false,
        access: true,
        checked: 0.0,
    });
    rig.settle();
    assert!(rig.find("book.iads").is_some(), "{}", rig.names());
    assert!(rig.find("notes.txt").is_none(), "only manuals at first");
    assert!(rig.find("Up one folder").is_some());
    rig.click("Show all files, not only manuals");
    assert!(rig.find("notes.txt").is_some(), "{}", rig.names());
    rig.click("sub");
    assert!(rig.find("There is nothing in this folder.").is_some(), "{}", rig.names());
}

#[test]
fn the_file_list_says_so_when_android_has_not_allowed_files() {
    let mut rig = Rig::new("noaccess");
    rig.app.dialog = Some(Dialog::PickFile {
        folder: rig.dir.clone(),
        want: super::dialogs::Want::Manual,
        show_all: false,
        access: false,
        checked: 1.0e9,
    });
    rig.settle();
    assert!(rig.find("Allow access to files").is_some(), "{}", rig.names());
}

#[test]
fn the_user_manual_opens_from_the_help_menu_and_jumps_to_a_chapter() {
    let mut rig = Rig::new("usermanual");
    rig.click("Help");
    rig.click("User Manual");
    rig.settle();
    assert!(rig.find("Chapters").is_some(), "{}", rig.names());
    let first = super::manual_view::chapters(super::manual_view::pieces())[1].to_string();
    rig.click(&first);
    rig.settle();
    assert!(matches!(rig.app.dialog, Some(Dialog::Manual { .. })));
    rig.click("Close");
    rig.settle();
    assert!(rig.app.dialog.is_none());
}

// ---- The touch layout ----

/// Open the practice manual's drawing page in the touch layout, from the start page.
fn touch_seal_page(name: &str) -> Rig {
    let mut rig = Rig::touch(name);
    // The start page lists the library as cards.
    rig.click("PRACTICE MANUAL");
    rig.click("Menu");
    rig.click("Maintenance");
    rig.click("Replace the Piston Seal");
    assert!(here(&rig).ends_with("seal.xml"), "{}", here(&rig));
    rig
}

#[test]
fn the_touch_layout_opens_a_page_from_the_drawer_and_closes_the_drawer() {
    let mut rig = touch_seal_page("touch-drawer");
    assert!(rig.app.touch.drawer.is_none(), "the drawer stayed open after a page was chosen");
    assert!(rig.app.panel.is_none());
    // A finger-sized bar: back, forward, next, more.
    for name in ["Back", "Forward", "More", "Menu", "Tabs", "Search"] {
        assert!(rig.find(name).is_some(), "no {name:?}:\n{}", rig.names());
    }
    // The desktop menus and toolbar are not drawn.
    assert!(rig.find("File").is_none() && rig.find("Print").is_none(), "{}", rig.names());
    rig.click("Menu");
    for name in ["Home", "Library", "Table of Contents", "History", "Search", "Notes", "Settings", "Help"] {
        assert!(rig.find(name).is_some(), "the rail lacks {name:?}:\n{}", rig.names());
    }
    no_trace_of(&rig, &["bookmark"]);
}

#[test]
fn the_sheet_holds_find_note_configuration_and_pdf_but_no_bookmark() {
    let mut rig = touch_seal_page("touch-sheet");
    rig.click("More");
    for name in ["Find on page", "Create a new note", "Change current configuration", "Make a PDF of this page", "Settings"] {
        assert!(rig.find(name).is_some(), "the sheet lacks {name:?}:\n{}", rig.names());
    }
    no_trace_of(&rig, &["bookmark"]);
    rig.click("Find on page");
    assert!(page(&rig).find_open(), "find on page did not open");
    assert!(!rig.app.touch.sheet);
}

#[test]
fn back_closes_what_is_on_top_before_it_goes_back_a_page() {
    let mut rig = touch_seal_page("touch-back");
    rig.click("More");
    assert!(rig.app.touch.sheet);
    rig.press(egui::Key::BrowserBack);
    assert!(!rig.app.touch.sheet && here(&rig).ends_with("seal.xml"));
    rig.click("Menu");
    rig.press(egui::Key::BrowserBack);
    assert!(rig.app.touch.drawer.is_none() && here(&rig).ends_with("seal.xml"));
    rig.click("More");
    rig.click("Find on page");
    rig.press(egui::Key::BrowserBack);
    assert!(!page(&rig).find_open() && here(&rig).ends_with("seal.xml"));
    open_the_drawing(&mut rig);
    rig.press(egui::Key::BrowserBack);
    assert!(!page(&rig).pane_open(), "Back left the drawing open");
    assert!(here(&rig).ends_with("seal.xml"), "Back went a page back too soon");
    rig.press(egui::Key::BrowserBack);
    assert!(!here(&rig).ends_with("seal.xml"), "the last Back did not go back a page");
}

#[test]
fn switching_the_interface_keeps_the_page_the_tabs_and_the_history() {
    let mut rig = touch_seal_page("touch-switch");
    let (page_before, tabs, history) =
        (here(&rig), rig.app.tabs.len(), rig.app.store.history.len());
    rig.click("More");
    rig.click("Settings");
    assert!(rig.app.touch.settings);
    rig.click("Desktop (menus, toolbar and panels)");
    assert!(rig.app.store.desktop_interface);
    rig.app.touch.settings = false;
    rig.settle();
    assert!(!rig.app.is_touch());
    assert_eq!(here(&rig), page_before);
    assert_eq!((rig.app.tabs.len(), rig.app.store.history.len()), (tabs, history));
    // The menus are back.
    assert!(rig.find("File").is_some(), "{}", rig.names());
    // And back again, from the View menu.
    rig.click_a(Role::MenuItem, "View");
    rig.click("Interface");
    rig.click("Touch");
    assert!(rig.app.is_touch() && !rig.app.store.desktop_interface);
    assert_eq!(here(&rig), page_before);
    assert_eq!((rig.app.tabs.len(), rig.app.store.history.len()), (tabs, history));
}

#[test]
fn the_page_of_tabs_closes_a_tab_and_comes_back_with_done() {
    let mut rig = touch_seal_page("touch-tabs");
    rig.click("Tabs");
    for _ in 0..200 {
        if rig.app.touch.tabs {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        rig.step(Vec::new());
    }
    rig.settle();
    assert!(rig.app.touch.tabs, "the page of tabs did not open:\n{}", rig.names());
    for name in ["Close all tabs", "New tab", "Done", "Close tab"] {
        assert!(rig.find(name).is_some(), "no {name:?}:\n{}", rig.names());
    }
    rig.click("New tab");
    assert_eq!(rig.app.tabs.len(), 2);
    assert!(!rig.app.touch.tabs);
    rig.click("Tabs");
    for _ in 0..200 {
        if rig.app.touch.tabs {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        rig.step(Vec::new());
    }
    rig.settle();
    rig.click("Done");
    assert!(!rig.app.touch.tabs);
}

#[test]
fn the_touch_figure_pane_is_half_the_page_and_can_fill_it() {
    let mut rig = touch_seal_page("touch-figure");
    open_the_drawing(&mut rig);
    assert!(rig.find("Show the drawing full screen").is_some(), "{}", rig.names());
    rig.click("Show the drawing full screen");
    assert!(rig.find("Show the drawing full screen").is_none(), "still offered full screen");
    // The X goes back to the half, the next one puts the drawing away.
    rig.click("Close the drawing");
    assert!(page(&rig).pane_open());
    rig.click("Close the drawing");
    assert!(!page(&rig).pane_open());
}

#[test]
fn the_desktop_layout_still_has_its_menus_toolbar_and_panels() {
    let mut rig = Rig::new("desktop-still");
    assert!(!rig.app.is_touch());
    for name in ["File", "Edit", "View", "Help"] {
        assert!(rig.find(name).is_some(), "no {name:?}:\n{}", rig.names());
    }
    // Every version offers the switch to the touch layout.
    rig.click_a(Role::MenuItem, "View");
    assert!(rig.find("Interface").is_some(), "{}", rig.names());
}

#[test]
fn the_drawer_rail_switches_between_contents_history_search_and_notes() {
    let mut rig = touch_seal_page("touch-rail");
    rig.click("Menu");
    for (button, panel) in [
        ("History", Panel::History),
        ("Search", Panel::Search),
        ("Notes", Panel::Notes),
        ("Table of Contents", Panel::Toc),
    ] {
        // The rail is the strip at the left edge (the top bar has a Search field too).
        let at = rig.seen.iter().find(|n| n.0 == Role::Button && n.1 == button && n.2.x < 60.0).map(|n| n.2);
        rig.click_at(at.unwrap_or_else(|| panic!("no {button} on the rail:\n{}", rig.names())));
        rig.step(Vec::new());
        assert_eq!(rig.app.touch.drawer, Some(super::touch::Section::Panel(panel)), "{button} did nothing");
        assert_eq!(rig.app.panel, Some(panel), "{button} left the wrong panel");
    }
    // Help opens its list, and the panel is let go.
    let help = rig.seen.iter().find(|n| n.0 == Role::Button && n.1 == "Help" && n.2.x < 60.0).map(|n| n.2);
    rig.click_at(help.expect("no Help on the rail"));
    assert_eq!(rig.app.touch.drawer, Some(super::touch::Section::Help));
}

#[test]
fn a_touch_drawing_only_pans_and_the_page_text_is_not_selected_by_dragging() {
    let mut rig = touch_seal_page("touch-pan");
    open_the_drawing(&mut rig);
    rig.settle();
    // The tool the person picked on the desktop does not matter here.
    assert!(rig.find("Drag a box to zoom").is_none() && rig.find("Zoom mode").is_none(), "{}", rig.names());
    assert!(!rig.ctx.global_style().interaction.selectable_labels || theme::touch());
}

#[test]
fn sliding_a_contents_heading_sideways_does_not_open_it() {
    let mut rig = touch_seal_page("touch-slide");
    rig.click("Menu");
    rig.click("Table of Contents");
    rig.settle();
    let at = rig.find("Maintenance").expect("no Maintenance heading");
    let before = here(&rig);
    // A finger drag along the heading is a slide, not a tap.
    rig.drag(at, at - vec2(60.0, 0.0));
    rig.settle();
    assert_eq!(here(&rig), before, "a sideways drag opened a page");
    assert!(rig.app.touch.drawer.is_some(), "the drawer closed");
}

#[test]
fn the_touch_layout_has_a_notes_tab_that_pulls_out_a_drawer() {
    let mut rig = touch_seal_page("touch-notes");
    // A tab at the edge, even with no note on the page.
    assert!(rig.find("Show the notes of this page (0 notes)").is_some(), "{}", rig.names());
    rig.click("Show the notes of this page (0 notes)");
    assert!(rig.app.touch.notes_open);
    assert!(rig.find("Add note").is_some() && rig.find("Close the notes").is_some(), "{}", rig.names());
    // Adding a note from the drawer.
    rig.click("Add note");
    rig.type_into(Role::MultilineTextInput, "Check the groove");
    rig.click("Save");
    assert_eq!(rig.app.store.notes.len(), 1);
    assert!(rig.find("Edit note: Check the groove").is_some(), "{}", rig.names());
    // Back puts the drawer away, and the tab then says there is one note.
    let ctx = rig.ctx.clone();
    assert!(super::touch::back(&mut rig.app, &ctx));
    rig.settle();
    assert!(!rig.app.touch.notes_open);
    assert!(rig.find("Show the notes of this page (1 note)").is_some(), "{}", rig.names());
    // A drag across the page, from the tab, pulls it out too; the close button pushes it in.
    let tab = rig.find("Show the notes of this page (1 note)").unwrap();
    rig.drag(tab, tab - vec2(80.0, 0.0));
    assert!(rig.app.touch.notes_open, "dragging the tab did not open the notes");
    rig.click("Close the notes");
    rig.settle();
    assert!(!rig.app.touch.notes_open);
    // The desktop layout is untouched by all this.
    let desktop = Rig::new("touch-notes-desktop");
    assert!(desktop.find("Show the notes of this page (0 notes)").is_none());
}

/// Hold a finger on `pos` for `seconds` (a touch, which the pointer events alone are not).
fn hold(rig: &mut Rig, pos: Pos2, seconds: f64) {
    let id = egui::TouchId(1);
    let touch = |phase| Event::Touch { device_id: egui::TouchDeviceId(1), id, phase, pos, force: None };
    let button = |pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    rig.time += 1.0;
    rig.step(vec![Event::PointerMoved(pos)]);
    rig.step(vec![touch(egui::TouchPhase::Start), button(true)]);
    for _ in 0..(seconds / 0.05) as usize {
        rig.step(Vec::new());
    }
}

#[test]
fn holding_a_finger_on_the_page_text_offers_copy_and_search_for_the_word() {
    let mut rig = touch_seal_page("touch-hold");
    let spot = page(&rig).link_spots.first().map(|s| s.0.center()).expect("no link on the page");
    hold(&mut rig, spot, 1.2);
    let names = rig.names();
    assert!(names.contains("Copy this paragraph"), "{names}");
    assert!(names.contains("Select text…") && names.contains("Search the manual for"), "{names}");
    // The same menu keeps what a held link always offered.
    for original in ["Open in the side pane", "Open in a new tab", "Properties…"] {
        assert!(names.contains(original), "the held link lost {original:?}:\n{names}");
    }
    assert!(names.contains("Find “") && names.contains("Add a note to this page…"), "{names}");
    rig.click("Copy this paragraph");
    assert_eq!(rig.app.message.as_ref().map(|m| m.0.as_str()), Some("Copied."));
}

fn text_is_selected(rig: &Rig) -> bool {
    rig.ctx
        .plugin::<egui::text_selection::LabelSelectionState>()
        .lock()
        .has_selection()
}

#[test]
fn dragging_across_page_text_selects_it_on_the_desktop_but_never_on_touch() {
    for (touch, selected) in [(false, true), (true, false)] {
        let mut rig = if touch { touch_seal_page("select-touch") } else { at_the_seal_page("select-desktop") };
        let line = page(&rig).link_spots.first().map(|s| s.0.center()).expect("no link on the page");
        rig.drag(line - vec2(60.0, 0.0), line + vec2(60.0, 0.0));
        assert_eq!(text_is_selected(&rig), selected, "touch: {touch}");
    }
}

#[test]
fn page_text_is_drawn_in_both_layouts() {
    for (touch, name) in [(false, "draw-desktop"), (true, "draw-touch")] {
        let rig = if touch { touch_seal_page(name) } else { at_the_seal_page(name) };
        assert!(
            rig.painted.contains("Remove the old seal from its groove."),
            "touch: {touch}; drawn on screen:\n{}",
            rig.painted
        );
    }
}

/// A finger sliding from one spot to another, as the phone reports it: touch events and
/// the pointer events that go with them.
fn finger_drag(rig: &mut Rig, from: Pos2, to: Pos2) {
    let id = egui::TouchId(1);
    let touch = |phase, pos| Event::Touch { device_id: egui::TouchDeviceId(1), id, phase, pos, force: None };
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    rig.time += 1.0;
    rig.step(vec![Event::PointerMoved(from)]);
    rig.step(vec![touch(egui::TouchPhase::Start, from), button(from, true)]);
    for n in 1..=8 {
        let at = from + (to - from) * (n as f32 / 8.0);
        rig.step(vec![Event::PointerMoved(at), touch(egui::TouchPhase::Move, at)]);
    }
    rig.step(vec![touch(egui::TouchPhase::End, to), button(to, false), Event::PointerGone]);
    rig.settle();
}

#[test]
fn a_finger_dragged_up_the_page_scrolls_it_wherever_it_lands() {
    let mut rig = with_links_on("touch-scroll", "wp/long.xml", true);
    // Start the drag at many heights and widths: on a line of text, between lines, in the margin.
    let mut failures = Vec::new();
    for _ in 0..5 {
        rig.step(Vec::new());
    }
    for y in (120..800).step_by(23) {
        for x in [400.0_f32, 20.0, 60.0, 130.0] {
            rig.press(egui::Key::Home);
            rig.settle();
            assert_eq!(page(&rig).top_block, 0);
            finger_drag(&mut rig, pos2(x, y as f32), pos2(x, y as f32 - 300.0));
            if page(&rig).top_block == 0 {
                failures.push((x, y));
            }
        }
    }
    assert!(failures.is_empty(), "the page did not scroll when a finger started at {failures:?}");
}


#[test]
fn every_version_can_switch_to_the_touch_layout_and_back() {
    // A computer starts on Desktop, with no `--touch`.
    let mut rig = at_the_seal_page("any-switch");
    assert!(!rig.app.is_touch());
    let page_before = here(&rig);
    rig.click_a(Role::MenuItem, "View");
    rig.click("Interface");
    rig.click("Touch");
    assert!(rig.app.is_touch(), "Touch did not switch on");
    assert!(rig.find("Print").is_none(), "{}", rig.names());
    assert_eq!(here(&rig), page_before);
    // Back from the touch settings page.
    rig.click("More");
    rig.click("Settings");
    rig.click("Desktop (menus, toolbar and panels)");
    rig.app.touch.settings = false;
    rig.settle();
    assert!(!rig.app.is_touch());
    assert!(rig.find("File").is_some(), "{}", rig.names());
}

#[test]
fn restore_initial_view_puts_the_panels_back_and_keeps_the_page() {
    let mut rig = at_the_seal_page("restore-view");
    let (page_before, tabs, history) = (here(&rig), rig.app.tabs.len(), rig.app.store.history.len());
    rig.app.panel_width = [610.0, 640.0];
    rig.app.panel = Some(Panel::History);
    rig.settle();
    rig.click_a(Role::MenuItem, "View");
    rig.click("Restore Initial View");
    assert_eq!(rig.app.panel_width, [320.0, 400.0]);
    assert_eq!(rig.app.panel, Some(Panel::Toc));
    assert!(!page(&rig).pane_open());
    assert_eq!(here(&rig), page_before);
    assert_eq!((rig.app.tabs.len(), rig.app.store.history.len()), (tabs, history));
}

#[test]
fn the_touch_sheet_offers_restore_initial_view() {
    let mut rig = touch_seal_page("touch-restore");
    rig.click("More");
    rig.click("Restore initial view");
    assert!(!rig.app.touch.sheet, "the sheet stayed open");
    assert!(rig.app.panel.is_none() && rig.app.touch.drawer.is_none());
}

/// Makes a one-page manual from `page_xml`, prints that page and returns the first sheet of the PDF
/// as it is drawn.
fn printed_sheet(name: &str, page_xml: &str) -> (crate::media::Pdf, Vec<u8>) {
    let dataset = "<Dataset><Id>PR</Id><Weapsys>Pr</Weapsys><TocFilepath>toc.xml</TocFilepath></Dataset>";
    let toc = r#"<toc><tocEntry title="PR"><tocEntry title="One" filename="wp/one.xml"/></tocEntry></toc>"#;
    let files = [("dataset.xml", dataset), ("toc.xml", toc), ("wp/one.xml", page_xml)];
    let mut rig = Rig::new(name);
    std::fs::create_dir_all(&rig.dir).unwrap();
    let file = rig.dir.join("pr.iads");
    std::fs::write(&file, crate::practice::package(&files).unwrap()).unwrap();
    let path = rig.app.add_manual(&file).unwrap();
    let ctx = rig.ctx.clone();
    rig.app.open_manual(&ctx, &path);
    rig.settle();
    rig.app.go(&ctx, Place::Page { manual: path, doc: "wp/one.xml".into() }, Jump::Top);
    rig.settle();
    rig.app.print_page();
    wait_for_pdf(&mut rig)
}

/// Waits for the PDF the rig's app is making, and reads it back.
fn wait_for_pdf(rig: &mut Rig) -> (crate::media::Pdf, Vec<u8>) {
    for _ in 0..600 {
        if rig.app.printed.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        rig.step(Vec::new());
    }
    let file = rig.app.printed.take().expect("no PDF was made");
    let bytes = std::fs::read(&file).unwrap();
    let _ = std::fs::remove_file(file);
    (crate::media::Pdf::open(bytes.clone()).unwrap(), bytes)
}

/// How many dark pixels stand in the narrow column where change bars are printed.
fn bar_pixels(pdf: &crate::media::Pdf) -> usize {
    let sheet = pdf.render(0, 1.0).unwrap();
    sheet.enumerate_pixels().filter(|(x, _, p)| (33..38).contains(x) && p[0] < 100 && p[3] > 200).count()
}

#[test]
fn a_printed_page_carries_change_bars_only_for_the_current_change() {
    let marked = r#"<descwp chngno="2" wpno="WP9"><title>One</title><para>Plain text here.</para>
<para inschlvl="2" comment="New value">This sentence was changed.</para><para>More plain text.</para></descwp>"#;
    let earlier = marked.replace("inschlvl=\"2\"", "inschlvl=\"1\"");
    let (with, _) = printed_sheet("bars-print", marked);
    let (without, _) = printed_sheet("bars-print-old", &earlier);
    let (a, b) = (bar_pixels(&with), bar_pixels(&without));
    assert!(a >= 8, "no bar was printed ({a} dark pixels in the margin)");
    assert_eq!(b, 0, "an earlier change got a bar");
}

#[test]
fn print_screen_makes_a_one_sheet_pdf_of_the_picture_of_the_window() {
    let mut rig = at_the_seal_page("print-screen");
    // The picture a real window would hand over: a grey field with a black block.
    let (w, h) = (320usize, 200usize);
    let pixels: Vec<egui::Color32> = (0..w * h)
        .map(|i| if (i % w) > 100 && (i % w) < 200 && (i / w) > 60 && (i / w) < 140 { egui::Color32::BLACK } else { egui::Color32::LIGHT_GRAY })
        .collect();
    *rig.app.screen_shot.lock().unwrap() = Some(std::sync::Arc::new(egui::ColorImage::new([w, h], pixels)));
    let (pdf, bytes) = wait_for_pdf(&mut rig);
    assert!(bytes.starts_with(b"%PDF-"));
    assert_eq!(pdf.pages.len(), 1);
    // Landscape, with the picture's black block on it.
    assert!(pdf.pages[0].0 > pdf.pages[0].1, "{:?}", pdf.pages[0]);
    let sheet = pdf.render(0, 1.0).unwrap();
    assert!(sheet.pixels().filter(|p| p[0] < 60 && p[3] > 200).count() > 2000, "the picture is not on the sheet");
}

#[test]
fn a_long_tables_header_rows_stay_at_the_top_while_it_scrolls() {
    let rows: String = (0..120)
        .map(|n| format!("<row><entry>part {n:03}</entry><entry>plain</entry></row>"))
        .collect();
    let wp = format!(
        r#"<gim wpno="W1"><wpidinfo><title>Long table</title></wpidinfo><para>Before the table.</para>
<table><tgroup cols="2"><thead><row><entry>STICKY ONE</entry><entry>STICKY TWO</entry></row></thead><tbody>{rows}</tbody></tgroup></table><para>After.</para></gim>"#
    );
    let dataset = "<Dataset><Id>LT</Id><Weapsys>Lt</Weapsys><TocFilepath>toc.xml</TocFilepath></Dataset>";
    let toc = r#"<toc><tocEntry title="LT"><tocEntry filename="wp/long.xml"/></tocEntry></toc>"#;
    let files = [("dataset.xml", dataset), ("toc.xml", toc), ("wp/long.xml", wp.as_str())];
    let mut rig = Rig::new("sticky-head");
    std::fs::create_dir_all(&rig.dir).unwrap();
    let file = rig.dir.join("lt.iads");
    std::fs::write(&file, crate::practice::package(&files).unwrap()).unwrap();
    let path = rig.app.add_manual(&file).unwrap();
    let ctx = rig.ctx.clone();
    rig.app.open_manual(&ctx, &path);
    rig.settle();
    rig.app.go(&ctx, Place::Page { manual: path, doc: "wp/long.xml".into() }, Jump::Top);
    rig.settle();
    assert!(!page(&rig).sticky_head(), "the header was repeated while it was still in view");
    // Scroll part of the way down the table.
    for _ in 0..3 {
        rig.press(egui::Key::PageDown);
    }
    rig.settle();
    assert!(page(&rig).sticky_head(), "the header rows were not kept at the top");
    assert!(rig.painted.contains("STICKY ONE"), "the header rows are not drawn:\n{}", rig.painted);
}

#[test]
fn the_lists_of_figures_and_tables_open_each_entry_where_it_is() {
    let mut rig = at_the_seal_page("lists");
    let manual = rig.app.current_manual().expect("a manual is open").1;
    let figures = super::dialogs::list_entries(&manual, false);
    assert!(!figures.is_empty(), "the practice manual has numbered figures");
    assert!(figures[0].0.starts_with("Figure"), "{}", figures[0].0);
    rig.click_a(Role::MenuItem, "View");
    rig.click("Lists of Figures and Tables");
    assert!(matches!(rig.app.dialog, Some(Dialog::Lists { tables: false })));
    let first = figures[0].0.clone();
    rig.click(&first);
    assert!(rig.app.dialog.is_none(), "the list stayed open");
    let (_, _, doc) = rig.app.current_doc().expect("on a page");
    assert_eq!(doc, figures[0].1);
}

#[test]
fn the_contents_panel_has_a_button_for_the_lists() {
    let mut rig = at_the_seal_page("lists-button");
    rig.click("Figures and tables");
    assert!(matches!(rig.app.dialog, Some(Dialog::Lists { .. })));
}

/// Every button on the window says what it does, so that its hover text (or press-and-hold) and its
/// name for a screen reader are never empty. Icon-only controls are the ones that could go without.
fn buttons_without_a_name(rig: &Rig) -> Vec<Pos2> {
    rig.seen.iter().filter(|n| n.0 == Role::Button && n.1.trim().is_empty()).map(|n| n.2).collect()
}

#[test]
fn every_button_of_the_desktop_window_has_a_name_and_so_a_tip() {
    let mut rig = at_the_seal_page("tips");
    for panel in [Panel::Toc, Panel::History, Panel::Notes, Panel::Search] {
        rig.app.panel = Some(panel);
        rig.settle();
        let bad = buttons_without_a_name(&rig);
        assert!(bad.is_empty(), "{panel:?} has unnamed buttons at {bad:?}:\n{}", rig.names());
    }
}

#[test]
fn every_button_of_the_touch_window_has_a_name_and_so_a_tip() {
    let mut rig = touch_seal_page("tips-touch");
    let bad = buttons_without_a_name(&rig);
    assert!(bad.is_empty(), "unnamed buttons at {bad:?}:\n{}", rig.names());
    rig.click("More");
    let bad = buttons_without_a_name(&rig);
    assert!(bad.is_empty(), "the sheet has unnamed buttons at {bad:?}:\n{}", rig.names());
}

#[test]
fn held_upright_the_touch_drawing_sits_above_the_text_and_the_notes_stay_at_the_side() {
    let mut rig = touch_seal_page("touch-upright");
    rig.size = vec2(800.0, 1280.0);
    rig.settle();
    open_the_drawing(&mut rig);
    let area = rig.app.touch.page_area;
    assert!(area.height() > area.width(), "{area:?}");
    let text = page(&rig).touch_text_area(area);
    assert_eq!((text.min.x, text.max.x), (area.min.x, area.max.x), "the text is not full width: {text:?}");
    assert!(text.min.y > area.center().y - 2.0 && text.min.y < area.center().y + 2.0, "{text:?} in {area:?}");
    // Turned sideways the two sit beside each other again.
    rig.size = vec2(1280.0, 800.0);
    rig.settle();
    let area = rig.app.touch.page_area;
    let text = page(&rig).touch_text_area(area);
    assert_eq!((text.min.y, text.max.y), (area.min.y, area.max.y), "{text:?} in {area:?}");
    assert!(text.min.x > area.center().x - 2.0, "{text:?}");
    // The notes come in from the right edge in both.
    rig.size = vec2(800.0, 1280.0);
    rig.settle();
    rig.click("Show the notes of this page (0 notes)");
    assert!(rig.app.touch.notes_open);
    let close = rig.find("Close the notes").expect("the notes drawer is not open");
    assert!(close.x > 400.0, "the drawer is not at the right: {close:?}");
}

#[test]
fn a_drawing_window_inside_the_app_wraps_the_drawing_and_stays_within_reach() {
    for size in [vec2(1280.0, 800.0), vec2(800.0, 1280.0)] {
        let mut rig = touch_seal_page("touch-popout");
        rig.size = size;
        rig.settle();
        let (path, manual) = rig.app.current_manual().unwrap();
        let entry = manual.pkg.find("wp/pump.svg").unwrap();
        let ctx = rig.ctx.clone();
        rig.app.apply(&ctx, Action::PopOut { manual: path, entry, title: "Figure 1. Hand Pump".into(), from: None });
        // The picture is read in the background.
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            rig.step(Vec::new());
        }
        assert_eq!(rig.app.popouts.len(), 1, "{size:?}");
        let id = rig.app.popouts[0].window_id();
        let window = rig.ctx.memory(|m| m.area_rect(id)).expect("the window was not sized to the drawing");
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        // All of it, and so every edge and corner, is on the screen with room to spare.
        assert!(screen.shrink(10.0).contains_rect(window), "{window:?} in {screen:?}");
        // The drawing is 600 x 360; the window is close around it, not a fixed size.
        let aspect = (window.width() - 28.0) / (window.height() - 88.0);
        assert!((aspect - 600.0 / 360.0).abs() < 0.12, "{window:?} is not the shape of the drawing ({aspect})");
        // The corner that resizes it can be grabbed with a finger.
        assert!(rig.ctx.global_style().interaction.resize_grab_radius_corner >= 20.0);
    }
}

#[test]
fn the_touch_notes_drawer_is_only_as_tall_as_its_notes_need() {
    let mut rig = touch_seal_page("touch-notes-size");
    let painter = rig.ctx.layer_painter(egui::LayerId::background());
    let empty = super::panels::touch_page_notes_height(&rig.app, &painter, 360.0);
    // The title, the Add note button and a line saying there are no notes: far less than the page.
    assert!(empty < 260.0, "{empty}");
    rig.click("Show the notes of this page (0 notes)");
    rig.click("Add note");
    rig.type_into(Role::MultilineTextInput, "Check the groove and the seal edge before it goes back in the pump");
    rig.click("Save");
    let painter = rig.ctx.layer_painter(egui::LayerId::background());
    let one = super::panels::touch_page_notes_height(&rig.app, &painter, 360.0);
    assert!(one > empty - 40.0 && one < 420.0, "{one} against {empty}");
    // The page keeps its whole width: no strip is set aside for the tab.
    let area = rig.app.touch.page_area;
    assert!(page(&rig).touch_text_area(area).max.x >= area.max.x - 1.0);
}
