//! Keep AMSpace's own windows and automatic focus out of system confirmations.
//! Only application identity and window metadata are used, never dialog content.
use objc2_foundation::{NSString, ns_string};

const AGENT_COUNT: usize = 18;
fn agents() -> [(&'static NSString, &'static str); AGENT_COUNT] {
    [
        (
            ns_string!("coreautha"),
            "com.apple.LocalAuthentication.UIAgent",
        ),
        (ns_string!("SecurityAgent"), "com.apple.SecurityAgent"),
        (
            ns_string!("authorizationhost"),
            "com.apple.authorizationhost",
        ),
        (
            ns_string!("AuthorizationPromptService"),
            "com.apple.tcc.AuthorizationPromptService",
        ),
        (
            ns_string!("LocalAuthenticationRemoteService"),
            "com.apple.LocalAuthenticationRemoteService",
        ),
        (
            ns_string!("AKAuthorizationRemoteViewService"),
            "com.apple.AuthKitUI.AKAuthorizationRemoteViewService",
        ),
        (
            ns_string!("AuthKitUIMacService"),
            "com.apple.authkit.AuthKitHeadlessUIHelper",
        ),
        (
            ns_string!("AMSUIAuthenticationViewService_macOS"),
            "com.apple.AMSUIAuthenticationViewService",
        ),
        (
            ns_string!("AMSUIPaymentViewService_macOS"),
            "com.apple.AMSUIPaymentViewService",
        ),
        (
            ns_string!("com.apple.AppStoreDaemon.StoreUIService"),
            "com.apple.AppStoreDaemon.StoreUIService",
        ),
        (ns_string!("NetAuthAgent"), "com.apple.NetAuthAgent"),
        (
            ns_string!("IOServiceAuthorizeAgent"),
            "com.apple.iokit.IOServiceAuthorizeAgent",
        ),
        (
            ns_string!("PlatformSSOUIAgent"),
            "com.apple.PlatformSSO.PlatformSSOUIAgent",
        ),
        (
            ns_string!("universalAccessAuthWarn"),
            "com.apple.accessibility.universalAccessAuthWarn",
        ),
        (
            ns_string!("ServicesPaymentAngel"),
            "com.apple.ServicesPaymentAngel",
        ),
        (
            ns_string!("EscrowSecurityAlert"),
            "com.apple.EscrowSecurityAlert",
        ),
        (
            ns_string!("StoreKitUIServiceMac"),
            "com.apple.StoreKit.UIService",
        ),
        (
            ns_string!("com.apple.PassKit.PaymentAuthorizationUIExtension"),
            "com.apple.PassKit.PaymentAuthorizationUIExtension",
        ),
    ]
}

// Cache the immutable executable names only. A PID or a window ID can be
// reused and must be corroborated again on the next compositor snapshot.
thread_local! {
    static AGENT_IDS: [(usize, &'static NSString, &'static str); AGENT_COUNT] = agents().map(|(name, id)| (name.len_utf16(), name, id));
}

pub(crate) fn agent(bundle: &str) -> bool {
    AGENT_IDS.with(|ids| ids.iter().any(|&(_, _, id)| bundle == id))
}

// Transient panels are never managed as ordinary windows. They do not all
// suspend the desktop: a persistent notification or progress HUD must coexist
// with normal work in the foreground application.
pub(crate) fn transient(bundle: &str) -> bool {
    matches!(
        bundle,
        "com.apple.archiveutility"
            | "com.apple.CoreServicesUIAgent"
            | "com.apple.coreservices.uiagent"
            | "com.apple.appkit.xpc.openAndSavePanelService"
            | "com.apple.SafariViewService"
            | "com.apple.UserNotificationCenter"
            | "com.apple.notificationcenterui"
            | "com.apple.CoreLocationAgent"
            | "com.apple.BluetoothUIService"
            | "com.apple.BluetoothUIServer"
            | "com.apple.UnmountAssistantAgent"
            | "com.apple.security.Keychain-Circle-Notification"
            | "com.apple.Installer-Progress"
            | "com.apple.PackageUIKit.Install-in-Progress"
            | "com.apple.coreservices.UASharedPasteboardProgressUI"
            | "com.apple.quicklook.ui.helper"
            | "com.apple.quicklook.QuickLookUIService"
            | "com.apple.ContactsUI.ContactPickerService"
            | "com.apple.PhotosViewService"
            | "com.apple.AVKit.RoutePickerViewService"
            | "com.apple.screencaptureui"
            | "com.apple.AppSSOAgent"
            | "com.apple.KerberosAgent"
            | "com.apple.AuthKitUI.AKAppSSOExtension"
    ) || agent(bundle)
}

// A purchase sheet can be embedded in the store's existing window. Its first
// frame must already be clear of the border panel, even before an AX event.
pub(crate) fn protected_host(bundle: &str) -> bool {
    bundle == "com.apple.AppStore" || transient(bundle)
}

pub(crate) fn agent_identifier(owner: &NSString) -> Option<&'static str> {
    let length = owner.len_utf16();
    AGENT_IDS.with(|ids| {
        ids.iter()
            .find_map(|&(len, name, id)| (len == length && name == owner).then_some(id))
    })
}

// Some XPC services have no NSRunningApplication. A known conflicting ID
// must never suspend the whole desktop based on an executable's name alone.
pub(crate) fn owner_matches(expected: &str, bundle: Option<&str>) -> bool {
    bundle.is_none_or(|id| id == expected)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn temporary_system_panels_leave_regular_apps_and_background_work_alone() {
        for id in [
            "com.apple.appkit.xpc.openAndSavePanelService",
            "com.apple.coreservices.uiagent",
            "com.apple.notificationcenterui",
            "com.apple.quicklook.QuickLookUIService",
            "com.apple.Installer-Progress",
            "com.apple.BluetoothUIService",
            "com.apple.PhotosViewService",
            "com.apple.CoreLocationAgent",
        ] {
            assert!(transient(id) && protected_host(id), "{id}");
            assert!(!agent(id), "{id}");
        }
        for id in [
            "com.apple.installer",
            "com.apple.finder",
            "com.apple.Photos",
            "com.apple.Preview",
            "com.apple.Safari",
            "com.apple.Passwords",
            "com.apple.systempreferences",
            "com.apple.unknown",
        ] {
            assert!(!protected_host(id), "{id}");
        }
    }

    #[test]
    fn authentication_matches_dedicated_agents_but_preserves_the_host_window() {
        for (name, id) in agents() {
            assert!(agent(id) && protected_host(id));
            assert_eq!(agent_identifier(name), Some(id));
            assert!(owner_matches(id, Some(id)));
            assert!(owner_matches(id, None));
            assert!(!owner_matches(id, Some("org.example.editor")));
        }
        assert!(protected_host("com.apple.AppStore"));
        assert!(!agent("com.apple.AppStore"));
        for id in [
            "com.apple.Safari",
            "com.apple.systempreferences",
            "org.example.AppStore",
        ] {
            assert!(!protected_host(id));
        }
        for name in [
            ns_string!("App Store"),
            ns_string!("Preview"),
            ns_string!("SecurityAgent copy"),
        ] {
            assert_eq!(agent_identifier(name), None);
        }
    }
}
