//! Exercise the real writer and window-close hooks with temporary state and loopback HTTP.
use super::*;

const AWAY: &str = "http://127.0.0.1:0/v1";

fn writer(api: &str, key: &str) -> Worker {
    Worker::with_cache(api, key, Arc::new(|| {}))
}

fn wait_offline(w: &Worker) {
    let start = Instant::now();
    while w.waiting().is_none() && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(w.waiting().is_some(), "no offline signal");
}

fn close(rt: &mut Runtime<App>) {
    rt.update(|s, tx| {
        assert_eq!(s.request_close(tx), rune::CloseResponse::Close);
        assert!(s.confirm_exit.is_none());
        on_close(s, tx);
    });
}

fn check(id: &str) -> Job {
    Job::Check {
        block: id.into(),
        checked: true,
    }
}

#[test]
fn closing_offline_replays_once_in_order_and_keeps_the_local_page() {
    let key = "ordered-close";
    {
        let mut rt = runtime();
        rt.state.worker = Some(writer(AWAY, key));
        tap(&mut rt, "b-h-t2/check");
        wait_offline(rt.state.worker.as_ref().unwrap());
        tap(&mut rt, "b-h-t3/text");
        type_text(&mut rt, "Offline revision");
        close(&mut rt);
    }
    {
        let mut rt = runtime();
        rt.state.worker = Some(writer(AWAY, key));
        wait_offline(rt.state.worker.as_ref().unwrap());
        settle(&mut rt);
        assert!(todo_checked(&rt, "h-t2"));
        assert!(export::page(rt.state.current_doc().unwrap()).contains("Offline revision"));
        rt.update(|s, tx| assert_eq!(s.request_quit(tx), rune::QuitResponse::Quit));
    }
    let (api, requests) = mock(vec![(200, "{}".into()), (200, "{}".into())]);
    {
        let mut rt = runtime();
        rt.state.worker = Some(writer(&api, key));
        wait_for_idle(rt.state.worker.as_ref().unwrap());
        settle(&mut rt);
        assert!(!rt.state.unsaved());
        close(&mut rt);
    }
    let log = requests.lock().unwrap();
    assert_eq!(log.len(), 2, "ordered queue was lost or replayed twice");
    assert!(log[0].starts_with("PATCH /v1/blocks/h-t2 "));
    assert!(log[1].starts_with("PATCH /v1/blocks/h-t3 ") && log[1].contains("Offline revision"));
    drop(log);
    let next = writer(AWAY, key);
    assert!(next.idle(), "acknowledged writes returned");
}

#[test]
fn the_queue_is_scoped_to_the_connection_and_restored_before_new_writes() {
    let key = "connection-one";
    {
        let w = writer(AWAY, key);
        w.send(check("pending"));
        wait_offline(&w);
    }
    let (api, log) = mock(vec![(200, "{}".into()), (200, "{}".into())]);
    let other = writer(&api, "connection-two");
    assert!(other.idle());
    let w = writer(&api, key);
    w.send(check("new"));
    wait_for_idle(&w);
    let requests = log.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].contains("/blocks/pending "));
    assert!(requests[1].contains("/blocks/new "));
}

#[test]
fn no_saving_or_saved_alert_while_a_change_queues_offline() {
    let mut rt = runtime();
    rt.state.worker = Some(writer(AWAY, "silent"));
    tap(&mut rt, "b-h-t2/check");
    wait_offline(rt.state.worker.as_ref().unwrap());
    settle(&mut rt);
    assert!(rt.find("save-status").is_none());
    assert!(rt.find("offline-note").is_none());
    assert!(!rt.accessibility_json().to_string().contains("Saving…"));
    assert!(rt.state.save_problem.is_none());
    close(&mut rt);
}

fn wait_paused(w: &Worker) {
    let start = Instant::now();
    while !w.paused() && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(w.paused());
}

