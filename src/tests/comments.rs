use super::*;
use crate::notion::Text;
#[test]
fn comment_draft_stays_with_its_page() {
    let mut rt = runtime();
    rt.update(|s, _| s.toggle_comments());
    settle(&mut rt);
    tap(&mut rt, "comment-draft");
    type_text(&mut rt, "Home only");
    assert_eq!(rt.state.comment_draft.text, "Home only");
    tap(&mut rt, "nav-reading");
    assert_eq!(rt.state.thread().as_deref(), Some("reading"));
    assert!(
        rt.state.comment_draft.text.is_empty(),
        "A different page inherited the unsent comment"
    );
}

#[test]
fn new_page_switches_block_comment_target() {
    let mut rt = tall();
    rt.update(|s, tx| s.comment_on_block("h-t3", tx));
    settle(&mut rt);
    assert_eq!(rt.state.thread().as_deref(), Some("h-t3"));
    press(&mut rt, Key::Command('n'), true);
    assert_ne!(rt.state.current.as_deref(), Some("home"));
    assert_ne!(
        rt.state.thread().as_deref(),
        Some("h-t3"),
        "New page still targets a block from its parent"
    );
}

#[test]
fn late_comments_read_keeps_pending_post() {
    let mut s = App::demo();
    s.toggle_comments();
    s.comment_draft = TextEdit::new("Pending");
    s.send_comment(0.0);
    let id = match &s.comments["home"] {
        Comments::Ready(v) => v.last().unwrap().id.clone(),
        _ => unreachable!(),
    };
    s.apply(
        Done::Comments {
            page: "home".into(),
            comments: Ok(vec![]),
        },
        1.0,
    );
    let comment = Comment {
        id: "posted".into(),
        text: Text::plain("Pending"),
        mine: true,
        author: "Test".into(),
        when: "Now".into(),
    };
    s.apply(
        Done::Commented {
            page: "home".into(),
            temp: id,
            comment: Ok(comment),
        },
        2.0,
    );
    assert!(
        matches!(&s.comments["home"],Comments::Ready(v) if v.iter().any(|c| c.id=="posted")),
        "The successful post disappeared"
    );
}

#[test]
fn failed_post_preserves_the_draft() {
    let mut s = App::demo();
    s.toggle_comments();
    s.comment_draft = TextEdit::new("One copy");
    s.send_comment(0.0);
    let temp = match &s.comments["home"] {
        Comments::Ready(v) => v.last().unwrap().id.clone(),
        _ => unreachable!(),
    };
    s.apply(
        Done::Commented {
            page: "home".into(),
            temp,
            comment: Err("Refused".into()),
        },
        1.0,
    );
    assert!(
        s.comment_draft.text == "One copy"
            || matches!(&s.comments["home"],Comments::Ready(v) if v.iter().any(|c| c.text.to_plain()=="One copy")),
        "No copy left to recover"
    );
}

fn pending_comment(s: &mut App) -> String {
    s.toggle_comments();
    s.comment_draft = TextEdit::new("Submitted");
    s.send_comment(0.);
    let Comments::Ready(v) = &s.comments["home"] else {
        unreachable!()
    };
    v.last().unwrap().id.clone()
}

fn posted() -> Comment {
    Comment {
        id: "confirmed".into(),
        text: Text::plain("Submitted"),
        when: "Today".into(),
        mine: true,
        author: "Test".into(),
    }
}

#[test]
fn an_edit_while_posting_survives_the_comment_receipt() {
    let mut s = App::demo();
    let id = pending_comment(&mut s);
    s.edit_comment(&id);
    *s.comment_edit_field() = TextEdit::new("Updated");
    s.save_comment_edit();
    s.complete_comment("home".into(), id, Ok(posted()), 1.);
    let Comments::Ready(v) = &s.comments["home"] else {
        unreachable!()
    };
    assert!(
        v.iter()
            .any(|c| c.id == "confirmed" && c.text.to_plain() == "Updated")
    );
}

#[test]
fn a_deleted_comment_does_not_reappear_on_receipt() {
    let mut s = App::demo();
    let id = pending_comment(&mut s);
    s.delete_comment(&id);
    s.complete_comment("home".into(), id, Ok(posted()), 1.);
    let Comments::Ready(v) = &s.comments["home"] else {
        unreachable!()
    };
    assert!(!v.iter().any(|c| c.id == "confirmed"));
}

#[test]
fn leaving_mid_comment_edit_preserves_it_without_submitting() {
    let mut s = App::demo();
    let id = pending_comment(&mut s);
    s.complete_comment("home".into(), id, Ok(posted()), 1.);
    s.edit_comment("confirmed");
    *s.comment_edit_field() = TextEdit::new("Needs review");
    s.navigate("recipes", true);
    assert!(s.comment_edit.is_none());
    s.navigate("home", true);
    assert_eq!(
        s.comment_edit.as_ref().map(|(_, e)| e.text.as_str()),
        Some("Needs review")
    );
    assert_eq!(
        s.comment_mut("confirmed").unwrap().text.to_plain(),
        "Submitted"
    );
}

#[test]
fn failed_post_and_text_typed_afterwards_survive_a_restart() {
    let key = "failed-post-and-new-text";
    let mut s = App::demo();
    let id = pending_comment(&mut s);
    s.worker = Some(Worker::with_cache(
        "http://127.0.0.1:0",
        key,
        std::sync::Arc::new(|| {}),
    ));
    s.comment_draft = TextEdit::new("Next");
    s.complete_comment("home".into(), id, Err("Not allowed".into()), 1.);
    s.flush_cache();
    let mut restored = App::demo();
    restored.drafts = cache::load_drafts(key).expect("recovery draft");
    restored.restore_drafts("home");
    assert_eq!(restored.comment_draft.text, "Submitted\nNext");
}
