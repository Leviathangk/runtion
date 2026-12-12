use super::*;

pub(super) fn fold(s: &mut App) {
    let b = notion::find_block_mut(s.current_blocks_mut().unwrap(), "h-tg").unwrap();
    assert_eq!(b.children.len(), 1);
    b.children.clear();
    b.unloaded = true; // What Client::children returns for a collapsed toggle.
}

#[test]
fn unopened_toggle_must_not_lose_children_on_turn_into() {
    let mut s = App::demo();
    fold(&mut s);
    s.turn_into("h-tg", "paragraph", 0.0);
    assert!(
        s.block("h-tg").is_some_and(|b| b.unloaded),
        "A parent was replaced by a leaf"
    );
}

#[test]
fn unopened_toggle_must_not_lose_children_on_move() {
    let mut s = App::demo();
    fold(&mut s);
    s.move_block("h-tg", "h-t2", true, 0.0);
    assert!(
        s.block("h-tg").is_some_and(|b| b.unloaded),
        "Move replaced a parent with a leaf"
    );
}

#[test]
fn undo_delete_of_unopened_toggle_keeps_subtree() {
    let mut s = App::demo();
    fold(&mut s);
    s.delete_block("h-tg");
    s.undo();
    assert!(
        s.current_blocks_mut()
            .unwrap()
            .iter()
            .any(|b| matches!(b.kind, BlockKind::Toggle(_))
                && (b.unloaded || !b.children.is_empty())),
        "Undo built an empty toggle"
    );
}

#[test]
fn multiline_paste_preserves_nested_items() {
    let mut rt = tall();
    select_all_of(&mut rt, "h-b2");
    assert_eq!(home_block(&rt, "h-b2").children.len(), 1);
    rt.paste("Replacement\nAnother line");
    settle(&mut rt);
    assert!(
        home_order(&rt).iter().any(|id| id == "h-b2a"),
        "Replacing the parent's text removed its child"
    );
}

#[test]
fn multiline_paste_merges_with_nonempty_new_line() {
    let mut rt = runtime();
    tap(&mut rt, "nav-recipes");
    tap(&mut rt, "draft");
    type_text(&mut rt, "Keep this ");
    rt.paste("first\nsecond");
    settle(&mut rt);
    let md = export::page(rt.state.current_doc().unwrap());
    assert!(
        md.contains("Keep this") || rt.state.draft.text.contains("Keep this"),
        "Only the paste survived: {md}"
    );
}

#[test]
fn pasting_before_a_divider_preserves_suffix() {
    let mut rt = runtime();
    tap(&mut rt, "b-h-t3/text");
    press(&mut rt, Key::Home, false);
    for _ in 0..5 {
        press(&mut rt, Key::Right, false);
    }
    let original = "to the thread about the Linux build";
    rt.paste("sent\n---");
    settle(&mut rt);
    assert!(
        export::page(&rt.state.docs["home"]).contains(original),
        "A structural last pasted block consumed the suffix"
    );
}

#[test]
fn loaded_subtree_is_protected_on_turn_into() {
    let mut s = App::demo();
    s.turn_into("h-tg", "paragraph", 0.0);
    assert_eq!(s.block("h-tg").unwrap().children.len(), 1);
}

#[test]
fn duplicate_parent_includes_children() {
    let mut rt = tall();
    hover(&mut rt, "b-h-b2");
    tap(&mut rt, "handle");
    tap(&mut rt, "handle-menu-h-b2-item-block-duplicate");
    let all = home_blocks(&rt);
    let i = all.iter().position(|b| b.id == "h-b2").unwrap();
    assert_eq!(all[i + 1].kind, all[i].kind);
    assert_eq!(all[i + 1].children.len(), all[i].children.len());
}

#[test]
fn editor_keeps_highlight_when_table_cell_is_only_focused() {
    let mut rt = tall();
    tap(&mut rt, "nav-reading");
    let b = notion::find_block_mut(rt.state.current_blocks_mut().unwrap(), "rl-r1").unwrap();
    let BlockKind::TableRow(v) = &mut b.kind else {
        unreachable!()
    };
    v[1].0[0].background = Some(notion::Tint::Yellow);
    let before = v[1].clone();
    rt.invalidate();
    settle(&mut rt);
    assert!(
        rt.find("cell-rl-r1-1").is_none(),
        "Highlighted cells should appear read-only to clicks"
    );
    tap(&mut rt, "cell-rl-r1-0");
    press(&mut rt, Key::Tab, false);
    press(&mut rt, Key::Tab, false);
    let BlockKind::TableRow(v) = &rt.state.block("rl-r1").unwrap().kind else {
        unreachable!()
    };
    assert_eq!(v[1], before, "Highlight changed without typing");
}

