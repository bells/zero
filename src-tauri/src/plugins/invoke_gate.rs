use tauri::{ipc::Invoke, Runtime};

const PIN_LABEL_PREFIX: &str = "plugin-pin-";
const PINNED_IMAGE: bool = cfg!(all(target_os = "macos", feature = "screen-capture"));

fn plugin_command_allowed(command: &str, label: &str) -> bool {
    if label.starts_with(PIN_LABEL_PREFIX) {
        // A pinned-image window is a host surface, never a session: dragging
        // and closing are its whole command surface.
        return PINNED_IMAGE
            && matches!(command, "plugin_pin_close" | "plugin:window|start_dragging");
    }
    matches!(
        command,
        "plugin_session_ready" | "plugin_activation_complete" | "plugin_invoke" | "plugin_cancel"
    ) || cfg!(all(target_os = "macos", feature = "screen-capture")) && command == "plugin_upload"
}

/// Application commands are not protected by a capability allowlist by default.
/// Reserve plugin-* labels for the native session owner, including before ready.
pub fn gate<R: Runtime>(
    handler: impl Fn(Invoke<R>) -> bool + Send + Sync + 'static,
) -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    move |invoke| {
        if invoke.message.webview_ref().label().starts_with("plugin-")
            && !plugin_command_allowed(
                invoke.message.command(),
                invoke.message.webview_ref().label(),
            )
        {
            invoke.resolver.reject(super::protocol::PluginError {
                code: "caller.denied".into(),
                message: "Plugin windows cannot invoke host commands".into(),
                retryable: false,
            });
            return true;
        }
        handler(invoke)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn application_command_gate_is_deny_by_default() {
        for command in [
            "quit_app",
            "install_plugin_package",
            "set_plugin_enabled",
            "get_file_capabilities",
            "plugin:opener|open_url",
            "plugin:window|close",
            "plugin_pin_close",
            "plugin:window|start_dragging",
            "unknown",
        ] {
            assert!(!plugin_command_allowed(command, "plugin-session"));
        }
        assert!(plugin_command_allowed("plugin_invoke", "plugin-session"));
    }

    #[cfg(all(target_os = "macos", feature = "screen-capture"))]
    #[test]
    fn only_pinned_image_windows_may_drag_or_close() {
        let pin = "plugin-pin-0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        assert!(plugin_command_allowed("plugin_pin_close", pin));
        assert!(plugin_command_allowed("plugin:window|start_dragging", pin));
        for command in [
            "plugin_invoke",
            "plugin_upload",
            "plugin_session_ready",
            "plugin:window|close",
            "plugin:window|internal_toggle_maximize",
            "close_current_surface",
        ] {
            assert!(!plugin_command_allowed(command, pin), "{command}");
        }
        assert!(!plugin_command_allowed("plugin_pin_close", "main"));
    }
}
