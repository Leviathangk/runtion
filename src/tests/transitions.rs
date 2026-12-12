use super::*;

fn home_edit(rt: &mut Runtime<App>) {
    tap(rt, "b-h-t3/text");
    press(rt, Key::End, false);
    type_text(rt, " today");
    assert!(
        rt.state
            .editing
            .as_ref()
            .unwrap()
            .edit
            .text
            .ends_with(" today")
    );
}

#[test]
fn back_saves_text() {
    let mut rt = runtime();
    tap(&mut rt, "nav-reading");
    tap(&mut rt, "nav-home");
    home_edit(&mut rt);
    press(&mut rt, Key::Command('['), true);
    assert_eq!(rt.state.current.as_deref(), Some("reading"));
    assert!(
        home_text(&rt, "h-t3").to_plain().ends_with(" today"),
        "Back silently discarded text"
    );
}

#[test]
fn forward_saves_text() {
    let mut rt = runtime();
    tap(&mut rt, "nav-reading");
    tap(&mut rt, "back");
    home_edit(&mut rt);
    press(&mut rt, Key::Command(']'), true);
    assert_eq!(rt.state.current.as_deref(), Some("reading"));
    assert!(
        home_text(&rt, "h-t3").to_plain().ends_with(" today"),
        "Forward silently discarded text"
    );
}

#[test]
fn close_tab_saves_text() {
    let mut rt = runtime();
    tap(&mut rt, "nav-reading");
    rt.update(|s, _| s.open_in_new_tab("home"));
    settle(&mut rt);
    home_edit(&mut rt);
    press(&mut rt, Key::Command('w'), true);
    assert_eq!(rt.state.tabs.list.len(), 1);
    assert!(
        home_text(&rt, "h-t3").to_plain().ends_with(" today"),
        "Closing tab discarded the edit"
    );
}

#[test]
fn new_page_does_not_replace_pending_title() {
    let mut rt = runtime();
    tap(&mut rt, "doc-title");
    press(&mut rt, Key::Command('a'), true);
    type_text(&mut rt, "Renamed");
    assert_eq!(rt.state.title_edit.as_ref().unwrap().text, "Renamed");
    press(&mut rt, Key::Command('n'), true);
    assert_ne!(rt.state.current.as_deref(), Some("home"));
    assert_eq!(rt.state.docs["home"].title, "Renamed");
}

#[test]
fn close_new_tab_keeps_typed_title() {
    let mut rt = runtime();
    tap(&mut rt, "new-tab");
    let page = rt.state.current.clone().unwrap();
    type_text(&mut rt, "New plan");
    assert_eq!(rt.state.title_edit.as_ref().unwrap().text, "New plan");
    press(&mut rt, Key::Command('w'), true);
    assert_eq!(
        rt.state.item(&page).map(|p| p.title.as_str()),
        Some("New plan")
    );
}

#[test]
fn closing_new_tab_keeps_a_row_with_a_property_edit() {
    let mut rt = tall();
    tap(&mut rt, "nav-roadmap");
    tap(&mut rt, "new-tab");
    let p = rt.state.current.clone().unwrap();
    press(&mut rt, Key::Enter, false);
    tap(&mut rt, "toggle-Shipped");
    assert_eq!(roadmap_cell(&rt, &p, 4).check, Some(true));
    press(&mut rt, Key::Command('w'), true);
    assert!(
        rt.state.item(&p).is_some(),
        "Edited row was thrown away as untouched"
    );
}

#[test]
fn closing_blank_new_row_does_not_leave_ghost_row() {
    let mut rt = tall();
    tap(&mut rt, "nav-roadmap");
    tap(&mut rt, "new-tab");
    let p = rt.state.current.clone().unwrap();
    press(&mut rt, Key::Command('w'), true);
    assert!(rt.state.item(&p).is_none());
    let Body::Database { rows, .. } = &rt.state.docs["roadmap"].body else {
        unreachable!()
    };
    assert!(
        !rows.iter().any(|r| r.id == p),
        "Deleted new row is still listed in the database"
    );
}