#[test]
fn undo_can_follow_an_id_through_two_replacements() {
    let mut s = App::demo();
    let old = s.block("h-t3").unwrap().kind.text().unwrap().clone();
    s.set_block_text("h-t3", notion::Text::plain("Changed"));
    s.view_runs.set(s.view_runs.get() + 1);
    s.delete_block("h-t3");
    s.undo();
    let b = s
        .current_blocks_mut()
        .unwrap()
        .iter()
        .find(|b| b.id.starts_with("local-"))
        .unwrap();
    let temp = b.id.clone();
    let mut block = b.clone();
    block.id = "recreated".into();
    s.apply(
        Done::Placed {
            page: "home".into(),
            temp,
            block,
        },
        2.0,
    );
    s.undo();
    assert_eq!(
        s.block("recreated").unwrap().kind.text().unwrap(),
        &old,
        "An older edit no longer points at the restored block"
    );
}

#[test]
fn selecting_same_slash_again_after_escape() {
    let mut rt = runtime();
    empty_line(&mut rt);
    type_text(&mut rt, "/");
    assert!(rt.state.slash_menu().is_some());
    press(&mut rt, Key::Escape, false);
    press(&mut rt, Key::Backspace, false);
    type_text(&mut rt, "/");
    assert!(
        rt.state.slash_menu().is_some(),
        "The previous dismissal at this position blocks the new slash"
    );
}

#[test]
fn selecting_same_mention_again_after_escape() {
    let mut rt = runtime();
    empty_line(&mut rt);
    type_text(&mut rt, "@");
    assert!(rt.state.mention_menu().is_some());
    press(&mut rt, Key::Escape, false);
    press(&mut rt, Key::Backspace, false);
    type_text(&mut rt, "@");
    assert!(
        rt.state.mention_menu().is_some(),
        "The previous dismissal at this position blocks the new mention"
    );
}

#[test]
fn structural_slash_commands_keep_the_parent_of_a_nested_line() {
    for command in ["divider", "code", "table_of_contents", "page"] {
        let mut rt = tall();
        select_all_of(&mut rt, "h-b2");
        type_text(&mut rt, "/");
        assert!(rt.state.slash_query().is_some());
        rt.update(|s, tx| s.apply_slash(command, tx));
        assert!(
            home_order(&rt).iter().any(|id| id == "h-b2a"),
            "{command} removed a subtree"
        );
    }
}

#[test]
fn undo_before_the_first_receipt_still_targets_the_restored_copy() {
    let mut s = App::demo();
    let made = NewBlock::paragraph("Original");
    let first = s.insert_after("h-t2", made.clone()).unwrap();
    s.view_runs.set(1);
    s.set_block_text(&first, notion::Text::plain("Changed"));
    s.view_runs.set(2);
    s.delete_block(&first);
    s.undo();
    let second = s
        .current_blocks_mut()
        .unwrap()
        .iter()
        .find(|b| b.id.starts_with("local-"))
        .unwrap()
        .id
        .clone();
    s.placed("home", &first, made.local("deleted-original"));
    s.placed("home", &second, made.local("replacement"));
    s.undo();
    assert_eq!(
        s.block("replacement")
            .unwrap()
            .kind
            .text()
            .unwrap()
            .to_plain(),
        "Original"
    );
}

#[test]
fn a_fixed_mention_cannot_be_duplicated_as_plain_text() {
    let mut s = App::demo();
    let b = notion::find_block_mut(s.current_blocks_mut().unwrap(), "h-b2a").unwrap();
    let BlockKind::Bulleted(text) = &mut b.kind else {
        panic!("expected a bullet")
    };
    text.0[0].atom = Some(notion::Atom::Fixed);
    let len = s.current_blocks_mut().unwrap().len();
    s.duplicate_block("h-b2");
    assert_eq!(s.current_blocks_mut().unwrap().len(), len);
    assert!(s.notice.is_some());
}

#[test]
fn pasting_a_divider_first_keeps_it_and_both_halves_of_the_line() {
    let mut rt = tall();
    tap(&mut rt, "b-h-t3/text");
    press(&mut rt, Key::Home, false);
    for _ in 0..5 {
        press(&mut rt, Key::Right, false);
    }
    let before = home_blocks(&rt).to_vec();
    rt.paste("---\nNext ");
    settle(&mut rt);
    let list = home_blocks(&rt);
    let i = list.iter().position(|b| b.id == "h-t3").unwrap();
    assert_eq!(list[i].kind.text().unwrap().to_plain(), "Reply");
    assert!(matches!(list[i + 1].kind, BlockKind::Divider));
    assert!(
        list[i + 2]
            .kind
            .text()
            .unwrap()
            .to_plain()
            .contains("Linux build")
    );
    rt.state.undo();
    assert_eq!(home_blocks(&rt), before);
}

