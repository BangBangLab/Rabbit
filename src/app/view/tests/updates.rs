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
    assert!(h.app.dialog.is_none() && h.app.toast.is_none());
    h.click(pos2(202., 730.));
    h.click_label("检查更新…");
    assert!(matches!(h.app.dialog, Some(Dialog::Updates)));
    h.click_label("忽略这个版本");
    assert_eq!(h.app.prefs.ignored_update.as_deref(), Some("1.2.3"));
    h.click_label("关闭");
    assert!(!marker(&mut h));
    h.app.updates.sample("1.2.4");
    assert!(marker(&mut h));
    h.app.apply(Cmd::Updates);
    h.click_label("每天首次启动时自动检查更新");
    assert!(!h.app.prefs.check_updates);
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.dialog.is_none() && !marker(&mut h));
    h.app.apply(Cmd::Updates);
    h.click_label("每天首次启动时自动检查更新");
    h.click_label("忽略这个版本");
    h.click_label("恢复此版本提示");
    h.key(Key::Escape, Modifiers::NONE);
    assert!(marker(&mut h));
    assert_eq!(h.text(), "正在写作");
}
