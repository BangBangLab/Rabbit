use super::*;
use crate::app::{
    Cmd,
    jobs::{Completion, Message},
    preferences::Preferences,
};

#[test]
fn silent_notifications_filter_old_ignored_and_disabled_updates() {
    let mut app = Rabbit::build(Context::default(), false);
    let older: Preferences = serde_json::from_str("{}").unwrap();
    assert!(older.check_updates && older.ignored_update.is_none());
    assert!(app.updates.work.is_none() && app.overlays.dialog.is_none());
    app.updates.report.version = Some(current());
    assert!(!app.update_dot());
    let next = Version::new(current().major + 1, 0, 0);
    app.updates.report.version = Some(next.clone());
    assert!(app.update_dot() && app.overlays.dialog.is_none() && app.overlays.toast.is_none());
    app.prefs.ignored_update = Some(next.to_string());
    assert!(!app.update_dot());
    app.updates.report.version = Some(Version::new(next.major, 0, 1));
    assert!(app.update_dot());
    app.prefs.check_updates = false;
    assert!(!app.update_dot());
    let stored: Preferences =
        serde_json::from_slice(&serde_json::to_vec(&app.prefs).unwrap()).unwrap();
    assert!(!stored.check_updates && stored.ignored_update == Some(next.to_string()));
    app.apply(Cmd::Updates);
    assert!(matches!(app.overlays.dialog, Some(Dialog::Updates)));
}

#[test]
fn automatic_errors_never_create_a_dialog_or_change_documents() {
    let mut app = Rabbit::build(Context::default(), false);
    let before = app.tab().edit.revision;
    app.updates
        .start(&app.ctx, Task::Check { manual: false }, |_| {
            anyhow::bail!("offline")
        });
    let start = std::time::Instant::now();
    while app.updates.work.is_some() {
        assert!(start.elapsed().as_secs() < 5);
        app.poll_updates();
        std::thread::yield_now();
    }
    assert_eq!(app.updates.problem.as_deref(), Some("offline"));
    assert!(app.overlays.dialog.is_none() && app.overlays.toast.is_none() && !app.update_dot());
    assert_eq!(before, app.tab().edit.revision);
}

#[test]
fn cannot_install_while_any_document_is_unsaved_or_a_job_is_busy() {
    let mut app = Rabbit::build(Context::default(), false);
    assert!(app.can_install());
    app.tab_mut().edit.insert("未保存");
    app.apply(Cmd::New);
    assert!(!app.can_install());
    app.switch(0);
    app.tab_mut().edit.undo();
    assert!(app.can_install());
    app.jobs.simulate_file_start();
    assert!(!app.can_install());
}

#[test]
fn opting_out_skips_the_startup_worker_and_cancellation_discards_late_reports() {
    let mut app = Rabbit::build(Context::default(), false);
    app.interactive = true;
    app.prefs.check_updates = false;
    app.start_update_check();
    app.interactive = false;
    assert!(app.updates.work.is_none());
    let before = app.tab().edit.revision;
    app.updates
        .start(&app.ctx, Task::Check { manual: false }, |_| {
            Ok(Outcome::Checked(Report {
                version: Some(Version::new(current().major + 1, 0, 0)),
                ..Default::default()
            }))
        });
    app.updates.cancel();
    let start = std::time::Instant::now();
    while app.updates.work.is_some() {
        assert!(start.elapsed().as_secs() < 5);
        app.poll_updates();
        std::thread::yield_now();
    }
    assert!(app.updates.report.version.is_none() && app.overlays.dialog.is_none());
    assert_eq!(app.tab().edit.revision, before);
}

#[test]
fn auto_restart_pauses_for_unprotected_edits_and_cannot_survive_cancellation() {
    let mut app = Rabbit::build(Context::default(), false);
    app.updates.sample("9.9.9");
    app.prefs.recovery = false;
    app.tab_mut().edit.insert("保留这些修改");
    let finish = app.updates.sample_transfer();
    app.updates.restart = true;
    finish();
    app.interactive = true;
    app.poll_updates();
    assert!(app.updates.ready.is_some());
    assert!(!app.updates.restart && !app.exit && app.updates.exit_handoff.is_none());
    assert!(app.tab().edit.dirty());
    app.updates.ready = None;
    let finish = app.updates.sample_transfer();
    app.updates.restart = true;
    app.updates.cancel();
    finish();
    app.poll_updates();
    assert!(!app.updates.restart && app.updates.ready.is_none());
    assert!(
        app.tab()
            .edit
            .buf
            .full_text()
            .unwrap()
            .starts_with("保留这些修改")
    );
}

#[test]
fn a_background_update_waits_for_active_file_tasks_and_protected_drafts() {
    let mut app = Rabbit::build(Context::default(), false);
    app.updates.sample("9.9.9");
    let finish = app.updates.sample_transfer();
    app.updates.restart = true;
    finish();
    app.interactive = true;
    app.jobs.simulate_file_start();
    app.poll_updates();
    assert!(app.updates.awaiting_drafts());
    assert!(!app.exit && app.updates.work.is_none());
    app.jobs
        .sender()
        .send(Message::Done(Completion::BatchFinished(Ok(()))))
        .unwrap();
    assert!(app.jobs.next_message().is_some());
    app.overlays.dialog = Some(Dialog::Help);
    app.poll_updates();
    assert!(app.updates.awaiting_drafts());
    app.overlays.dialog = None;
    app.tab_mut().edit.insert("在下载期间编辑");
    app.poll_updates();
    assert!(app.updates.awaiting_drafts());
    app.updates.cancel();
    assert!(!app.updates.restart && !app.exit);
}

#[test]
fn waiting_for_drafts_only_offers_cancellation() {
    use eframe::egui::Shape;
    let ctx = Context::default();
    let mut app = Rabbit::build(ctx.clone(), false);
    app.updates.sample("9.9.9");
    let finish = app.updates.sample_transfer();
    app.updates.restart = true;
    finish();
    app.apply(Cmd::Updates);
    let mut out = ctx.run_ui(Default::default(), |ui| app.frame(ui));
    for _ in 0..2 {
        out = ctx.run_ui(Default::default(), |ui| app.frame(ui));
    }
    assert!(app.updates.awaiting_drafts());
    let visible = |text: &str| {
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == text))
    };
    assert!(visible("取消更新"));
    assert!(!visible("忽略这个版本") && !visible("安装并重启"));
}

#[test]
fn store_installations_never_start_the_standalone_updater() {
    use crate::app::settings::Page;
    use eframe::egui::Shape;
    let ctx = Context::default();
    let mut app = Rabbit::build(ctx.clone(), false);
    app.updates.channel = Channel::Store;
    app.updates.sample("9.9.9");
    assert!(!app.update_dot());
    app.updates.start(&ctx, Task::Check { manual: true }, |_| {
        panic!("Store updates cannot spawn a direct download")
    });
    assert!(app.updates.work.is_none());
    app.apply(Cmd::AutoUpdates);
    assert!(app.prefs.check_updates);
    app.apply(Cmd::Updates);
    assert!(app.overlays.dialog.is_none());
    app.overlays.dialog = Some(Dialog::Settings(Page::Application));
    for _ in 0..2 {
        let _ = ctx.run_ui(Default::default(), |ui| app.frame(ui));
    }
    let out = ctx.run_ui(Default::default(), |ui| app.frame(ui));
    let visible = |text: &str| {
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == text))
    };
    assert!(visible("在 Microsoft Store 中检查更新"));
    assert!(!visible("每天自动检查更新") && !visible("检查更新…"));
}
