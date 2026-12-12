use super::*;

#[test]
fn cancelled_connection_ignores_late_success() {
    let mut rt = runtime();
    assert!(
        rt.state.waker.is_none(),
        "Test must stay headless with setup disabled"
    );
    rt.update(|s, tx| s.open_connect(tx));
    rt.state.connect.as_mut().unwrap().checking = true;
    rt.invalidate();
    settle(&mut rt);
    tap(&mut rt, "connect-cancel");
    assert!(rt.state.connect.is_none());
    let me = notion::Me {
        first_name: Some("Test".into()),
        workspace_id: "demo-result".into(),
        workspace_name: "Cancelled".into(),
    };
    // The channel is filled directly, with setup disabled so there is no real worker or vault.
    rt.state
        .checked
        .lock()
        .unwrap()
        .push(Ok(("dummy".into(), me, None)));
    rt.update(|s, tx| {
        poll(s, tx.clock(), tx);
    });
    assert!(
        rt.state.workspace.is_none() && rt.state.workspaces.is_empty(),
        "Late completion adopted the cancelled workspace"
    );
}

#[test]
fn environment_workspace_is_identified_correctly() {
    let mut s = App::demo();
    s.sync = Sync::Loading;
    s.token_source = Some(TokenSource::Env);
    s.workspace = Some("previous".into());
    s.workspaces = vec![("previous".into(), "Old space".into())];
    let me = notion::Me {
        first_name: None,
        workspace_id: "second".into(),
        workspace_name: "New space".into(),
    };
    s.apply(
        Done::Synced {
            items: demo::items(),
            name: None,
            me: Some(me),
        },
        1.0,
    );
    assert_eq!(s.workspace_name(), "New space");
}

#[test]
fn environment_workspace_without_prior_vault_label() {
    let mut s = App::demo();
    s.sync = Sync::Loading;
    s.workspace = None;
    s.token_source = Some(TokenSource::Env);
    let me = notion::Me {
        first_name: None,
        workspace_id: "env".into(),
        workspace_name: "Env space".into(),
    };
    s.apply(
        Done::Synced {
            items: demo::items(),
            name: None,
            me: Some(me),
        },
        1.0,
    );
    assert_eq!(s.workspace_name(), "Env space");
}

#[test]
fn rejected_cached_token_offers_reconnect() {
    let mut rt = runtime();
    rt.update(|s,tx| {
        s.sync=Sync::Loading;
        s.token_source=Some(TokenSource::Vault);
        s.apply(Done::SyncFailed("Notion didn't accept that token. Copy the secret again from the integration's page.".into()),tx.clock());
    });
    settle(&mut rt);
    assert!(
        rt.find("nav-reconnect").is_some() || rt.state.connect.is_some(),
        "Invalid token with cached pages is presented as offline"
    );
}

#[test]
fn synced_empty_workspace_finishes_opening() {
    let mut rt = runtime();
    rt.update(|s, tx| {
        s.current = None;
        s.items.clear();
        s.docs.clear();
        s.sync = Sync::Loading;
        s.apply(
            Done::Synced {
                items: vec![],
                name: None,
                me: None,
            },
            tx.clock(),
        );
    });
    settle(&mut rt);
    assert!(rt.state.sync == Sync::Ready);
    assert!(
        rt.find("doc-loading").is_none(),
        "Opening still shows with zero shared pages"
    );
}

#[test]
fn deep_sidebar_reaches_open_page() {
    let mut rt = tall();
    rt.update(|s, _| {
        for i in 0..8 {
            let id = format!("deep-{i}");
            let parent = if i == 0 {
                Parent::Workspace
            } else {
                Parent::Page(format!("deep-{}", i - 1))
            };
            s.items.push(Item {
                id: id.clone(),
                title: id,
                kind: Kind::Page,
                parent,
                icon: notion::Icon::None,
                url: String::new(),
            });
        }
        s.navigate("deep-7", true);
    });
    settle(&mut rt);
    assert!(rt.find("nav-deep-6").is_some());
    assert!(
        rt.find("nav-deep-7").is_some(),
        "Seventh nesting level has an expander with no contents"
    );
}

#[test]
fn failed_credential_removal_preserves_the_active_workspace() {
    let mut s = App::demo();
    s.sync = Sync::Ready;
    s.token_source = Some(TokenSource::Vault);
    s.workspaces = vec![("a".into(), "Studio".into())];
    s.set_workspace(Some("a".into()));
    s.finish_disconnect(Err("Vault inaccessible".into()), 0.0);
    assert_eq!(s.workspace_name(), "Studio");
    assert_eq!(s.prefs.get::<String>("workspace").as_deref(), Some("a"));
    assert_eq!(s.current.as_deref(), Some("home"));
}

