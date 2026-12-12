//! Use the same controls and SQLite file as a local workspace user, under
//! a unique temporary directory and without any Notion client or vault.
use super::*;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn folder() -> PathBuf {
    std::env::temp_dir().join(format!("produktive-local-ui-{}", crate::local::new_id()))
}

fn signed_out() -> Runtime<App> {
    let mut rt = app(AppSpec {
        init: App::new,
        setup: None,
        ..spec()
    })
    .headless_runtime(SIZE, Env::new(false, 1.));
    rt.frame(0.);
    settle(&mut rt);
    rt
}

#[track_caller]
fn pump(rt: &mut Runtime<App>, goal: impl Fn(&App) -> bool) {
    // Let queued UI commands start before checking for an idle service.
    settle(rt);
    let start = Instant::now();
    while !goal(&rt.state) && start.elapsed() < Duration::from_secs(5) {
        rt.frame(1. / 60.);
        std::thread::sleep(Duration::from_millis(4));
    }
    assert!(
        goal(&rt.state),
        "sync {:?}, failure {:?}, notice {:?}",
        rt.state.sync,
        rt.state.save_problem,
        rt.state
            .notice
            .as_ref()
            .and_then(|n| n.front())
            .map(|m| &m.options.text)
    );
}

fn local_at(path: &std::path::Path) -> Runtime<App> {
    let mut rt = signed_out();
    let file = path.join("local.db");
    rt.update(move |s, _| s.open_local_at(file));
    pump(&mut rt, App::is_local);
    assert!(rt.state.worker.is_none());
    assert!(rt.state.token_source.is_none());
    rt
}

fn quit(rt: &mut Runtime<App>) {
    rt.update(|s, tx| {
        assert_eq!(
            s.request_quit(tx),
            rune::QuitResponse::Quit,
            "{:?}",
            s.save_problem
        );
        on_close(s, tx);
        assert!(s.confirm_exit.is_none());
    });
}

fn title(rt: &mut Runtime<App>, name: &str) {
    type_text(rt, name);
    press(rt, Key::Enter, false);
    assert_eq!(rt.state.current_doc().unwrap().title, name);
}

#[test]
fn login_opens_empty_local_workspace_without_demo_or_notion() {
    let mut rt = signed_out();
    tap(&mut rt, "login-local");
    pump(&mut rt, App::is_local);
    assert!(rt.state.items.is_empty() && rt.state.docs.is_empty());
    assert!(rt.state.worker.is_none() && rt.state.token_source.is_none());
    assert_eq!(rt.state.workspace_name(), "Local workspace");
    assert_eq!(
        rt.state.prefs.get::<String>("workspace").as_deref(),
        Some(crate::local::ID)
    );
    assert!(rt.find("local-empty").is_some() && rt.find("connect-token").is_none());
    assert!(rt.find("local-new-page").is_some() && rt.find("local-new-database").is_some());
    assert!(!rt.state.local.as_ref().unwrap().cloud.enabled());
    tap(&mut rt, "local-new-page");
    title(&mut rt, "A private note");
    tap(&mut rt, "workspace");
    tap(&mut rt, "workspace-menu-item-ws-close-local");
    assert!(rt.find("login").is_some() && rt.state.docs.is_empty());
    assert!(rt.state.workspace.is_none());
    tap(&mut rt, "login-local");
    pump(&mut rt, App::is_local);
    assert_eq!(rt.state.current_doc().unwrap().title, "A private note");
    quit(&mut rt);
}

