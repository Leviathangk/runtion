use super::*;
use crate::notion::Text;
#[test]
fn navigating_keeps_unsubmitted_last_line() {
    let mut rt = runtime();
    tap(&mut rt, "nav-recipes");
    tap(&mut rt, "draft");
    type_text(&mut rt, "Family recipe");
    assert_eq!(rt.state.draft.text, "Family recipe");
    tap(&mut rt, "nav-home");
    tap(&mut rt, "nav-recipes");
    assert!(
        rt.state.draft.text == "Family recipe"
            || export::page(rt.state.current_doc().unwrap()).contains("Family recipe"),
        "Draft was neither saved nor restored"
    );
}

#[test]
fn new_draft_keeps_text_when_navigating_to_a_new_tab() {
    let mut rt = runtime();
    tap(&mut rt, "nav-recipes");
    tap(&mut rt, "draft");
    type_text(&mut rt, "Working draft");
    press(&mut rt, Key::Command('t'), true);
    press(&mut rt, Key::Command('w'), true);
    assert!(
        rt.state.draft.text.contains("Working draft")
            || export::page(rt.state.current_doc().unwrap()).contains("Working draft")
    );
}

#[test]
fn close_flushes_code() {
    let mut rt = open_journal();
    tap(&mut rt, "code-j10-code");
    type_text(&mut rt, "SENTINEL");
    assert!(
        rt.state
            .code_edit
            .as_ref()
            .unwrap()
            .edit
            .text
            .contains("SENTINEL")
    );
    rt.update(on_close);
    assert!(
        export::page(rt.state.current_doc().unwrap()).contains("SENTINEL"),
        "Close skipped code editor"
    );
}

#[test]
fn close_flushes_table() {
    let mut rt = tall();
    tap(&mut rt, "nav-reading");
    tap(&mut rt, "cell-rl-r1-1");
    type_text(&mut rt, "SENTINEL");
    assert!(
        rt.state
            .cell_edit
            .as_ref()
            .unwrap()
            .edit
            .text
            .contains("SENTINEL")
    );
    rt.update(on_close);
    assert!(
        cell_of(&rt, 1, 1).contains("SENTINEL"),
        "Close skipped table cell"
    );
}

#[test]
fn stale_open_does_not_overwrite_newer_page() {
    let mut s = App::demo();
    let mut old = s.docs["home"].clone();
    old.title = "Old".into();
    let mut new = old.clone();
    new.title = "Current".into();
    s.seq = 2;
    s.apply(Done::Opened { seq: 2, doc: new }, 1.0);
    s.apply(Done::Opened { seq: 1, doc: old }, 2.0);
    assert_eq!(s.docs["home"].title, "Current");
}

#[test]
fn matching_draft_is_preserved_in_active_code_editor_during_refresh() {
    let mut s = App::demo();
    s.code_focus("h-code", true);
    s.code_edit.as_mut().unwrap().edit.insert("Someday");
    let mut newer = s.docs["home"].clone();
    newer.blocks_mut().unwrap().retain(|b| b.id != "h-code");
    s.apply(Done::Opened { seq: 0, doc: newer }, 1.0);
    s.commit_code();
    assert!(
        export::page(&s.docs["home"]).contains("Someday"),
        "Refresh removed the block while its editor held text"
    );
}

#[test]
fn placement_preserves_code_typed_in_flight() {
    let mut s = App::demo();
    let new = NewBlock::of_kind("code", Text::default());
    let temp = s.insert_after("h-t2", new.clone()).unwrap();
    s.code_focus(&temp, true);
    s.code_edit.as_mut().unwrap().edit.insert("print(1)");
    s.apply(
        Done::Placed {
            page: "home".into(),
            temp,
            block: new.local("server-code"),
        },
        1.0,
    );
    s.commit_code();
    assert!(
        matches!(&s.block("server-code").unwrap().kind,BlockKind::Code{code,..} if code=="print(1)")
    );
}

#[test]
fn placement_keeps_new_table_cell() {
    let mut s = App::demo();
    s.navigate("reading", true);
    let temp = s.add_table_row("rl-table").unwrap();
    s.cell_focus(&temp, 0, true);
    s.cell_edit.as_mut().unwrap().edit.insert("new cell");
    let mut block = s.block(&temp).unwrap().clone();
    block.id = "server-row".into();
    s.apply(
        Done::Placed {
            page: "reading".into(),
            temp,
            block,
        },
        1.0,
    );
    s.commit_cell();
    assert!(
        matches!(&s.block("server-row").unwrap().kind,BlockKind::TableRow(v) if v[0].to_plain()=="new cell")
    );
}

