//! The focused field via AT-SPI, the accessibility bus of GNOME, KDE and the
//! toolkits, the same on X11 and Wayland.
//!
//! GTK and Qt apps are on it whenever the desktop has accessibility on, and
//! Chromium ones when a screen reader runs or they are started with
//! `--force-renderer-accessibility`.

use std::time::Duration;

use ashpd::zbus;
use zbus::names::OwnedBusName;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};
use zbus::Connection;

use super::MAX_CHARS;

const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const TEXT: &str = "org.a11y.atspi.Text";

/// Bits of an object's state set, and a role, from `atspi-constants.h`.
const ACTIVE: u64 = 1 << 1;
const FOCUSED: u64 = 1 << 12;
const ROLE_PASSWORD_TEXT: u32 = 40;

/// The most objects asked for their state while looking for the focused one.
const MAX_VISITED: usize = 3_000;
/// Longest a search or a read waits for the other apps to answer.
const TIMEOUT: Duration = Duration::from_secs(2);

/// An object on the accessibility bus.
type Object = (OwnedBusName, OwnedObjectPath);

pub struct Field {
    bus: Connection,
    object: Object,
    /// Where reading starts: fixed, so that every read starts at the same word.
    start: i32,
}

impl Field {
    pub fn focused() -> Option<Self> {
        wait_for(find())
    }

    /// Its whole text; `None` once the field is gone.
    pub fn text(&self) -> Option<String> {
        wait_for(read(self))
    }
}

/// `None` when the apps do not answer in time, or not what was asked.
fn wait_for<T>(answer: impl std::future::Future<Output = zbus::Result<Option<T>>>) -> Option<T> {
    tauri::async_runtime::block_on(async { tokio::time::timeout(TIMEOUT, answer).await })
        .ok()?
        .ok()?
}

async fn find() -> zbus::Result<Option<Field>> {
    let session = Connection::session().await?;
    let address: String = session
        .call_method(
            Some("org.a11y.Bus"),
            "/org/a11y/bus",
            Some("org.a11y.Bus"),
            "GetAddress",
            &(),
        )
        .await?
        .body()
        .deserialize()?;
    let bus = zbus::connection::Builder::address(address.as_str())?
        .build()
        .await?;

    let desktop = (
        OwnedBusName::try_from("org.a11y.atspi.Registry")?,
        OwnedObjectPath::try_from("/org/a11y/atspi/accessible/root")?,
    );
    let mut left = Vec::new();
    for app in children(&bus, &desktop).await? {
        // An app that does not answer hides only itself.
        for window in children(&bus, &app).await.unwrap_or_default() {
            if state(&bus, &window).await.unwrap_or(0) & ACTIVE != 0 {
                left.push(window);
            }
        }
    }
    for _ in 0..MAX_VISITED {
        let Some(object) = left.pop() else { break };
        if state(&bus, &object).await.unwrap_or(0) & FOCUSED != 0 {
            let role: u32 = ask(&bus, &object, ACCESSIBLE, "GetRole", &()).await?;
            if role == ROLE_PASSWORD_TEXT {
                return Ok(None);
            }
            let start = long_text_start(&bus, &object).await?;
            return Ok(Some(Field { bus, object, start }));
        }
        left.extend(children(&bus, &object).await.unwrap_or_default());
    }
    Ok(None)
}

/// [`MAX_CHARS`] before the end of a text longer than that.
async fn long_text_start(bus: &Connection, object: &Object) -> zbus::Result<i32> {
    let length: OwnedValue = ask(
        bus,
        object,
        "org.freedesktop.DBus.Properties",
        "Get",
        &(TEXT, "CharacterCount"),
    )
    .await?;
    Ok((i32::try_from(length)? - MAX_CHARS).max(0))
}

async fn read(field: &Field) -> zbus::Result<Option<String>> {
    let span = (field.start, -1_i32);
    ask(&field.bus, &field.object, TEXT, "GetText", &span)
        .await
        .map(Some)
}

async fn children(bus: &Connection, object: &Object) -> zbus::Result<Vec<Object>> {
    ask(bus, object, ACCESSIBLE, "GetChildren", &()).await
}

async fn state(bus: &Connection, object: &Object) -> zbus::Result<u64> {
    let words: Vec<u32> = ask(bus, object, ACCESSIBLE, "GetState", &()).await?;
    Ok(words
        .iter()
        .take(2)
        .rev()
        .fold(0, |all, &word| all << 32 | u64::from(word)))
}

async fn ask<B, R>(
    bus: &Connection,
    (name, path): &Object,
    interface: &str,
    method: &str,
    body: &B,
) -> zbus::Result<R>
where
    B: serde::Serialize + zbus::zvariant::DynamicType + Sync,
    R: serde::de::DeserializeOwned + zbus::zvariant::Type,
{
    bus.call_method(Some(name), path, Some(interface), method, body)
        .await?
        .body()
        .deserialize()
}
