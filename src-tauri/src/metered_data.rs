pub fn allow_metered_data(value: Option<&str>) -> bool {
    value == Some("true")
}

#[cfg(any(target_os = "android", test))]
pub fn should_run_heavy_work(is_android: bool, is_metered: bool, allow_metered: bool) -> bool {
    !is_android || !is_metered || allow_metered
}

pub fn should_run_background_heavy_work(app: &tauri::AppHandle) -> bool {
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;

        let state = app.state::<crate::commands::AppState>();
        let allow_metered = state
            .with_db(|db| Ok(db.get_allow_metered_data().unwrap_or(false)))
            .unwrap_or(false);
        let is_metered = app
            .try_state::<tauri_plugin_webfetch::WebFetch<tauri::Wry>>()
            .and_then(|webfetch| webfetch.is_active_network_metered().ok())
            .unwrap_or(true);
        should_run_heavy_work(true, is_metered, allow_metered)
    }

    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{allow_metered_data, should_run_heavy_work};

    #[test]
    fn metered_network_skips_heavy_work_when_not_allowed() {
        assert!(!should_run_heavy_work(true, true, false));
    }

    #[test]
    fn metered_network_runs_heavy_work_when_allowed() {
        assert!(should_run_heavy_work(true, true, true));
    }

    #[test]
    fn unmetered_network_runs_heavy_work_when_not_allowed() {
        assert!(should_run_heavy_work(true, false, false));
    }

    #[test]
    fn desktop_always_runs_heavy_work() {
        assert!(should_run_heavy_work(false, true, false));
    }

    #[test]
    fn missing_preference_defaults_to_disallowing_metered_data() {
        assert!(!allow_metered_data(None));
        assert!(!allow_metered_data(Some("false")));
        assert!(allow_metered_data(Some("true")));
    }
}