#[test]
fn text_comments_nested_pages_and_drafts_survive_local_reopen() {
    let dir = folder();
    let (parent, child) = {
        let mut rt = local_at(&dir);
        press(&mut rt, Key::Command('n'), true);
        title(&mut rt, "Journal");
        rt.update(|s, tx| {
            s.draft = TextEdit::new("[] Check me");
            s.append_draft(tx);
            s.comment_draft = TextEdit::new("Note to self");
            s.send_comment(tx.clock());
        });
        let id = rt.state.current_blocks_mut().unwrap()[0].id.clone();
        rt.state.set_checked(&id, true);
        let parent = rt.state.current.clone().unwrap();
        press(&mut rt, Key::Command('n'), true);
        title(&mut rt, "Today");
        let child = rt.state.current.clone().unwrap();
        rt.update(|s, tx| {
            s.draft = TextEdit::new("A local paragraph");
            s.append_draft(tx);
            s.draft = TextEdit::new("Private unsent draft");
        });
        quit(&mut rt);
        assert!(rt.state.notice.is_none());
        (parent, child)
    };
    let mut rt = local_at(&dir);
    assert_eq!(rt.state.items.len(), 2);
    assert_eq!(
        rt.state.item(&child).unwrap().parent,
        Parent::Page(parent.clone())
    );
    assert_eq!(rt.state.current.as_ref(), Some(&parent));
    assert_eq!(rt.state.comments.len(), 1);
    assert!(
        matches!(&rt.state.comments[&parent],Comments::Ready(v) if v.len()==1 && v[0].text.to_plain()=="Note to self")
    );
    let id = rt.state.current_blocks_mut().unwrap()[0].id.clone();
    assert!(matches!(
        rt.state.block(&id).map(|b| &b.kind),
        Some(BlockKind::Todo { checked: true, .. })
    ));
    tap(&mut rt, &format!("local-child-{child}"));
    assert_eq!(rt.state.draft.text, "Private unsent draft");
    assert!(export::page(rt.state.current_doc().unwrap()).contains("A local paragraph"));
    tap(&mut rt, "more");
    assert!(rt.find("page-menu-item-page-open").is_none());
    quit(&mut rt);
}

#[test]
fn local_database_rows_fields_and_views_survive_reopening() {
    let dir = folder();
    let db;
    let row;
    {
        let mut rt = local_at(&dir);
        tap(&mut rt, "local-new-database");
        title(&mut rt, "Projects");
        db = rt.state.current.clone().unwrap();
        tap(&mut rt, "db-new");
        title(&mut rt, "First");
        row = rt.state.current.clone().unwrap();
        rt.state
            .set_prop("Status", PropValue::Choose(Some("Done".into())), 0.);
        rt.state.navigate(&db, false);
        quit(&mut rt);
    }
    let mut rt = local_at(&dir);
    let Body::Database {
        columns,
        rows,
        views,
        ..
    } = &rt.state.docs[&db].body
    else {
        unreachable!()
    };
    assert_eq!(columns.len(), 3);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, row);
    assert_eq!(rows[0].title, "First");
    assert_eq!(rows[0].cells[1].text, "Done");
    assert_eq!(views.len(), 5);
    for id in views.iter().map(|v| v.id.clone()).collect::<Vec<_>>() {
        rt.state.select_view(&id);
        rt.update(|_, _| {});
        settle(&mut rt);
        assert_eq!(rt.state.db.view.as_ref(), Some(&id));
        assert!(!rt.state.view_loading);
    }
    quit(&mut rt);
}

#[test]
fn local_media_persists_without_the_source_and_exports_from_sqlite() {
    let dir = folder();
    let src = dir.join("sample.txt");
    let url;
    {
        let mut rt = local_at(&dir);
        tap(&mut rt, "local-new-page");
        title(&mut rt, "Attachments");
        std::fs::write(&src, b"content owned by the database").unwrap();
        rt.state.upload_files(std::slice::from_ref(&src), None, 0.);
        quit(&mut rt);
        let BlockKind::Link { url: href, .. } = &rt.state.current_blocks_mut().unwrap()[0].kind
        else {
            unreachable!()
        };
        url = href.clone();
        assert!(url.starts_with(crate::local::FILE_PREFIX));
    }
    std::fs::remove_file(src).unwrap();
    let mut rt = local_at(&dir);
    let dest = dir.join("export.txt");
    rt.update(move |s, tx| s.follow_link(&url, tx));
    rt.resolve_file_dialog(Some(dest.clone())).unwrap();
    pump(&mut rt, |_| dest.exists());
    assert_eq!(
        std::fs::read(dest).unwrap(),
        b"content owned by the database"
    );
    quit(&mut rt);
}