fn append(temp: &str, parent: &str, text: &str) -> Job {
    Job::Append {
        page: parent.into(),
        parent: parent.into(),
        new: NewBlock::paragraph(text),
        at: notion::Place::End,
        temp: temp.into(),
    }
}

fn placed(id: &str) -> (u16, String) {
    (
        200,
        json!({"results":[{"id":id,"type":"paragraph","paragraph":{"rich_text":[]}}]}).to_string(),
    )
}

#[test]
fn closing_the_last_editor_does_not_wait_for_http_and_restores_a_silent_edit() {
    let key = "editor-close";
    let (api, requests) = mock(vec![(200, "{}".into())]);
    {
        let mut rt = runtime();
        rt.state.worker = Some(writer(&api, key));
        tap(&mut rt, "b-h-t2/text");
        type_text(&mut rt, "Unfocused on quit");
        rt.update(|s, tx| assert_eq!(s.request_quit(tx), rune::QuitResponse::Quit));
        assert!(
            requests.lock().unwrap().is_empty(),
            "close must only wait for the local queue"
        );
    }
    let fresh = writer(&api, key);
    wait_for_idle(&fresh);
    let log = requests.lock().unwrap();
    assert_eq!(log.len(), 1);
    assert!(log[0].contains("Unfocused on quit"));
}

#[test]
fn a_new_page_and_its_content_receive_real_ids_after_two_restarts() {
    let key = "page-and-children";
    let away = format!(
        "http://{}/v1",
        TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
    );
    {
        let mut rt = runtime();
        rt.state.worker = Some(writer(&away, key));
        tap(&mut rt, "new-tab");
        type_text(&mut rt, "Field notes");
        press(&mut rt, Key::Enter, false);
        rt.update(|s, tx| {
            s.draft = TextEdit::new("One");
            s.append_draft(tx);
            let block = s.current_blocks_mut().unwrap()[0].id.clone();
            s.set_block_text(&block, notion::Text::plain("Changed while offline"));
            s.draft = TextEdit::new("Still drafting");
        });
        wait_offline(rt.state.worker.as_ref().unwrap());
        close(&mut rt);
    }
    {
        let mut rt = runtime();
        rt.state.worker = Some(writer(&away, key));
        wait_offline(rt.state.worker.as_ref().unwrap());
        settle(&mut rt);
        assert_eq!(rt.state.current_doc().unwrap().title, "Field notes");
        assert_eq!(rt.state.draft.text, "Still drafting");
        assert_eq!(rt.state.tabs.list.len(), 2);
        assert!(rt.state.temp >= 2);
        close(&mut rt);
    }
    let (api, requests) = mock(vec![
        (
            200,
            json!({"id":"server-page","url":"https://example.com/doc"}).to_string(),
        ),
        (200, "{}".into()),
        placed("server-block"),
        (200, "{}".into()),
    ]);
    let mut rt = runtime();
    rt.state.worker = Some(writer(&api, key));
    wait_for_idle(rt.state.worker.as_ref().unwrap());
    settle(&mut rt);
    let log = requests.lock().unwrap();
    assert_eq!(log.len(), 4);
    assert!(log[0].starts_with("POST /v1/pages "));
    assert!(log[1].starts_with("PATCH /v1/pages/server-page ") && log[1].contains("Field notes"));
    assert!(log[2].starts_with("PATCH /v1/blocks/server-page/children "));
    assert!(log[3].starts_with("PATCH /v1/blocks/server-block "));
    assert!(log[3].contains("Changed while offline"));
    assert!(!log.iter().any(|r| r.contains("local-")));
    drop(log);
    assert_eq!(rt.state.current.as_deref(), Some("server-page"));
    assert_eq!(rt.state.draft.text, "Still drafting");
    assert_eq!(rt.state.current_blocks_mut().unwrap()[0].id, "server-block");
    rt.state.flush_cache();
    assert_eq!(
        cache::load_doc(key, "server-page").unwrap().title,
        "Field notes"
    );
}

