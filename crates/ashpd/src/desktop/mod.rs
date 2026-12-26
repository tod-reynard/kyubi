mod handle_token;
pub(crate) mod request;
mod session;
#[cfg_attr(docsrs, doc(cfg(feature = "backend")))]
#[cfg(feature = "backend")]
pub use self::handle_token::HandleToken;
#[cfg(not(feature = "backend"))]
pub(crate) use self::handle_token::HandleToken;
pub use self::{
    request::{Request, Response, ResponseError, ResponseType},
    session::{CreateSessionOptions, Session, SessionPortal},
};
#[cfg(any(feature = "screenshot", feature = "settings"))]
mod color;
#[cfg_attr(docsrs, doc(cfg(any(feature = "screenshot", feature = "settings",))))]
#[cfg(any(feature = "screenshot", feature = "settings",))]
pub use color::Color;

/// Open/save file(s) chooser.
#[cfg_attr(docsrs, doc(cfg(feature = "file_chooser")))]
#[cfg(feature = "file_chooser")]
pub mod file_chooser;
/// Inhibit the session from being restarted or the user from logging out.
#[cfg_attr(docsrs, doc(cfg(feature = "inhibit")))]
#[cfg(feature = "inhibit")]
pub mod inhibit;
#[cfg_attr(docsrs, doc(cfg(feature = "open_uri")))]
#[cfg(feature = "open_uri")]
pub mod open_uri;
/// Read & listen to system settings changes.
#[cfg_attr(docsrs, doc(cfg(feature = "settings")))]
#[cfg(feature = "settings")]
pub mod settings;
#[cfg_attr(feature = "glib", derive(glib::Enum))]
#[cfg_attr(feature = "glib", enum_type(name = "AshpdPersistMode"))]
#[derive(
    Default,
    serde_repr::Deserialize_repr,
    serde_repr::Serialize_repr,
    PartialEq,
    Eq,
    Debug,
    Copy,
    Clone,
    zbus::zvariant::Type,
)]
#[cfg_attr(
    docsrs,
    doc(cfg(any(
        feature = "screencast",
        feature = "remote_desktop",
        feature = "input_capture"
    )))
)]
#[cfg(any(
    feature = "screencast",
    feature = "remote_desktop",
    feature = "input_capture"
))]
#[doc(alias = "XdpPersistMode")]
#[repr(u32)]
/// Persistence mode for a screencast, remote desktop, or input capture session.
pub enum PersistMode {
    #[doc(alias = "XDP_PERSIST_MODE_NONE")]
    #[default]
    /// Do not persist.
    DoNot = 0,
    #[doc(alias = "XDP_PERSIST_MODE_TRANSIENT")]
    /// Persist while the application is running.
    Application = 1,
    #[doc(alias = "XDP_PERSIST_MODE_PERSISTENT")]
    /// Persist until explicitly revoked.
    ExplicitlyRevoked = 2,
}