#[test]
fn trash_and_undo_persist_and_a_deleted_page_stays_deleted() {
    let dir = folder();
    let id;
    {
        let mut rt = local_at(&dir);
        tap(&mut rt, "local-new-page");
        title(&mut rt, "Undo this");
        id = rt.state.current.clone().unwrap();
        rt.state.ask_trash(&id);
        rt.state.trash(1.);
        assert!(rt.state.prepare_to_leave(2.));
        rt.state.undo_trash();
        quit(&mut rt);
    }
    {
        let mut rt = local_at(&dir);
        assert_eq!(rt.state.item(&id).unwrap().title, "Undo this");
        rt.state.ask_trash(&id);
        rt.state.trash(1.);
        quit(&mut rt);
    }
    let rt = local_at(&dir);
    assert!(rt.state.items.is_empty() && rt.find("local-empty").is_some());
}

#[test]
fn desktop_builds_include_native_file_dialogs() {
    // Headless folder answers work even without the desktop feature. This
    // constructor only exists when Rune actually includes the native backend.
    let _backend = rune::FileDialogs::native();
}

#[test]
fn cancelling_the_drive_picker_does_not_opt_in() {
    let mut rt = local_at(&folder());
    press(&mut rt, Key::Command(','), true);
    tap(&mut rt, "settings-nav-workspace");
    tap(&mut rt, "set-icloud");
    assert!(rt.file_dialog().is_some());
    rt.resolve_file_dialog(None).unwrap();
    settle(&mut rt);
    assert!(!rt.state.local.as_ref().unwrap().cloud.enabled());
    assert!(rt.state.save_problem.is_none());
    assert!(rt.find("toast-region").is_none());
    quit(&mut rt);
}

fn toggle_sync(rt: &mut Runtime<App>, folder: Option<&std::path::Path>) {
    press(rt, Key::Command(','), true);
    tap(rt, "settings-nav-workspace");
    rt.state.local.as_mut().unwrap().test_folder_provider();
    tap(rt, "set-icloud");
    if let Some(folder) = folder {
        assert!(rt.file_dialog().is_some());
        rt.resolve_file_dialog(Some(folder.to_owned())).unwrap();
        pump(rt, |s| {
            s.local
                .as_ref()
                .is_some_and(|l| l.cloud.enabled() && !l.cloud.busy() && l.cloud.error.is_none())
                && !s.unsaved()
        });
    } else {
        pump(rt, |s| {
            s.local.as_ref().is_some_and(|l| !l.cloud.enabled()) && !s.unsaved()
        });
    }
    tap(rt, "settings-done");
}

#[test]
fn the_drive_switch_exchanges_edits_and_stops_before_the_next_session() {
    let root = folder();
    let shared = root.join("shared");
    std::fs::create_dir_all(&shared).unwrap();
    let first = root.join("first");
    let second = root.join("second");
    let mut a = local_at(&first);
    let mut b = local_at(&second);
    tap(&mut a, "local-new-page");
    title(&mut a, "Private page");
    let id = a.state.current.clone().unwrap();
    a.update(|s, tx| {
        s.draft = TextEdit::new("One paragraph");
        s.append_draft(tx);
        s.draft = TextEdit::new("Draft stays private");
        s.comment_draft = TextEdit::new("Shared comment");
        s.send_comment(tx.clock());
    });
    assert!(a.state.prepare_to_leave(0.));
    assert!(std::fs::read_dir(&shared).unwrap().next().is_none());
    toggle_sync(&mut a, Some(&shared));
    toggle_sync(&mut b, Some(&shared));
    assert_eq!(b.state.current.as_ref(), Some(&id));
    assert_eq!(b.state.current_doc().unwrap().title, "Private page");
    assert!(b.state.draft.text.is_empty());
    assert!(
        matches!(b.state.comments.get(&id),Some(Comments::Ready(v)) if v.len()==1 && v[0].text.to_plain()=="Shared comment")
    );
    assert!(export::page(b.state.current_doc().unwrap()).contains("One paragraph"));
    for entry in std::fs::read_dir(shared.join("Produktive"))
        .unwrap()
        .flatten()
    {
        let bytes = std::fs::read(entry.path()).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("Draft stays private"));
    }
    b.update(|s, _| s.rename_page(&s.current.clone().unwrap(), "Synced title".into()));
    pump(&mut b, |s| !s.unsaved());
    b.update(|s, _| s.reload());
    pump(&mut b, |s| !s.local.as_ref().unwrap().cloud.busy());
    a.update(|s, _| s.reload());
    pump(&mut a, |s| {
        s.current_doc().is_some_and(|d| d.title == "Synced title")
    });
    assert_eq!(a.state.draft.text, "Draft stays private");
    toggle_sync(&mut a, None);
    a.state.rename_page(&id, "Just on A".into());
    quit(&mut a);
    drop(a);
    let a = local_at(&first);
    assert!(!a.state.local.as_ref().unwrap().cloud.enabled());
    assert_eq!(a.state.current_doc().unwrap().title, "Just on A");
    b.update(|s, _| s.reload());
    pump(&mut b, |s| !s.local.as_ref().unwrap().cloud.busy());
    assert_eq!(b.state.current_doc().unwrap().title, "Synced title");
    quit(&mut b);
    drop(b);
    let b = local_at(&second);
    assert!(b.state.local.as_ref().unwrap().cloud.enabled());
    assert_eq!(b.state.current_doc().unwrap().title, "Synced title");
}