#[test]
fn an_uncertain_create_stays_paused_after_restart_until_explicit_retry() {
    let key = "uncertain-create";
    let (api, first) = mock(vec![(503, "{}".into())]);
    {
        let w = writer(&api, key);
        w.send(append("local-4", "home", "Review me"));
        w.send(check("local-4"));
        wait_paused(&w);
    }
    assert_eq!(first.lock().unwrap().len(), 1);
    let (api, second) = mock(vec![placed("actual"), (200, "{}".into())]);
    let w = writer(&api, key);
    assert!(w.paused() && !w.idle());
    assert!(
        w.take()
            .iter()
            .any(|d| matches!(d,Done::WriteFailed(e) if e.contains("duplicate")))
    );
    assert!(second.lock().unwrap().is_empty());
    assert!(w.retry());
    wait_for_idle(&w);
    let log = second.lock().unwrap();
    assert_eq!(log.len(), 2);
    assert!(log[1].starts_with("PATCH /v1/blocks/actual "));
}

#[test]
fn a_partial_move_restarts_with_delete_and_resolves_following_edits() {
    let key = "partial-delete";
    let (api, first) = mock(vec![placed("replacement"), (403, "{}".into())]);
    {
        let w = writer(&api, key);
        w.send(Job::Replace {
            page: "p".into(),
            parent: "p".into(),
            old: "original".into(),
            temp: "local-2".into(),
            new: NewBlock::paragraph("Move me"),
            at: notion::Place::End,
        });
        w.send(Job::Edit {
            block: "local-2".into(),
            kind: "paragraph",
            text: notion::Text::plain("covered"),
        });
        wait_paused(&w);
    }
    assert_eq!(first.lock().unwrap().len(), 2);
    let (api, log) = mock(vec![(200, "{}".into()), (200, "{}".into())]);
    let w = writer(&api, key);
    assert!(w.paused() && w.retry());
    wait_for_idle(&w);
    let log = log.lock().unwrap();
    assert_eq!(log.len(), 2);
    assert!(log[0].starts_with("DELETE /v1/blocks/original "));
    assert!(log[1].starts_with("PATCH /v1/blocks/replacement "));
}

