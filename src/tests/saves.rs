use super::*;

#[test]
fn unsuccessful_save_stays_visible_until_resolved() {
    let mut rt = runtime();
    tap(&mut rt, "b-h-t2/check");
    rt.update(|s, tx| s.apply(Done::WriteFailed("Permission denied".into()), tx.clock()));
    for _ in 0..400 {
        rt.frame(1.0 / 60.0);
    }
    assert!(
        !todo_checked(&rt, "h-t2") || rt.state.notice.is_some(),
        "Rejected edit still looks saved after the notice expires"
    );
}

#[test]
fn failed_row_creation_preserves_the_title() {
    let mut rt = runtime();
    tap(&mut rt, "nav-roadmap");
    press(&mut rt, Key::Command('n'), true);
    let temp = rt.state.current.clone().unwrap();
    type_text(&mut rt, "Unsaved project");
    press(&mut rt, Key::Enter, false);
    assert_eq!(rt.state.docs[&temp].title, "Unsaved project");
    rt.state.apply(
        Done::CreateFailed {
            temp,
            error: "Offline permission error".into(),
        },
        1.0,
    );
    assert!(
        rt.state
            .docs
            .values()
            .any(|doc| doc.title == "Unsaved project"),
        "The draft was destroyed when creation failed"
    );
}

#[test]
fn create_failure_exits_peek() {
    let mut rt = runtime();
    tap(&mut rt, "nav-roadmap");
    rt.update(|s, tx| s.add_row_in_lane("Status", Some("Done".into()), tx));
    let temp = rt.state.peek.clone().unwrap();
    rt.state.apply(
        Done::CreateFailed {
            temp: temp.clone(),
            error: "Refused".into(),
        },
        1.0,
    );
    assert!(
        rt.state.peek.is_none() || rt.state.docs.contains_key(&temp),
        "Peek still points at the removed draft"
    );
}

#[test]
fn quick_page_creation_failure_keeps_a_usable_tab() {
    let mut rt = runtime();
    tap(&mut rt, "new-tab");
    let temp = rt.state.current.clone().unwrap();
    rt.update(|s, tx| {
        s.apply(
            Done::CreateFailed {
                temp: temp.clone(),
                error: "Refused".into(),
            },
            tx.clock(),
        )
    });
    settle(&mut rt);
    assert!(
        rt.state.current.is_some() || rt.find("doc-loading").is_none(),
        "Failed new tab got stuck on Opening"
    );
}

#[test]
fn errors_cannot_be_dismissed_by_an_unrelated_toast_or_a_quit() {
    let mut rt = runtime();
    rt.update(|s, tx| {
        s.apply(Done::WriteFailed("No permission".into()), tx.clock());
        s.say("Copied", tx.clock());
        assert_eq!(s.request_close(tx), rune::CloseResponse::Defer);
    });
    settle(&mut rt);
    tap(&mut rt, "save-stay");
    assert!(rt.find("save-status").is_some());
    rt.update(|s, tx| assert_eq!(s.request_quit(tx), rune::QuitResponse::Defer));
    settle(&mut rt);
    tap(&mut rt, "save-stay");
    assert!(rt.state.unsaved());
}