#[test]
fn local_cover_is_stored_as_a_database_attachment() {
    let dir = folder();
    let mut rt = local_at(&dir);
    tap(&mut rt, "local-new-page");
    title(&mut rt, "Cover");
    let source = dir.join("art.png");
    std::fs::write(&source, include_bytes!("../../packaging/icon.png")).unwrap();
    tap(&mut rt, "add-cover");
    rt.resolve_file_dialog(Some(source.clone())).unwrap();
    pump(&mut rt, |s| {
        s.current_doc().is_some_and(|d| d.cover.is_some()) && !s.unsaved()
    });
    let url = rt.state.current_doc().unwrap().cover.clone().unwrap();
    assert!(url.starts_with(crate::local::FILE_PREFIX));
    quit(&mut rt);
    drop(rt);
    std::fs::remove_file(source).unwrap();
    let mut rt = local_at(&dir);
    assert_eq!(rt.state.current_doc().unwrap().cover.as_ref(), Some(&url));
    let out = dir.join("saved.png");
    rt.update(move |s, tx| s.follow_link(&url, tx));
    rt.resolve_file_dialog(Some(out.clone())).unwrap();
    pump(&mut rt, |_| out.exists());
    assert_eq!(
        std::fs::read(out).unwrap(),
        include_bytes!("../../packaging/icon.png")
    );
}

#[test]
fn a_valid_folder_stays_connected_while_media_is_downloading() {
    let root = folder();
    let share = root.join("cloud");
    std::fs::create_dir_all(&share).unwrap();
    let mut a = local_at(&root.join("a"));
    tap(&mut a, "local-new-page");
    title(&mut a, "Shared files");
    let file = root.join("note.txt");
    std::fs::write(&file, b"workspace attachment").unwrap();
    a.state.upload_files(&[file], None, 0.);
    assert!(a.state.prepare_to_leave(0.));
    toggle_sync(&mut a, Some(&share));
    quit(&mut a);
    drop(a);
    let path = std::fs::read_dir(share.join("Produktive"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|s| s == "produktivemedia"))
        .unwrap();
    let waiting = root.join("downloading");
    std::fs::rename(&path, &waiting).unwrap();

    let mut b = local_at(&root.join("b"));
    b.state.local.as_mut().unwrap().test_folder_provider();
    press(&mut b, Key::Command(','), true);
    tap(&mut b, "settings-nav-workspace");
    tap(&mut b, "set-icloud");
    b.resolve_file_dialog(Some(share)).unwrap();
    pump(&mut b, |s| {
        s.local.as_ref().unwrap().cloud.error.is_some() && !s.unsaved()
    });
    assert!(b.state.local.as_ref().unwrap().cloud.enabled());
    assert!(b.state.items.is_empty(), "a partial page should not appear");
    assert!(b.state.save_problem.is_none());
    std::fs::rename(&waiting, &path).unwrap();
    tap(&mut b, "drive-sync-now");
    pump(&mut b, |s| {
        s.current_doc().is_some_and(|d| d.title == "Shared files") && !s.unsaved()
    });
    assert!(b.state.local.as_ref().unwrap().cloud.error.is_none());
    quit(&mut b);
}