#[test]
fn dropped_files_are_copied_before_close_even_if_the_source_moves() {
    let key = "durable-file";
    let root = std::env::temp_dir().join(format!("produktive-drop-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("example.txt");
    std::fs::write(&path, b"attachment survived the restart").unwrap();
    {
        let mut rt = runtime();
        rt.state.worker = Some(writer(AWAY, key));
        rt.state.upload_files(std::slice::from_ref(&path), None, 0.);
        close(&mut rt);
    }
    std::fs::remove_file(&path).unwrap();
    let (api, log) = mock(vec![
        (200, json!({"id":"file-1"}).to_string()),
        (200, json!({"status":"uploaded"}).to_string()),
        (
            200,
            json!({"results":[{"id":"block-1","type":"file","file":{"name":"example.txt"}}]})
                .to_string(),
        ),
    ]);
    let w = writer(&api, key);
    wait_for_idle(&w);
    let requests = log.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert!(requests[1].contains("attachment survived the restart"));
    assert!(requests[2].contains("file-1"));
}

#[test]
fn finished_upload_does_not_run_again_after_an_interrupted_append() {
    let key = "file-id";
    let (api, first) = mock(vec![
        (200, json!({"id":"upload-1"}).to_string()),
        (200, json!({"status":"uploaded"}).to_string()),
        (503, "{}".into()),
    ]);
    {
        let w = writer(&api, key);
        w.send(upload_job("local-file", "anchor", Ok(b"bytes")));
        wait_paused(&w);
    }
    assert_eq!(first.lock().unwrap().len(), 3);
    let (api, log) = mock(vec![(
        200,
        json!({"results":[{"id":"block-1","type":"file","file":{"name":"test.txt"}}]}).to_string(),
    )]);
    let w = writer(&api, key);
    assert!(w.retry());
    wait_for_idle(&w);
    let log = log.lock().unwrap();
    assert_eq!(log.len(), 1);
    assert!(log[0].starts_with("PATCH /v1/blocks/page/children ") && log[0].contains("upload-1"));
}

#[test]
fn separate_processes_recover_and_clear_the_same_queue() {
    use std::process::Command;
    let key = "restart-across-processes";
    match std::env::var("PRODUKTIVE_TEST_OUTBOX_STEP").as_deref() {
        Ok("close") => {
            let mut rt = runtime();
            rt.state.worker = Some(writer(AWAY, key));
            tap(&mut rt, "b-h-t2/check");
            wait_offline(rt.state.worker.as_ref().unwrap());
            tap(&mut rt, "b-h-t3/text");
            type_text(&mut rt, "check the written file");
            close(&mut rt);
        }
        Ok("reopen") => {
            // This process starts without the previous cache or any of its state.
            let (api, log) = mock(vec![(200, "{}".into()), (200, "{}".into())]);
            let mut rt = app(AppSpec {
                init: App::new,
                setup: None,
                ..spec()
            })
            .headless_runtime(SIZE, Env::new(false, 1.));
            rt.state.connect = None;
            rt.state.sync = Sync::Loading;
            rt.state.worker = Some(writer(&api, key));
            wait_for_idle(rt.state.worker.as_ref().unwrap());
            settle(&mut rt);
            assert!(rt.find("doc-title").is_some());
            assert!(todo_checked(&rt, "h-t2"));
            assert!(rt.find("save-status").is_none());
            assert!(
                rt.find("toast-region").is_none(),
                "successful recovery should be silent"
            );
            assert!(
                export::page(rt.state.current_doc().unwrap()).contains("check the written file")
            );
            let log = log.lock().unwrap();
            assert_eq!(log.len(), 2);
            assert!(log[0].starts_with("PATCH /v1/blocks/h-t2 "));
            assert!(log[1].contains("check the written file"));
            close(&mut rt);
        }
        Ok("verified") => {
            let w = writer(AWAY, key);
            assert!(w.idle());
            assert!(!Worker::queue_path(key).join("pending").exists());
        }
        _ => {
            for step in ["close", "reopen", "verified"] {
                let output=Command::new(std::env::current_exe().unwrap())
                    .args(["--exact","tests::network::outbox::separate_processes_recover_and_clear_the_same_queue","--test-threads=1"])
                    .env("PRODUKTIVE_TEST_OUTBOX_ID",run_id().to_string())
                    .env("PRODUKTIVE_TEST_OUTBOX_STEP",step)
                    .env("PRODUKTIVE_NO_UPDATE","1")
                    .env_remove("NOTION_TOKEN")
                    .output().unwrap();
                let stdout = String::from_utf8_lossy(&output.stdout);
                assert!(
                    output.status.success() && stdout.contains("1 passed;"),
                    "child {step} failed\n{stdout}\n{}",
                    String::from_utf8_lossy(&output.stderr)
                );
            }
        }
    }
}

#[test]
fn a_second_instance_cannot_replay_or_overwrite_the_first_instances_work() {
    let key = "lock-the-queue";
    let w = writer(AWAY, key);
    w.send(check("retained"));
    wait_offline(&w);
    let path = Worker::queue_path(key).join("pending");
    let before = std::fs::read(&path).unwrap();
    let (api, requests) = mock(vec![(200, "{}".into())]);
    {
        let other = writer(&api, key);
        assert!(other.unavailable());
        assert!(matches!(wait_for_done(&other), Done::QueueUnavailable(_)));
        assert!(other.discard().is_err());
    }
    assert_eq!(std::fs::read(path).unwrap(), before);
    assert!(requests.lock().unwrap().is_empty());
    drop(w);
    let owner = writer(&api, key);
    wait_for_idle(&owner);
    assert_eq!(requests.lock().unwrap().len(), 1);
}

#[test]
fn damaged_or_incompatible_queues_are_never_overwritten() {
    let key = "preserve-malformed";
    let path = Worker::queue_path(key);
    std::fs::create_dir_all(&path).unwrap();
    let manifest = path.join("pending");
    let original = b"unknown format with uncommitted changes";
    std::fs::write(&manifest, original).unwrap();
    let mut rt = runtime();
    rt.state.worker = Some(writer(AWAY, key));
    settle(&mut rt);
    assert!(rt.state.locked());
    assert!(rt.find("toast-region").is_some());
    rt.state.set_checked("h-t2", true);
    assert!(!todo_checked(&rt, "h-t2"));
    close(&mut rt);
    assert_eq!(std::fs::read(manifest).unwrap(), original);
}

fn wait_for_error_toast(rt: &mut Runtime<App>) {
    let start = Instant::now();
    while rt.find("save-status").is_none() && start.elapsed() < Duration::from_secs(3) {
        rt.frame(1. / 60.);
        std::thread::sleep(Duration::from_millis(5));
    }
    settle(rt);
    assert!(rt.find("save-status").is_some());
}

#[test]
fn failure_to_write_locally_blocks_network_and_defers_exit_until_a_retry_succeeds() {
    let key = "disk-failure";
    let (api, log) = mock(vec![(200, "{}".into())]);
    let mut rt = runtime();
    rt.state.worker = Some(writer(&api, key));
    let blocked = Worker::queue_path(key).join("next.tmp");
    std::fs::create_dir(&blocked).unwrap();
    rt.state.set_checked("h-t2", true);
    wait_for_error_toast(&mut rt);
    assert!(rt.find("save-status").is_some());
    assert!(log.lock().unwrap().is_empty());
    rt.update(|s, tx| assert_eq!(s.request_quit(tx), rune::QuitResponse::Defer));
    settle(&mut rt);
    tap(&mut rt, "save-stay");
    std::fs::remove_dir(blocked).unwrap();
    tap(&mut rt, "save-status/action");
    wait_for_idle(rt.state.worker.as_ref().unwrap());
    settle(&mut rt);
    assert!(rt.state.save_problem.is_none());
    assert_eq!(log.lock().unwrap().len(), 1);
    close(&mut rt);
}

#[test]
fn a_confirmed_discard_clears_the_durable_copy_but_cancelling_does_not() {
    let key = "confirmed-discard";
    let (api, _) = mock(vec![
        (403, "{}".into()),
        (200, json!({"results":[]}).to_string()),
        (200, "{}".into()),
        (200, "{}".into()),
    ]);
    let mut rt = runtime();
    rt.state.worker = Some(writer(&api, key));
    rt.state.set_checked("h-t2", true);
    wait_for_error_toast(&mut rt);
    let path = Worker::queue_path(key).join("pending");
    assert!(path.exists());
    tap(&mut rt, "save-status/cancel");
    tap(&mut rt, "save-stay");
    assert!(path.exists() && rt.state.unsaved());
    tap(&mut rt, "save-status/cancel");
    tap(&mut rt, "save-leave");
    assert!(!path.exists());
    assert!(!rt.state.worker.as_ref().unwrap().unavailable());
    assert!(!rt.state.unsaved());
    drop(rt);
    assert!(writer(AWAY, key).idle());
}

#[test]
fn http_in_flight_at_exit_is_not_a_license_to_create_twice() {
    // Hold the first connection open without answering. Produktive must be
    // able to close while the server may have committed the append.
    let key = "in-flight-at-close";
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", server.local_addr().unwrap());
    let mut rt = runtime();
    rt.state.worker = Some(writer(&url, key));
    rt.update(|s, tx| {
        s.draft = TextEdit::new("one uncertain block");
        s.append_draft(tx);
    });
    server.set_nonblocking(true).unwrap();
    let start = Instant::now();
    let mut client = loop {
        match server.accept() {
            Ok((socket, _)) => break socket,
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock
                    && start.elapsed() < Duration::from_secs(5) =>
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => panic!("No append request arrived: {error}"),
        }
    };
    client.set_nonblocking(false).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut bytes = vec![];
    while !String::from_utf8_lossy(&bytes).contains("one uncertain block") {
        let mut buf = [0; 512];
        let count = client.read(&mut buf).unwrap();
        assert_ne!(count, 0);
        bytes.extend_from_slice(&buf[..count]);
    }
    close(&mut rt);
    drop(rt);
    let (api, calls) = mock(vec![placed("accepted")]);
    let mut next = runtime();
    next.state.worker = Some(writer(&api, key));
    settle(&mut next);
    assert!(
        next.state
            .save_problem
            .as_ref()
            .is_some_and(|e| e.contains("duplicate"))
    );
    assert!(next.state.worker.as_ref().unwrap().paused());
    assert!(calls.lock().unwrap().is_empty());
    assert!(export::page(next.state.current_doc().unwrap()).contains("one uncertain block"));
    drop(client);
    tap(&mut next, "save-status/action");
    wait_for_idle(next.state.worker.as_ref().unwrap());
    settle(&mut next);
    assert_eq!(calls.lock().unwrap().len(), 1);
    assert!(next.find("save-status").is_none());
}

#[test]
fn temporary_references_in_an_edit_and_its_mentions_survive_a_restart() {
    let key = "embedded-reference";
    let mut message = notion::Text::plain("local-7 is text");
    message.0.push(notion::Run {
        text: "Temporary".into(),
        atom: Some(notion::Atom::Mention(
            json!({"type":"page","page":{"id":"local-7"}}),
        )),
        ..Default::default()
    });
    {
        let w = writer(AWAY, key);
        w.set_closing(true);
        w.send(Job::CreatePage {
            source: None,
            parent: Parent::Page("home".into()),
            temp: "local-7".into(),
            title_prop: "title".into(),
            title: "Temporary".into(),
        });
        w.send(Job::Edit {
            block: "old".into(),
            kind: "paragraph",
            text: message,
        });
        w.send(Job::AddComment {
            page: "local-7".into(),
            temp: "local-8".into(),
            text: "Reply".into(),
            block: false,
        });
        w.send(Job::EditComment {
            id: "local-8".into(),
            text: notion::Text::plain("Revised"),
        });
        w.send(Job::DeleteComment {
            id: "local-8".into(),
        });
    }
    let (api, calls) = mock(vec![
        (200, json!({"id":"page-7"}).to_string()),
        (200, "{}".into()),
        (200, json!({"id":"comment-8","rich_text":[]}).to_string()),
        (200, "{}".into()),
        (200, "{}".into()),
    ]);
    let w = writer(&api, key);
    wait_for_idle(&w);
    let log = calls.lock().unwrap();
    assert_eq!(log.len(), 5);
    assert!(log[1].contains("local-7 is text") && log[1].contains("page-7"));
    assert!(log[2].contains("page-7"));
    assert!(log[3].starts_with("PATCH /v1/comments/comment-8 "));
    assert!(log[4].starts_with("DELETE /v1/comments/comment-8 "));
}

#[test]
fn saved_queue_keeps_order_across_a_burst_and_contains_no_credentials() {
    let key = "ntn_test_credential_must_not_appear_in_files";
    let count = 96;
    {
        let w = writer(AWAY, key);
        w.set_closing(true);
        for n in 0..count {
            w.send(check(&format!("b{n}")));
        }
    }
    let folder = Worker::queue_path(key);
    let path = folder.join("pending");
    assert!(!path.to_string_lossy().contains(key));
    assert!(!std::fs::read_to_string(&path).unwrap().contains(key));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for file in [&path, &folder] {
            assert_eq!(
                std::fs::metadata(file).unwrap().permissions().mode() & 0o077,
                0
            );
        }
    }
    let (api, calls) = mock(vec![(200, "{}".into()); count]);
    let w = writer(&api, key);
    wait_for_idle(&w);
    let log = calls.lock().unwrap();
    assert_eq!(log.len(), count);
    for (n, request) in log.iter().enumerate() {
        assert!(request.starts_with(&format!("PATCH /v1/blocks/b{n} ")));
    }
    assert!(!path.exists());
}

#[test]
fn permission_errors_survive_a_restart_and_retry_without_a_second_close_warning() {
    let key = "post-rejected";
    let (api, _) = mock(vec![(
        403,
        json!({"message":"No comment permission"}).to_string(),
    )]);
    {
        let mut rt = runtime();
        rt.state.worker = Some(writer(&api, key));
        rt.state.comment_draft = TextEdit::new("Do not drop");
        rt.state.send_comment(0.);
        wait_for_error_toast(&mut rt);
        close(&mut rt);
    }
    let (api, log) = mock(vec![(
        200,
        json!({"id":"saved-comment","rich_text":[]}).to_string(),
    )]);
    let mut rt = runtime();
    rt.state.worker = Some(writer(&api, key));
    settle(&mut rt);
    assert!(
        rt.state
            .save_problem
            .as_ref()
            .is_some_and(|e| e.contains("permission"))
    );
    assert!(
        matches!(&rt.state.comments["home"],Comments::Ready(v) if v.last().unwrap().text.to_plain()=="Do not drop")
    );
    assert!(log.lock().unwrap().is_empty());
    tap(&mut rt, "save-status/action");
    wait_for_idle(rt.state.worker.as_ref().unwrap());
    settle(&mut rt);
    assert!(
        matches!(&rt.state.comments["home"],Comments::Ready(v) if v.last().unwrap().id=="saved-comment")
    );
    assert!(rt.find("toast-region").is_none());
}

#[test]
fn restart_to_update_checkpoints_edits_and_releases_the_next_launch() {
    let key = "update-relaunch";
    {
        let mut rt = runtime();
        rt.state.worker = Some(writer(AWAY, key));
        rt.state.set_checked("h-t2", true);
        wait_offline(rt.state.worker.as_ref().unwrap());
        rt.update(|s, tx| s.restart(tx));
        assert!(rt.state.confirm_exit.is_none());
    }
    let (api, log) = mock(vec![(200, "{}".into())]);
    let w = writer(&api, key);
    wait_for_idle(&w);
    assert_eq!(log.lock().unwrap().len(), 1);
}

#[test]
fn an_unreadable_file_cannot_leave_later_changes_pointing_at_a_missing_block() {
    let key = "read-failure-anchor";
    {
        let w = writer(AWAY, key);
        w.set_closing(true);
        // Dispatch and acknowledge both local read failures before the user
        // has time to submit the following paragraph or undo the attachment.
        w.send(upload_job("local-1", "anchor", Err("No such file")));
        wait_for_idle(&w);
        w.send(upload_job("local-2", "local-1", Err("Permission denied")));
        wait_for_idle(&w);
        let mut next = append("local-3", "page", "After the files");
        if let Job::Append { at, .. } = &mut next {
            *at = notion::Place::After("local-2".into());
        }
        w.send(next);
        w.send(Job::Delete {
            block: "local-1".into(),
        });
        w.send(Job::RestoreBlock {
            id: "local-2".into(),
        });
    }
    let (api, requests) = mock(vec![
        placed("after-files"),
        (200, "{}".into()),
        (200, "{}".into()),
    ]);
    let w = writer(&api, key);
    wait_for_idle(&w);
    let log = requests.lock().unwrap();
    let body: serde_json::Value = serde_json::from_str(log[0].split_once('\n').unwrap().1).unwrap();
    assert_eq!(body["position"]["after_block"]["id"], "anchor");
    assert_eq!(log.len(), 1);
}

#[test]
fn verified_reconnection_survives_close_before_retry_without_another_prompt() {
    let key = "reconnect-between-launches";
    let (api, requests) = mock(vec![(401, "{}".into()), (200, "{}".into())]);
    {
        let mut s = App::demo();
        s.sync = Sync::Ready;
        s.set_workspace(Some("verified-id".into()));
        s.worker = Some(writer(&api, key));
        s.set_checked("h-t2", true);
        let failed = wait_for_done(s.worker.as_ref().unwrap());
        s.apply(failed, 1.);
        assert!(s.needs_reconnect());
        s.accept_connection(
            "replacement".into(),
            notion::Me {
                first_name: None,
                workspace_name: "Restored".into(),
                workspace_id: "verified-id".into(),
            },
            2.,
            |_, _| Ok(()),
        );
        assert!(!s.needs_reconnect());
        assert_eq!(s.notice.as_ref().unwrap().entries().len(), 1);
        assert!(s.prepare_exit());
    }
    let mut s = App::demo();
    s.sync = Sync::Ready;
    let w = Worker::at_workspace(&api, "verified-id");
    assert!(w.paused());
    let events = w.take();
    s.worker = Some(w);
    for done in events {
        s.apply(done, 3.);
    }
    assert!(s.unsaved());
    assert!(!s.needs_reconnect());
    assert_eq!(requests.lock().unwrap().len(), 1);
    s.retry_save();
    wait_for_idle(s.worker.as_ref().unwrap());
    assert!(s.prepare_exit());
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0], requests[1]);
}

