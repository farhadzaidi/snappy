//! What the engine tells the user about the permission Snappy needs to move other apps'
//! windows, which only macOS asks for, as Accessibility. Every other platform's needs are
//! met without asking, so these show only where `Capabilities::needs_permission` is set.

/// The request for access was made; `feature` starts once it's granted.
pub(crate) fn access_requested(feature: &str) -> String {
    format!("Allow Snappy in Accessibility. {feature} will start automatically.")
}

/// The request for access couldn't be made, so the user grants it by hand.
pub(crate) const ACCESS_NOT_REQUESTED: &str = "Snappy couldn't ask for Accessibility. Click Open System Settings at the top of Snappy's window, then allow Snappy.";

/// Access was taken away, or never granted.
pub(crate) const ACCESS_OFF: &str = "Accessibility access is off. Snapping is paused.";

/// Hidden windows couldn't be brought back at launch, which access may be the reason for.
pub(crate) const NOT_BROUGHT_BACK_CHECK_ACCESS: &str = "Some hidden windows couldn't be brought back. Check Accessibility, then quit and reopen Snappy to retry.";
