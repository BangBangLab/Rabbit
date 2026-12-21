use super::*;
use crate::app::Cmd;

#[test]
fn notifications_and_check_preferences_are_user_controlled() {
    let mut h = Harness::new("正在写作");
    let marker = |h: &mut Harness| {
        let output = h.send(Modifiers::NONE, vec![]);
        output.shapes.iter().any(|shape|matches!(&shape.shape,Shape::Circle(c)
            if c.radius==3.8 && c.fill==Palette::new(false).error && c.center.y>h.size.y-70. && c.center.x<230.))
    };
    assert!(!marker(&mut h));
    h.app.updates.sample("1.2.3");
    assert!(marker(&mut h));
    assert!(h.app.overlays.dialog.is_none() && h.app.overlays.toast.is_none());
    h.click(pos2(202., 730.));
    h.click_label("应用与更新");
    h.click_label("检查更新…");
    assert!(matches!(h.app.overlays.dialog, Some(Dialog::Updates)));
    h.click_label("忽略这个版本");
    assert_eq!(h.app.prefs.ignored_update.as_deref(), Some("1.2.3"));
    h.click_label("关闭");
    assert!(!marker(&mut h));
    h.app.updates.sample("1.2.4");
    assert!(marker(&mut h));
    h.app.apply(Cmd::Updates);
    h.click_label("每天自动检查更新");
    assert!(!h.app.prefs.check_updates);
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.overlays.dialog.is_none() && !marker(&mut h));
    h.app.apply(Cmd::Updates);
    h.click_label("每天自动检查更新");
    h.click_label("忽略这个版本");
    h.click_label("恢复此版本提示");
    h.key(Key::Escape, Modifiers::NONE);
    assert!(marker(&mut h));
    assert_eq!(h.text(), "正在写作");
}

#[test]
fn installer_requires_a_fresh_click_away_from_cancel_and_download() {
    for size in [vec2(640., 420.), vec2(1220., 832.)] {
        let mut h = Harness::new("继续写作");
        h.size = size;
        h.app.updates.sample("1.2.3");
        h.app.apply(Cmd::Updates);
        let update = h.label_pos("更新并重启");
        let download = h.label_pos("仅下载");
        assert!(update.x > download.x && update.x < size.x);
        let finish = h.app.updates.sample_transfer();
        let cancel = h.label_pos("取消下载");
        let count = h.label_pos("37.0 / 80.0 MiB");
        let speed = h.label_pos("1.0 MiB/s");
        assert!(count.x > speed.x && speed.x > size.x / 2.);
        assert!((speed.y - count.y).abs() < 2.);
        finish();
        let install = h.label_pos("安装并重启");
        assert!(download.y - install.y > 90.);
        assert!(cancel.y - install.y > 90.);
        // The cursor has not moved since the transfer ended.
        h.click(cancel);
        assert!(h.app.overlays.dialog.is_none());
        assert!(!h.app.exit && !h.app.quitting);
        assert_eq!(h.text(), "继续写作");
    }
}