#[test]
fn pasting_a_fenced_block_keeps_the_suffix_out_of_code() {
    let mut rt = tall();
    tap(&mut rt, "b-h-t3/text");
    press(&mut rt, Key::Home, false);
    for _ in 0..5 {
        press(&mut rt, Key::Right, false);
    }
    rt.paste(" here\n\x60\x60\x60rust\nok()\n\x60\x60\x60");
    settle(&mut rt);
    let blocks = home_blocks(&rt);
    let i = blocks.iter().position(|b| b.id == "h-t3").unwrap();
    assert!(
        matches!(&blocks[i+1].kind,BlockKind::Code{code,language} if code=="ok()" && language=="rust")
    );
    assert!(
        blocks[i + 2]
            .kind
            .text()
            .unwrap()
            .to_plain()
            .contains("Linux build")
    );
}

#[test]
fn replacing_a_parent_with_multiline_text_can_be_undone_and_redone() {
    let mut rt = tall();
    select_all_of(&mut rt, "h-b2");
    let before = home_blocks(&rt).to_vec();
    rt.paste("Replacement\nAnother line");
    settle(&mut rt);
    rt.state.undo();
    assert_eq!(home_blocks(&rt), before);
    rt.state.redo();
    assert_eq!(home_block(&rt, "h-b2").children[0].id, "h-b2a");
    assert_eq!(home_text(&rt, "h-b2").to_plain(), "Replacement");
}

#[test]
fn pasting_after_a_removed_draft_anchor_keeps_the_first_line() {
    let mut s = App::demo();
    s.draft_after = Some("gone".into());
    assert!(s.paste_into_draft(&rune::ClipboardContent::new(
        "One pasted line\nTwo pasted lines"
    )));
    let markdown = export::page(s.current_doc().unwrap());
    assert!(markdown.contains("One pasted line") && markdown.contains("Two pasted lines"));
}

#[test]
fn a_table_patch_cannot_replace_a_fixed_mention_in_another_cell() {
    let mut s = App::demo();
    s.navigate("reading", true);
    let b = notion::find_block_mut(s.current_blocks_mut().unwrap(), "rl-r1").unwrap();
    let BlockKind::TableRow(cells) = &mut b.kind else {
        unreachable!()
    };
    cells[1].0[0].atom = Some(notion::Atom::Fixed);
    s.cell_focus("rl-r1", 0, true);
    assert!(s.cell_edit.is_none());
}

#[test]
fn dropping_on_a_stale_target_keeps_the_original_block() {
    let mut s = App::demo();
    let before = s.docs["home"].clone();
    s.move_block("h-t3", "vanished", false, 1.);
    assert_eq!(s.docs["home"], before);
}

#[test]
fn a_drop_target_tracks_its_id_when_the_insert_finishes() {
    let mut s = App::demo();
    let inserted = NewBlock::paragraph("Anchor");
    let temp = s.insert_after("h-t2", inserted.clone()).unwrap();
    s.drag = Some(editing::BlockDrag {
        id: "h-t3".into(),
        over: Some((temp.clone(), false)),
        moved: true,
    });
    s.placed("home", &temp, inserted.local("anchor"));
    assert_eq!(
        s.drag.as_ref().unwrap().over,
        Some(("anchor".into(), false))
    );
}

#[test]
fn moving_code_keeps_what_was_typed_before_the_pointer_went_down() {
    let mut s = App::demo();
    s.code_focus("h-code", true);
    s.code_edit.as_mut().unwrap().edit.insert("latest");
    s.move_block("h-code", "h-t2", false, 1.);
    assert!(export::page(s.current_doc().unwrap()).contains("latest"));
}

#[test]
fn closing_and_reopening_an_editor_ends_the_previous_menu_dismissal() {
    for trigger in ["/", "@"] {
        let mut s = App::demo();
        s.set_block_text("h-t3", notion::Text::plain(trigger));
        assert!(s.open_editor("h-t3", editing::Caret::End));
        s.close_slash();
        s.close_mentions();
        assert!(s.slash_query().is_none() && s.mention_query().is_none());
        s.commit_edit();
        assert!(s.open_editor("h-t3", editing::Caret::End));
        assert!(
            s.slash_query().is_some() || s.mention_query().is_some(),
            "{trigger} stayed dismissed in the next editing session"
        );
    }
}