#[test]
fn new_page_starts_with_clean_undo_history() {
    let mut rt = runtime();
    let original = home_text(&rt, "h-t3").to_plain();
    rt.update(|s, _| s.delete_block("h-t3"));
    settle(&mut rt);
    press(&mut rt, Key::Command('n'), true);
    press(&mut rt, Key::Enter, false);
    assert_ne!(rt.state.current.as_deref(), Some("home"));
    rt.state.undo();
    assert!(
        !export::page(rt.state.current_doc().unwrap()).contains(&original),
        "Undo brought an old page's content into the new page"
    );
}

#[test]
fn keyboard_undo_does_not_cross_into_new_page() {
    let mut rt = runtime();
    let original = home_text(&rt, "h-t3").to_plain();
    rt.update(|s, _| s.delete_block("h-t3"));
    settle(&mut rt);
    press(&mut rt, Key::Command('n'), true);
    type_text(&mut rt, "New note");
    press(&mut rt, Key::Enter, false);
    let id = rt.state.current.clone().unwrap();
    assert_ne!(id, "home");
    rt.update(|_, tx| tx.blur());
    settle(&mut rt);
    undo_key(&mut rt, false);
    assert!(
        !export::page(&rt.state.docs[&id]).contains(&original),
        "Undo restored a block from another page"
    );
}

#[test]
fn original_text_survives_escape_and_explicit_sidebar_navigation() {
    let mut rt = runtime();
    home_edit(&mut rt);
    press(&mut rt, Key::Escape, false);
    tap(&mut rt, "nav-reading");
    tap(&mut rt, "nav-home");
    assert!(home_text(&rt, "h-t3").to_plain().ends_with(" today"));
}

#[test]
fn closing_an_untouched_row_can_be_undone() {
    let mut rt = tall();
    tap(&mut rt, "nav-roadmap");
    tap(&mut rt, "new-tab");
    let row = rt.state.current.clone().unwrap();
    press(&mut rt, Key::Command('w'), true);
    assert!(rt.state.item(&row).is_none());
    rt.state.undo_trash();
    assert_eq!(rt.state.current.as_ref(), Some(&row));
    assert!(rt.state.item(&row).is_some());
    assert_eq!(roadmap_cell(&rt, &row, 4).check, Some(false));
}

#[test]
fn a_new_tab_with_a_child_is_never_automatically_trashed() {
    let mut rt = runtime();
    tap(&mut rt, "new-tab");
    let page = rt.state.current.clone().unwrap();
    rt.state.items.push(Item {
        id: "created-elsewhere".into(),
        kind: Kind::Page,
        parent: Parent::Page(page.clone()),
        title: "Child".into(),
        url: String::new(),
        icon: notion::Icon::None,
    });
    press(&mut rt, Key::Command('w'), true);
    assert!(rt.state.item(&page).is_some());
}

#[test]
fn history_rejects_replay_even_when_a_transition_did_not_clear_it() {
    let mut s = App::demo();
    let second = s.create_page(Parent::Page("home".into()));
    s.delete_block("h-t3");
    s.current = Some(second);
    s.undo();
    assert!(s.current_blocks_mut().unwrap().is_empty());
}

#[test]
fn assigning_a_page_id_does_not_invalidate_its_own_undo() {
    let mut s = App::demo();
    let temp = s.create_page(Parent::Page("home".into()));
    s.navigate(&temp, true);
    let mut item = s.item(&temp).unwrap().clone();
    item.id = "confirmed".into();
    s.paste_into_draft(&rune::ClipboardContent::new("One\nTwo"));
    s.apply(Done::Created { temp, item }, 1.);
    s.undo();
    assert!(s.current_blocks_mut().unwrap().is_empty());
}