#[test]
fn resetting_a_session_clears_drafts_people_and_undo_offers() {
    let mut s = App::demo();
    s.ask_trash("trip");
    s.trash(1.);
    s.comment_draft = TextEdit::new("not for other workspace");
    s.draft = TextEdit::new("temporary line");
    s.remember_drafts();
    s.clear_session();
    assert!(s.people.is_empty() && s.comments.is_empty());
    assert!(s.trashed.is_none() && s.current.is_none());
    assert!(s.comment_draft.text.is_empty() && s.draft.text.is_empty());
    assert!(!s.has_draft("home"));
}

#[test]
fn an_expiring_token_keeps_the_edit_that_was_being_typed() {
    let mut s = App::demo();
    s.sync = Sync::Ready;
    s.open_editor("h-t3", editing::Caret::End);
    s.editing.as_mut().unwrap().edit.insert(" before expiry");
    s.apply(Done::SyncFailed(notion::AUTH_ERROR.into()), 1.);
    assert!(s.locked());
    s.commit_edit();
    assert!(export::page(s.current_doc().unwrap()).contains("before expiry"));
}

#[test]
fn a_new_session_cannot_inherit_a_temporary_lock_or_favorite() {
    let mut s = App::demo();
    let id = s.create_page(Parent::Page("home".into()));
    s.navigate(&id, true);
    s.restyle(|l| l.locked = true);
    s.toggle_favorite(&id);
    s.clear_session();
    assert!(!s.page_look(&id).locked && !s.is_favorite(&id) && !s.recent.contains(&id));
}

#[test]
fn failed_vault_save_does_not_replace_the_last_saved_workspace() {
    let mut s = App::demo();
    s.set_workspace(Some("saved".into()));
    s.workspaces = vec![("saved".into(), "Studio".into())];
    s.sync = Sync::Loading;
    s.accept_connection(
        "dummy".into(),
        notion::Me {
            first_name: None,
            workspace_id: "current".into(),
            workspace_name: "Temporary".into(),
        },
        0.,
        |_, _| Err("Vault unavailable".into()),
    );
    assert_eq!(s.prefs.get::<String>("workspace").as_deref(), Some("saved"));
    assert_eq!(s.workspace_name(), "Temporary");
    assert_eq!(s.workspaces.len(), 1);
}

#[test]
fn cancelling_a_check_isolates_a_late_failure_from_a_fresh_attempt() {
    let mut rt = runtime();
    rt.update(App::open_connect);
    let previous = rt.state.checked.clone();
    rt.state.cancel_connect();
    rt.update(App::open_connect);
    rt.state.connect.as_mut().unwrap().checking = true;
    previous
        .lock()
        .unwrap()
        .push(Err("Previous attempt".into()));
    rt.update(|s, tx| {
        poll(s, 1., tx);
    });
    let active = rt.state.connect.as_ref().unwrap();
    assert!(active.checking && active.error.is_none());
}

#[test]
fn a_retry_that_cannot_reach_the_server_does_not_unlock_a_rejected_token() {
    let mut s = App::demo();
    s.reject_credential();
    s.apply(Done::SyncFailed("Cannot reach the server".into()), 2.);
    assert!(s.locked());
    assert_eq!(s.sync, Sync::Failed(notion::AUTH_ERROR.into()));
}

#[test]
fn a_rejected_token_keeps_comments_read_only_until_reconnected() {
    let mut s = App::demo();
    s.toggle_comments();
    s.comment_draft = TextEdit::new("Original");
    s.send_comment(0.);
    let Comments::Ready(v) = &s.comments["home"] else {
        unreachable!()
    };
    let id = v.last().unwrap().id.clone();
    s.edit_comment(&id);
    *s.comment_edit_field() = TextEdit::new("In progress");
    s.reject_credential();
    s.save_comment_edit();
    assert_eq!(s.comment_mut(&id).unwrap().text.to_plain(), "Original");
    assert_eq!(s.comment_edit_field().text, "In progress");
    s.delete_comment(&id);
    assert!(s.comment_mut(&id).is_some());
}

#[test]
fn a_same_workspace_reconnect_can_carry_drafts_to_the_replacement_credential() {
    let mut s = App::demo();
    s.sync = Sync::Ready;
    s.worker = Some(Worker::at("http://127.0.0.1:0", std::sync::Arc::new(|| {})));
    s.set_workspace(Some("same".into()));
    s.draft = TextEdit::new("Pending paragraph");
    s.comment_draft = TextEdit::new("Pending comment");
    s.reject_credential();
    s.accept_connection(
        "replacement".into(),
        notion::Me {
            first_name: None,
            workspace_id: "same".into(),
            workspace_name: "Studio".into(),
        },
        0.,
        |_, _| Ok(()),
    );
    s.apply(
        Done::CachedSession {
            identity: None,
            drafts: session::Drafts::default(),
        },
        1.,
    );
    s.restore_drafts("home");
    assert_eq!(s.draft.text, "Pending paragraph");
    assert_eq!(s.comment_draft.text, "Pending comment");
}

