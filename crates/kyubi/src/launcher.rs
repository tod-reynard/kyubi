// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tells a Linux desktop what kyubi's icon shows and whether it asks for
//! attention ([D832](../../../docs/architecture.md#decision-records)).
//!
//! It goes out as the `Update` signal of `com.canonical.Unity.LauncherEntry`
//! on the session bus, which Plasma's task manager and Dash to Dock read. A
//! desktop that does not know it hears nothing. The signal names the desktop
//! file and has the number and the wish for attention, and nothing else.
//!
//! A dock forgets the number when it starts again, as Dash to Dock does with
//! each unlocking of the screen, so it is told again when one takes the name
//! `com.canonical.Unity`, which both of them do.

use std::collections::HashMap;
use std::rc::Rc;

use futures_util::StreamExt as _;
use gpui::App;
use kyubi_ui::notify::DESKTOP_ID;
use kyubi_ui::taskbar::{Launcher, LauncherGlobal};
use tokio::sync::watch;
use zbus::zvariant::Value;
use zbus::{Connection, Message, fdo};

/// The signal's object path, which no reader looks at.
const PATH: &str = "/com/canonical/unity/launcherentry/1";
const INTERFACE: &str = "com.canonical.Unity.LauncherEntry";
/// The name a dock that reads the signal takes.
const READER: &str = "com.canonical.Unity";

/// Has the icon's changes told, on tokio, where zbus has its runtime. The
/// bus is not joined before there is something to show.
pub(crate) fn install(cx: &mut App) {
    let (now, changes) = watch::channel(Launcher::default());
    let _telling = gpui_tokio::Tokio::handle(cx).spawn(tell(changes));
    cx.set_global(LauncherGlobal(Rc::new(move |entry| {
        // The worker has gone where there is no session bus.
        let _told = now.send(entry);
    })));
}

/// Sends each change until kyubi quits or the bus is gone.
async fn tell(mut changes: watch::Receiver<Launcher>) -> zbus::Result<()> {
    if changes.changed().await.is_err() {
        return Ok(());
    }
    let bus = Connection::session().await?;
    let names = fdo::DBusProxy::new(&bus).await?;
    let mut readers = names
        .receive_name_owner_changed_with_args(&[(0, READER)])
        .await?;
    loop {
        let entry = *changes.borrow_and_update();
        bus.send(&update(entry)?).await?;
        tokio::select! {
            changed = changes.changed() => {
                if changed.is_err() {
                    return Ok(());
                }
            }
            reader = readers.next() => {
                if reader.is_none() {
                    return Ok(());
                }
            }
        }
    }
}

/// The signal for `entry`.
fn update(entry: Launcher) -> zbus::Result<Message> {
    let count = i64::try_from(entry.count).unwrap_or(i64::MAX);
    let shows = HashMap::from([
        ("count", Value::from(count)),
        ("count-visible", Value::from(count > 0)),
        ("urgent", Value::from(entry.urgent)),
    ]);
    Message::signal(PATH, INTERFACE, "Update")?
        .build(&(format!("application://{DESKTOP_ID}.desktop"), shows))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::time::Duration;

    use futures_util::StreamExt as _;
    use kyubi_ui::taskbar::Launcher;
    use tokio::sync::watch;
    use zbus::zvariant::OwnedValue;
    use zbus::{Connection, MatchRule, MessageStream, message};

    use super::{INTERFACE, READER, tell, update};

    /// The signal is the one Plasma and Dash to Dock read, by its types too,
    /// and holds nothing but the desktop file, the number and the wish for
    /// attention.
    #[test]
    fn the_signal_is_what_the_docks_read() {
        for (count, urgent, sent, visible) in [
            (0, false, 0, false),
            (3, true, 3, true),
            (u64::MAX, false, i64::MAX, true),
        ] {
            let message = update(Launcher { count, urgent }).expect("the signal is built");
            let header = message.header();
            let interface = header.interface().map(ToString::to_string);
            assert_eq!(
                interface.as_deref(),
                Some("com.canonical.Unity.LauncherEntry")
            );
            let member = header.member().map(ToString::to_string);
            assert_eq!(member.as_deref(), Some("Update"));
            assert_eq!(message.body().signature().to_string(), "(sa{sv})");
            let body = message.body();
            let (file, mut shows): (String, HashMap<String, OwnedValue>) =
                body.deserialize().expect("its body is a name and a map");
            assert_eq!(file, "application://kyubi.desktop");
            let mut take = |name: &str| shows.remove(name).expect("it is there");
            assert_eq!(i64::try_from(take("count")), Ok(sent));
            assert_eq!(bool::try_from(take("count-visible")), Ok(visible));
            assert_eq!(bool::try_from(take("urgent")), Ok(urgent));
            assert!(shows.is_empty(), "nothing else is told");
        }
    }
    /// Over a real bus: a listener hears each change, and the last one again
    /// when a dock starts.
    #[tokio::test]
    #[ignore = "needs a session bus of its own: run it under dbus-run-session"]
    async fn a_dock_that_starts_later_is_told_again() {
        let ears = Connection::session().await.expect("a session bus");
        let rule = MatchRule::builder()
            .msg_type(message::Type::Signal)
            .interface(INTERFACE)
            .expect("an interface")
            .build();
        let mut heard = MessageStream::for_match_rule(rule, &ears, None)
            .await
            .expect("the bus takes the rule");
        let mut next = async || {
            let message = tokio::time::timeout(Duration::from_secs(5), heard.next());
            let message = message.await.expect("in time").expect("the bus runs");
            let body = message.expect("a message").body();
            let (_, shows): (String, HashMap<String, OwnedValue>) =
                body.deserialize().expect("the signal's body");
            i64::try_from(&shows["count"]).expect("a number")
        };
        let (now, changes) = watch::channel(Launcher::default());
        let _telling = tokio::spawn(tell(changes));
        for count in [2, 5] {
            now.send_replace(Launcher {
                count,
                urgent: false,
            });
            assert_eq!(next().await, i64::try_from(count).expect("small"));
        }
        ears.request_name(READER).await.expect("the name is free");
        assert_eq!(next().await, 5);
    }
}