#[test]
fn late_placement_does_not_replace_already_committed_code() {
    let mut s = App::demo();
    let new = NewBlock::of_kind("code", Text::default());
    let temp = s.insert_after("h-t2", new.clone()).unwrap();
    s.code_focus(&temp, true);
    s.code_edit.as_mut().unwrap().edit.insert("early code");
    s.commit_code();
    s.apply(
        Done::Placed {
            page: "home".into(),
            temp,
            block: new.local("server-code"),
        },
        1.0,
    );
    assert!(
        matches!(&s.block("server-code").unwrap().kind,BlockKind::Code{code,..} if code=="early code")
    );
}

#[test]
fn new_page_receipt_updates_inactive_tab() {
    let mut rt = runtime();
    tap(&mut rt, "new-tab");
    let p = rt.state.current.clone().unwrap();
    let t = rt.state.tabs.active_id().to_owned();
    type_text(&mut rt, "Work plan");
    press(&mut rt, Key::Enter, false);
    rt.update(|s, _| s.select_tab("t0"));
    let mut saved = rt.state.item(&p).unwrap().clone();
    saved.id = "server-id".to_owned();
    rt.state.apply(
        Done::Created {
            temp: p,
            item: saved,
        },
        1.0,
    );
    rt.state.select_tab(&t);
    assert_eq!(rt.state.current.as_deref(), Some("server-id"));
}

#[test]
fn new_page_receipt_updates_restorable_tabs() {
    let mut rt = runtime();
    tap(&mut rt, "new-tab");
    let temp = rt.state.current.clone().unwrap();
    let mut item = rt.state.item(&temp).unwrap().clone();
    item.id = "server-id".into();
    rt.state.apply(Done::Created { temp, item }, 1.0);
    assert!(rt.state.restore_tabs());
    assert_eq!(rt.state.current.as_deref(), Some("server-id"));
}

#[test]
fn new_row_receipt_keeps_peek_attached() {
    let mut rt = runtime();
    tap(&mut rt, "nav-roadmap");
    rt.update(|s, tx| s.add_row_in_lane("Status", Some("Done".into()), tx));
    let temp = rt.state.peek.clone().unwrap();
    let mut item = rt.state.item(&temp).unwrap().clone();
    item.id = "server-row".into();
    rt.state.apply(Done::Created { temp, item }, 1.0);
    assert_eq!(rt.state.peek.as_deref(), Some("server-row"));
}

#[test]
fn closing_new_tab_after_receipt_still_discards_empty_page() {
    let mut rt = runtime();
    tap(&mut rt, "new-tab");
    let temp = rt.state.current.clone().unwrap();
    let mut item = rt.state.item(&temp).unwrap().clone();
    item.id = "server-id".to_owned();
    rt.state.apply(Done::Created { temp, item }, 0.0);
    press(&mut rt, Key::Command('w'), true);
    assert!(
        rt.state.item("server-id").is_none(),
        "Blank fresh page no longer discarded once it has a permanent id"
    );
}

#[test]
fn created_page_keeps_favorite_and_lock() {
    // Apply a receipt after the user has locked and favorited a new page.
    let mut rt = runtime();
    press(&mut rt, Key::Command('n'), true);
    let temp = rt.state.current.clone().unwrap();
    press(&mut rt, Key::Enter, false);
    rt.state.toggle_favorite(&temp);
    rt.state.restyle(|l| l.locked = true);
    let mut item = rt.state.item(&temp).unwrap().clone();
    item.id = "server".into();
    rt.state.apply(Done::Created { temp, item }, 1.0);
    assert!(
        rt.state.is_favorite("server") && rt.state.locked(),
        "Favorite and lock stayed on the placeholder ID"
    );
}

#[test]
fn newly_created_page_accepts_refresh_timestamp() {
    let mut rt = runtime();
    press(&mut rt, Key::Command('n'), true);
    let temp = rt.state.current.clone().unwrap();
    let mut item = rt.state.item(&temp).unwrap().clone();
    item.id = "server".into();
    rt.state.apply(Done::Created { temp, item }, 1.0);
    assert!(
        !rt.state.docs["server"].edited.is_empty() || rt.state.load == Load::Loading,
        "This new page is excluded from all timed refreshes"
    );
}

#[test]
fn assigned_image_url_is_exportable() {
    let mut s = App::demo();
    s.paste_image(None, vec![]);
    let temp = s.current_blocks_mut().unwrap().last().unwrap().id.clone();
    let block = Block::new(
        "remote",
        BlockKind::Image {
            url: "https://cdn.example.test/1.png".into(),
            caption: String::new(),
        },
    );
    s.apply(
        Done::Placed {
            page: "home".into(),
            temp,
            block,
        },
        1.0,
    );
    assert!(
        export::page(s.current_doc().unwrap()).contains("https://cdn.example.test/1.png"),
        "Copy as Markdown emitted only a local preview URL"
    );
}

#[test]
fn active_text_editor_is_protected_from_refresh() {
    let mut s = App::demo();
    s.open_editor("h-t3", editing::Caret::End);
    let mut new = s.docs["home"].clone();
    new.title = "Changed elsewhere".into();
    s.apply(Done::Opened { seq: 0, doc: new }, 1.0);
    assert_eq!(s.docs["home"].title, "Home");
}