#[test]
fn the_close_and_quit_hooks_share_one_checkpoint() {
    let key = "once-at-exit";
    let mut rt = runtime();
    rt.state.worker = Some(writer(AWAY, key));
    rt.state.set_checked("h-t2", true);
    wait_offline(rt.state.worker.as_ref().unwrap());
    rt.update(|s, tx| {
        assert_eq!(s.request_close(tx), rune::CloseResponse::Close);
        let path = Worker::queue_path(key);
        let marker = path.join("next.tmp");
        assert!(path.join("pending").exists());
        std::fs::create_dir(&marker).unwrap();
        on_close(s, tx);
        assert!(s.save_problem.is_none());
        assert!(s.prepare_exit());
        std::fs::remove_dir(marker).unwrap();
    });
    drop(rt);
    let (api, requests) = mock(vec![(200, "{}".into())]);
    let w = writer(&api, key);
    wait_for_idle(&w);
    assert_eq!(requests.lock().unwrap().len(), 1);
}

#[test]
fn offline_restoration_has_one_quiet_status_and_does_not_hide_access_errors() {
    let key = "offline-status";
    {
        let mut rt = runtime();
        rt.state.worker = Some(writer(AWAY, key));
        rt.state.set_checked("h-t2", true);
        wait_offline(rt.state.worker.as_ref().unwrap());
        close(&mut rt);
    }
    let mut rt = runtime();
    rt.state.worker = Some(writer(AWAY, key));
    wait_offline(rt.state.worker.as_ref().unwrap());
    settle(&mut rt);
    rt.update(|s, tx| {
        let error = "Couldn't reach Notion. Check your connection.".to_string();
        s.apply(Done::SyncFailed(error.clone()), tx.clock());
        s.apply(Done::OpenFailed { seq: s.seq, error }, tx.clock());
    });
    settle(&mut rt);
    assert!(rt.find("offline-note").is_some());
    assert!(rt.find("toast-region").is_none());
    assert!(todo_checked(&rt, "h-t2"));
    rt.update(|s, tx| {
        s.apply(
            Done::OpenFailed {
                seq: s.seq,
                error: "Access denied".into(),
            },
            tx.clock(),
        )
    });
    settle(&mut rt);
    assert!(!rt.state.offline);
    assert!(rt.find("toast-region").is_some());
    assert!(
        rt.accessibility_json()
            .to_string()
            .contains("Access denied")
    );
}
