use super::*;
use crate::notion::Text;
#[test]
fn failed_peek_has_a_retryable_error() {
    let mut s = App::demo();
    s.navigate("roadmap", true);
    s.seq = 5;
    s.open_peek("r3");
    s.docs.remove("r3");
    s.load = Load::Idle;
    s.apply(
        Done::OpenFailed {
            seq: 0,
            error: "Row not found".into(),
        },
        1.0,
    );
    assert!(
        s.notice.is_some() || s.peek.is_none() || matches!(s.load, Load::Failed(_)),
        "Peek will show a spinner indefinitely"
    );
}

#[test]
fn cached_doc_after_toggle_error_can_stop_loading() {
    let mut rt = tall();
    super::structure::fold(&mut rt.state);
    rt.invalidate();
    settle(&mut rt);
    tap(&mut rt, "b-h-tg/toggle");
    rt.update(|s, tx| {
        s.apply(
            Done::Children {
                page: "home".into(),
                block: "h-tg".into(),
                children: Err("Offline".into()),
            },
            tx.clock(),
        )
    });
    settle(&mut rt);
    assert!(!rt.state.loading_toggles.contains("h-tg"));
    assert!(
        rt.find("children-loading").is_none(),
        "Still loading after failure"
    );
}

#[test]
fn page_markdown_keeps_checkbox() {
    let mut doc = demo::doc("r4").unwrap();
    let Body::Page { props, .. } = &mut doc.body else {
        unreachable!()
    };
    *props = vec![(
        "Shipped".into(),
        notion::prop_cell(&serde_json::json!({"type":"checkbox","checkbox":true})),
    )];
    assert!(
        export::page(&doc).contains("Shipped"),
        "The checked property vanished"
    );
}

#[test]
fn page_markdown_keeps_link_to_another_page() {
    let d = demo::doc("trip").unwrap();
    let exported = export::page(&d);
    assert!(exported.contains("trip-packing") || exported.contains("Packing"));
}

#[test]
fn refresh_does_not_discard_previously_loaded_toggle_contents() {
    let mut s = App::demo();
    super::structure::fold(&mut s);
    let incomplete = s.docs["home"].clone();
    let children = vec![Block::new(
        "inside",
        BlockKind::Paragraph(Text::plain("saved text")),
    )];
    s.apply(
        Done::Children {
            page: "home".into(),
            block: "h-tg".into(),
            children: Ok(children),
        },
        1.0,
    );
    assert!(export::page(s.current_doc().unwrap()).contains("saved text"));
    s.apply(
        Done::Opened {
            seq: 0,
            doc: incomplete,
        },
        2.0,
    );
    assert!(
        export::page(s.current_doc().unwrap()).contains("saved text"),
        "New base document discarded fetched children"
    );
}

#[test]
fn copy_current_view_respects_local_filters_and_hidden_columns() {
    let mut s = App::demo();
    s.navigate("roadmap", true);
    s.select_view("v-list");
    s.db.filter = "Offline".into();
    let (md, _) = export::current(&s, s.current_doc().unwrap());
    assert!(md.contains("Offline cache"));
    assert!(!md.contains("In progress"));
    assert!(!md.contains("Inline editing"));
}

#[test]
fn page_copy_declares_when_unloaded_sections_are_missing() {
    let mut s = App::demo();
    super::structure::fold(&mut s);
    let (_, status) = export::current(&s, s.current_doc().unwrap());
    assert!(status.contains("only"));
}

#[test]
fn oversized_paste_and_oversized_file_leave_no_placeholders() {
    let mut s = App::demo();
    let original = s.current_blocks_mut().unwrap().len();
    s.paste_image(None, vec![0; 20 * 1024 * 1024 + 1]);
    assert_eq!(s.current_blocks_mut().unwrap().len(), original);
    let path = std::env::temp_dir().join(format!("produktive-large-{}.bin", std::process::id()));
    std::fs::File::create(&path)
        .unwrap()
        .set_len(20 * 1024 * 1024 + 1)
        .unwrap();
    s.upload_files(std::slice::from_ref(&path), None, 0.0);
    let start = std::time::Instant::now();
    while !s.reading_files.is_empty() && start.elapsed().as_secs() < 5 {
        s.finish_file_reads(0.0);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    std::fs::remove_file(path).unwrap();
    assert!(s.reading_files.is_empty());
    assert_eq!(s.current_blocks_mut().unwrap().len(), original);
    assert!(
        s.notice
            .as_ref()
            .unwrap()
            .front()
            .unwrap()
            .options
            .text
            .contains("20 MB")
    );
}

fn copy_page(rt: &mut Runtime<App>) -> String {
    rt.update(App::copy_markdown);
    rt.take_copy_request()
        .expect("a clipboard write")
        .content()
        .text()
        .to_owned()
}

#[test]
fn copying_a_title_or_code_keeps_the_editor_and_includes_pending_text() {
    let mut rt = tall();
    tap(&mut rt, "doc-title");
    type_text(&mut rt, " updated");
    let title = rt.state.title_edit.as_ref().unwrap().text.clone();
    assert!(copy_page(&mut rt).contains(&title));
    assert!(rt.state.title_edit.is_some());
    assert_eq!(rt.state.docs["home"].title, "Home");
    let mut code = open_journal();
    tap(&mut code, "code-j10-code");
    type_text(&mut code, "unsaved");
    assert!(copy_page(&mut code).contains("unsaved"));
    assert!(code.state.code_edit.is_some());
}

#[test]
fn copying_a_cell_keeps_the_highlight_and_selection_in_place() {
    let mut rt = tall();
    tap(&mut rt, "nav-reading");
    tap(&mut rt, "cell-rl-r1-1");
    type_text(&mut rt, " to review");
    let before = rt.state.cell_edit.as_ref().unwrap().edit.focus;
    assert!(copy_page(&mut rt).contains("to review"));
    assert_eq!(rt.state.cell_edit.as_ref().unwrap().edit.focus, before);
}

#[test]
fn a_draft_between_blocks_is_copied_at_its_caret_location() {
    let mut s = App::demo();
    s.draft = TextEdit::new("In between");
    s.draft_after = Some("h-t2".into());
    let (md, _) = export::current(&s, s.current_doc().unwrap());
    assert!(md.find("In between").unwrap() < md.find("Linux build").unwrap());
}

#[test]
fn copying_while_an_image_is_uploading_does_not_export_local_addresses() {
    let mut s = App::demo();
    s.paste_image(None, vec![]);
    let (md, status) = export::current(&s, s.current_doc().unwrap());
    assert!(!md.contains("local:"));
    assert!(status.contains("only"));
}