fn signed_out_window() -> Runtime<App> {
    let mut rt = app(AppSpec {
        init: App::new,
        setup: None,
        ..spec()
    })
    .headless_runtime((720., 480.), Env::new(true, 1.));
    rt.frame(0.);
    settle(&mut rt);
    rt
}

#[test]
fn signed_out_shows_a_secure_form_without_any_workspace_or_shortcuts_behind_it() {
    let mut rt = signed_out_window();
    for key in ["login", "connect-token", "connect-submit", "connect-help"] {
        assert!(rt.find(key).is_some(), "Missing {key}");
    }
    for key in [
        "workspace",
        "nav-home",
        "connect-cancel",
        "doc-title",
        "new-tab",
        "palette-query",
    ] {
        assert!(rt.find(key).is_none(), "Unexpected {key}");
    }
    for key in ['k', 'n', 't', 'p'] {
        press(&mut rt, Key::Command(key), true);
    }
    assert!(rt.state.palette.is_none() && rt.state.current.is_none());
    assert!(rt.state.items.is_empty() && rt.state.docs.is_empty());
    assert!(rt.state.connect.as_ref().unwrap().edit.is_secure());
    tap(&mut rt, "connect-token");
    rt.paste("wrong-format");
    press(&mut rt, Key::Enter, false);
    assert!(rt.find("connect-error").is_some());
    assert!(!rt.accessibility_json().to_string().contains("wrong-format"));
    assert!(
        rt.elements()
            .iter()
            .all(|e| e.text.as_deref() != Some("wrong-format"))
    );
    tap(&mut rt, "connect-help");
    assert!(rt.find("connect-open").is_some());
    tap(&mut rt, "connect-help");
    assert!(rt.find("connect-open").is_none());
    press(&mut rt, Key::Escape, false);
    assert!(rt.find("login").is_some());
}

#[test]
fn disconnecting_the_only_account_returns_to_a_clean_sign_in() {
    let mut rt = runtime();
    rt.update(|s, _| {
        s.workspace = Some("only".to_owned());
        s.workspaces = vec![("only".into(), "First account".into())];
        s.token_source = Some(TokenSource::Vault);
        s.finish_disconnect(Ok(()), 0.);
    });
    settle(&mut rt);
    assert!(rt.state.docs.is_empty() && rt.state.items.is_empty());
    assert!(rt.state.first_name.is_none() && rt.state.workspaces.is_empty());
    assert!(rt.state.current.is_none() && rt.state.token_source.is_none());
    assert!(rt.find("login").is_some());
    assert_eq!(rt.state.connect.as_ref().unwrap().edit.text, "");
}

#[test]
fn rejected_credential_without_cached_pages_returns_to_login() {
    let mut rt = signed_out_window();
    rt.update(|s, _| {
        s.connect = None;
        s.sync = Sync::Loading;
        s.token_source = Some(TokenSource::Vault);
        s.apply(Done::SyncFailed(notion::AUTH_ERROR.to_owned()), 0.);
    });
    settle(&mut rt);
    assert!(rt.find("login").is_some() && rt.find("workspace").is_none());
    assert!(rt.find("connect-error").is_some());
    rt.paste("replacement");
    settle(&mut rt);
    assert_eq!(rt.state.connect.as_ref().unwrap().edit.text, "replacement");
    assert!(rt.find("connect-error").is_none());
}

#[test]
fn cancelling_a_pending_login_does_not_close_the_form_or_expose_the_secret() {
    let mut rt = signed_out_window();
    rt.paste("secret_to_forget");
    settle(&mut rt);
    let stale = rt.state.checked.clone();
    rt.update(|s, _| s.connect.as_mut().unwrap().checking = true);
    settle(&mut rt);
    tap(&mut rt, "connect-cancel");
    stale.lock().unwrap().push(Err("late login".to_string()));
    rt.update(|s, tx| {
        poll(s, 1., tx);
    });
    settle(&mut rt);
    let form = rt.state.connect.as_ref().unwrap();
    assert!(form.edit.is_secure() && form.edit.text.is_empty());
    assert!(form.error.is_none() && !form.checking);
    assert!(rt.find("login").is_some());
}

#[test]
fn showing_connection_help_brings_the_link_into_view() {
    let mut rt = signed_out_window();
    for scale in [1., 1.5] {
        rt.set_system_text_scale(scale);
        settle(&mut rt);
        tap(&mut rt, "connect-help");
        let (_, y) = rt.find("connect-open").unwrap();
        assert!((60.0..460.).contains(&y), "Portal link is at {y}");
        tap(&mut rt, "connect-help");
        assert!(rt.find("connect-open").is_none());
    }
}