#[test]
fn a_checked_item_remains_checked_when_a_move_is_acknowledged() {
    let mut s = App::demo();
    s.move_block("h-t1", "h-b1", true, 1.0);
    let b = s
        .current_blocks_mut()
        .unwrap()
        .iter()
        .find(|b| b.id.starts_with("local-"))
        .unwrap();
    assert!(matches!(b.kind, BlockKind::Todo { checked: true, .. }));
    let temp = b.id.clone();
    let mut block = b.clone();
    block.id = "remote".into();
    s.apply(
        Done::Placed {
            page: "home".into(),
            temp,
            block,
        },
        2.0,
    );
    assert!(matches!(
        &s.block("remote").unwrap().kind,
        BlockKind::Todo { checked: true, .. }
    ));
}

#[test]
fn typing_continues_when_the_editor_receives_a_remote_id() {
    let mut rt = tall();
    tap(&mut rt, "b-h-t3/text");
    press(&mut rt, Key::End, false);
    press(&mut rt, Key::Enter, false);
    type_text(&mut rt, "before");
    let temp = editing(&rt).unwrap().to_owned();
    let mut block = home_block(&rt, &temp).clone();
    block.id = "permanent".to_owned();
    rt.update(|s, tx| {
        s.deliver(
            Done::Placed {
                page: "home".into(),
                temp: temp.clone(),
                block: block.clone(),
            },
            tx.clock(),
            tx,
        )
    });
    settle(&mut rt);
    type_text(&mut rt, " after");
    press(&mut rt, Key::Escape, false);
    assert_eq!(home_text(&rt, "permanent").to_plain(), "before after");
}

#[test]
fn leaving_a_background_tab_does_not_discard_its_draft() {
    let mut rt = runtime();
    press(&mut rt, Key::Command('t'), true);
    let id = rt.state.current.clone().unwrap();
    let tab = rt.state.tabs.active_id().to_owned();
    press(&mut rt, Key::Enter, false);
    tap(&mut rt, "draft");
    type_text(&mut rt, "draft in my second tab");
    rt.update(|s, _| s.select_tab("t0"));
    rt.state.close_tab(&tab, 2.0);
    assert!(rt.state.item(&id).is_some());
    rt.state.navigate(&id, true);
    assert_eq!(rt.state.draft.text, "draft in my second tab");
}

#[test]
fn undo_trash_after_receiving_a_row_id_restores_the_server_row() {
    let mut s = App::demo();
    s.navigate("roadmap", true);
    let temp = s.create_page(Parent::Database("roadmap".into()));
    let mut item = s.item(&temp).unwrap().clone();
    item.id = "confirmed-row".into();
    s.ask_trash(&temp);
    s.trash(1.);
    s.apply(
        Done::Created {
            temp: temp.clone(),
            item,
        },
        2.,
    );
    s.undo_trash();
    assert_eq!(s.current.as_deref(), Some("confirmed-row"));
    let Body::Database { rows, .. } = &s.docs["roadmap"].body else {
        unreachable!()
    };
    assert!(rows.iter().any(|r| r.id == "confirmed-row"));
    assert!(!rows.iter().any(|r| r.id == temp));
}

#[test]
fn a_late_open_error_cannot_appear_on_a_new_unsynced_page() {
    let mut s = App::demo();
    s.seq = 1;
    let id = s.create_page(Parent::Page("home".into()));
    s.navigate(&id, true);
    s.apply(
        Done::OpenFailed {
            seq: 1,
            error: "Home failed".into(),
        },
        1.,
    );
    assert_eq!(s.load, Load::Idle);
    assert!(!s.offline);
}

#[test]
fn a_temporary_draft_reaches_disk_only_after_id_assignment() {
    let key = "draft-identity";
    let mut s = App::demo();
    let temp = s.create_page(Parent::Page("home".into()));
    s.navigate(&temp, true);
    s.worker = Some(Worker::with_cache(
        "http://127.0.0.1:0",
        key,
        std::sync::Arc::new(|| {}),
    ));
    s.draft = TextEdit::new("Follow up");
    s.comment_draft = TextEdit::new("Worth discussing");
    s.flush_document_inputs();
    s.flush_cache();
    let mut next = App::demo();
    next.drafts = cache::load_drafts(key).unwrap_or_default();
    assert!(!next.has_draft(&temp));
    let mut item = s.item(&temp).unwrap().clone();
    item.id = "confirmed".into();
    s.apply(Done::Created { temp, item }, 1.);
    s.flush_cache();
    next.drafts = cache::load_drafts(key).unwrap();
    next.current = Some("confirmed".into());
    next.restore_drafts("confirmed");
    assert_eq!(next.draft.text, "Follow up");
    assert_eq!(next.comment_draft.text, "Worth discussing");
}
