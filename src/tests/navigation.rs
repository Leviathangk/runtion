use super::*;

#[test]
fn trash_removes_inactive_views_of_page_and_children() {
    let mut s = App::demo();
    s.navigate("trip-packing", true);
    s.open_in_new_tab("recipes");
    s.ask_trash("trip");
    s.trash(1.0);
    assert!(s.item("trip-packing").is_none());
    s.cycle_tab(false);
    assert_ne!(
        s.current.as_deref(),
        Some("trip-packing"),
        "Trashed descendant still opens in another tab"
    );
}

#[test]
fn undo_trash_restores_child_link() {
    let mut s = App::demo();
    s.navigate("home", true);
    assert!(s.block("reading").is_some());
    s.ask_trash("reading");
    s.trash(1.0);
    s.undo_trash();
    s.navigate("home", true);
    assert!(s.item("reading").is_some());
    assert!(
        s.block("reading").is_some(),
        "Sidebar restored child but the parent page lost its link"
    );
}

#[test]
fn search_for_a_visited_table_cell() {
    let mut s = App::demo();
    s.navigate("reading", true);
    s.palette = Some(Palette::new("Moseley"));
    assert!(
        s.palette_results().iter().any(|i| i.id == "reading"),
        "Text in the opened page's table did not match"
    );
}

#[test]
fn foreign_domains_are_not_internal_links() {
    let suffix = "7b46b6dc97484e448d16ba3196446aaa";
    assert!(notion_page_id(&format!("https://www.notion.so/{suffix}")).is_some());
    assert!(notion_page_id(&format!("https://example.test/notion.so/{suffix}")).is_none());
}

#[test]
fn cold_sidebar_rename_waits_for_the_right_document() {
    let mut rt = runtime();
    rt.update(|s, tx| {
        s.current = Some("recipes".into());
        s.load = Load::Loading;
        s.seq = 10;
        s.start_title_edit(tx);
        assert!(s.title_edit.is_none());
        s.deliver(
            Done::Opened {
                seq: 9,
                doc: demo::doc("reading").unwrap(),
            },
            1.0,
            tx,
        );
        assert!(s.title_edit.is_none());
        s.deliver(
            Done::Opened {
                seq: 10,
                doc: demo::doc("recipes").unwrap(),
            },
            1.2,
            tx,
        );
    });
    settle(&mut rt);
    assert_eq!(
        rt.state.title_edit.as_ref().map(|e| e.text.as_str()),
        Some("Recipes")
    );
}

#[test]
fn cold_row_creation_waits_for_the_title_property() {
    let mut rt = runtime();
    rt.update(|s, tx| {
        s.current = Some("books".into());
        s.docs.remove("books");
        s.load = Load::Loading;
        s.seq = 10;
        s.new_page(tx);
        assert_eq!(s.current.as_deref(), Some("books"));
        s.deliver(
            Done::Opened {
                seq: 10,
                doc: demo::doc("books").unwrap(),
            },
            1.,
            tx,
        );
    });
    settle(&mut rt);
    assert_eq!(rt.state.current_doc().unwrap().title_prop, "Title");
    assert_eq!(
        rt.state.current_doc().unwrap().row_source.as_deref(),
        Some("books-source")
    );
}

#[test]
fn an_empty_sync_cannot_send_the_previous_draft_to_a_new_page() {
    let mut s = App::demo();
    s.draft = TextEdit::new("This belongs to Home");
    s.apply(
        Done::Synced {
            items: vec![],
            name: None,
            me: None,
        },
        1.,
    );
    assert!(s.current.is_none());
    assert!(s.has_draft("home"));
    s.apply(
        Done::Synced {
            items: demo::items(),
            name: None,
            me: None,
        },
        2.,
    );
    s.navigate("home", true);
    assert_eq!(s.draft.text, "This belongs to Home");
}

#[test]
fn a_late_view_error_does_not_cancel_rename_on_another_page() {
    let mut rt = runtime();
    rt.update(|s, tx| {
        s.current = Some("recipes".into());
        s.load = Load::Loading;
        s.seq = 11;
        s.start_title_edit(tx);
        s.deliver(
            Done::ViewRows {
                db: "roadmap".into(),
                view: "v-all".into(),
                rows: Err("Failed".into()),
            },
            1.,
            tx,
        );
        s.deliver(
            Done::Opened {
                seq: 11,
                doc: demo::doc("recipes").unwrap(),
            },
            1.2,
            tx,
        );
    });
    assert_eq!(
        rt.state.title_edit.as_ref().map(|e| e.text.as_str()),
        Some("Recipes")
    );
}

#[test]
fn unrelated_write_during_first_load_does_not_lose_the_deferred_action() {
    let mut rt = runtime();
    rt.update(|s, tx| {
        s.current = Some("recipes".into());
        s.load = Load::Loading;
        s.seq = 12;
        s.start_title_edit(tx);
        s.deliver(
            Done::Stale(Box::new(Done::Opened {
                seq: 12,
                doc: demo::doc("recipes").unwrap(),
            })),
            1.0,
            tx,
        );
    });
    assert_eq!(
        rt.state.title_edit.as_ref().map(|e| e.text.as_str()),
        Some("Recipes")
    );
}

#[test]
fn an_unrelated_editor_cannot_strand_a_first_row_peek() {
    let mut s = App::demo();
    s.navigate("roadmap", true);
    s.peek = Some("r4".into());
    s.title_edit = Some(TextEdit::new("In progress"));
    s.apply(
        Done::Opened {
            seq: 0,
            doc: demo::doc("r4").unwrap(),
        },
        1.,
    );
    assert!(s.docs.contains_key("r4"));
    assert_eq!(s.title_edit.unwrap().text, "In progress");
}
