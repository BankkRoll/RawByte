//! The main window and what it refuses to do.

use tauri::{
    AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
    webview::NewWindowResponse, window::Color,
};

use crate::appearance::{self, Appearance, Theme};

/// The background token of each theme. The native window shows it until the interface draws.
const DARK: Color = Color(10, 10, 10, 255);
const LIGHT: Color = Color(255, 255, 255, 255);

/// Opens the main window in the saved theme.
pub(crate) fn open_main(app: &AppHandle) -> tauri::Result<()> {
    let appearance = appearance::load(app);
    let dev_url = if cfg!(debug_assertions) {
        app.config().build.dev_url.clone()
    } else {
        None
    };

    // SECURITY: The interface is one bundled page. A link, a script or a dropped file must not
    // replace it, open another window or write a download.
    let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
        .title("Rawbyte")
        .inner_size(1440.0, 900.0)
        .min_inner_size(960.0, 600.0)
        .center()
        .visible(false)
        .initialization_script(first_paint_script(appearance)?)
        .disable_drag_drop_handler()
        .on_navigation(move |url| is_own_page(url, dev_url.as_ref()))
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .on_download(|_, _| false)
        .build()?;
    dress(&window, appearance)?;
    let app = app.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            // The question about running work needs the window behind it.
            api.prevent_close();
            crate::engine::leave(&app);
        }
    });
    window.show()
}

/// Gives every open window the theme.
pub(crate) fn apply(app: &AppHandle, appearance: Appearance) -> tauri::Result<()> {
    app.webview_windows()
        .values()
        .try_for_each(|window| dress(window, appearance))
}

fn dress(window: &WebviewWindow, appearance: Appearance) -> tauri::Result<()> {
    window.set_theme(match appearance.theme {
        Theme::Dark => Some(tauri::Theme::Dark),
        Theme::Light => Some(tauri::Theme::Light),
        Theme::System => None,
    })?;
    let is_light = match appearance.theme {
        Theme::Dark => false,
        Theme::Light => true,
        Theme::System => window.theme()? == tauri::Theme::Light,
    };
    window.set_background_color(Some(if is_light { LIGHT } else { DARK }))
}

/// Hands the saved appearance to the page before any of its own scripts run.
fn first_paint_script(appearance: Appearance) -> tauri::Result<String> {
    let value = serde_json::to_string(&appearance)?;
    Ok(format!(
        "Object.defineProperty(globalThis, '__RAWBYTE_APPEARANCE__', {{ value: Object.freeze({value}) }});"
    ))
}

/// Whether a page belongs to the bundled interface, or to the development server when there is one.
fn is_own_page(url: &Url, dev_url: Option<&Url>) -> bool {
    let is_bundled = match url.scheme() {
        "tauri" => url.host_str() == Some("localhost"),
        // COMPAT: Windows serves the bundle under a reserved host name instead of a scheme.
        "http" => {
            cfg!(windows) && url.host_str() == Some("tauri.localhost") && url.port().is_none()
        }
        _ => false,
    };
    is_bundled || dev_url.is_some_and(|dev| dev.origin() == url.origin())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use tauri::Url;

    use super::{first_paint_script, is_own_page};
    use crate::appearance::Appearance;

    fn allows(url: &str, dev: Option<&str>) -> bool {
        let dev = dev.map(|dev| Url::parse(dev).unwrap());
        is_own_page(&Url::parse(url).unwrap(), dev.as_ref())
    }

    #[test]
    fn stays_on_the_bundled_page() {
        assert!(allows("tauri://localhost/index.html", None));
        assert_eq!(allows("http://tauri.localhost/", None), cfg!(windows));
        for url in [
            "https://example.com/",
            "http://localhost/",
            "http://127.0.0.1:5173/",
            "http://tauri.localhost:8080/",
            "http://tauri.localhost.example.com/",
            "http://tauri.localhost@example.com/",
            "https://tauri.localhost/",
            "tauri://example.com/",
            "file:///C:/Windows/win.ini",
            "data:text/html,x",
            "javascript:alert(1)",
            "about:blank",
        ] {
            assert!(!allows(url, None), "allowed {url}");
        }
    }

    #[test]
    fn allows_only_the_exact_development_server() {
        let dev = Some("http://127.0.0.1:5173");
        assert!(allows("http://127.0.0.1:5173/index.html", dev));
        assert!(!allows("http://127.0.0.1:5174/", dev));
        assert!(!allows("https://127.0.0.1:5173/", dev));
        assert!(!allows("http://localhost:5173/", dev));
    }

    #[test]
    fn passes_plain_data_to_the_page() {
        let script = first_paint_script(Appearance::default()).unwrap();
        assert!(script.contains(r#"{"theme":"dark","density":"compact"}"#));
    }

    #[test]
    fn grants_the_window_only_what_it_calls() {
        let capability: Value =
            serde_json::from_str(include_str!("../capabilities/main.json")).unwrap();
        assert_eq!(capability["windows"], json!(["main"]));
        assert_eq!(capability.get("remote"), None);
        assert_eq!(
            capability["permissions"],
            json!([
                "allow-engine-call",
                "allow-engine-cancel",
                "allow-engine-forecast",
                "allow-engine-retry",
                "allow-engine-state",
                "allow-open-page",
                "allow-quit-answer",
                "allow-save-appearance",
                "core:event:allow-listen",
                "core:event:allow-unlisten"
            ])
        );
        let config: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(config["app"]["security"]["capabilities"], json!(["main"]));
        assert_eq!(config["app"]["windows"], json!([]));
    }

    #[test]
    fn keeps_scripts_strict() {
        let config: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let security = &config["app"]["security"];
        assert_eq!(security["csp"]["default-src"], "'self'");
        assert_eq!(security["csp"]["script-src"], "'self'");
        assert_eq!(
            security["dangerousDisableAssetCspModification"],
            json!(["style-src"])
        );
        let policy = security["csp"].to_string();
        for forbidden in ["unsafe-eval", "https:", "*"] {
            assert!(!policy.contains(forbidden), "{forbidden} in {policy}");
        }
    }
}
