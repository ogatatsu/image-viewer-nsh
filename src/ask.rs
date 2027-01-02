//! What the app says and asks in dialogs of their own.
use nsh_core::prelude::*;

/// Says something that has no other answer than to close it.
pub async fn tell(title: impl Into<SharedString>, about: impl Into<SharedString>) {
    let _ = nsh_base::alert_dialog()
        .title(title)
        .description(about)
        .cancel("ok", "閉じる")
        .close_on_escape(true)
        .show()
        .await;
}
/// Asks before something that loses or stops something: whether to go on.
/// `no` and `yes` are the buttons.
pub async fn confirm(
    title: impl Into<SharedString>,
    about: impl Into<SharedString>,
    no: &'static str,
    yes: &'static str,
) -> bool {
    let answer = nsh_base::alert_dialog()
        .title(title)
        .description(about)
        .cancel("no", no)
        .destructive("yes", yes)
        .close_on_escape(true)
        .show()
        .await;
    answer.is_ok_and(|a| a.action.as_deref() == Some("yes"))
}
