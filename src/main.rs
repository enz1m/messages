mod about;
mod app;
#[cfg(feature = "center")]
mod center;
mod desktop_search;
mod persistence;
mod platform;
mod view;

use enzui_iced_widgets::app_shell::{ShellLayout, enz_window_settings};

fn main() -> iced::Result {
    #[cfg(feature = "center")]
    let mut background = false;
    #[cfg(feature = "center")]
    for flag in std::env::args().skip(1) {
        if flag == "--export-agent-manifest" {
            use std::io::Write;
            let bytes = enzui_iced_agent::center::installed::manifest(
                &center::registry(),
                center::metadata(),
            )
            .expect("valid Messages tool catalog");
            std::io::stdout().write_all(&bytes).expect("write catalog");
            return Ok(());
        }
        if flag == "--agent-background" {
            background = true;
        }
    }
    // Attachment rows draw icon-theme artwork; find the theme off the UI thread.
    enzui_iced_widgets::file_icon::prewarm_icon_theme();
    let mut settings = enz_window_settings(ShellLayout::FloatingTitlebarSidebar);
    settings.exit_on_close_request = false;
    use enzui_iced_widgets::single_instance::{InstanceStart, SingleInstance};
    let path = persistence::state_path();
    let app_id = if std::env::var_os("MESSAGES_STATE_DIR").is_some() {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        path.hash(&mut hash);
        format!("dev.enzim.Messages.Sandbox.s{:x}", hash.finish())
    } else {
        "dev.enzim.Messages".to_owned()
    };
    settings = enzui_iced_widgets::app_shell::DesktopApplicationIdentity::new(app_id.clone())
        .expect("valid Messages application identity")
        .apply_to_window_settings(settings);
    let instance = match SingleInstance::start(&app_id) {
        InstanceStart::Forwarded => return Ok(()),
        InstanceStart::Owner(instance, intent) => {
            // `sms:` links it was started with open once the phone's texts are in
            if let enzui_iced_core::activation::ApplicationIntent::Open(links) = intent {
                app::launch_links(links);
            }
            instance
        }
    };
    let _state_lock = match enzui_iced_core::atomic_state::StateLock::try_acquire(&path) {
        Ok(Some(lock)) => lock,
        Ok(None) => return Ok(()),
        Err(error) => {
            eprintln!("Messages could not lock its saved state: {error}");
            return Ok(());
        }
    };
    let mut instance = Some(instance);
    #[cfg(feature = "center")]
    let presented = if background {
        match center::run_background(instance.take().expect("owned instance")) {
            Ok(Some(app)) => Some(app),
            Ok(None) => return Ok(()),
            Err(error) => {
                eprintln!("enzim-messages: background mode: {error}");
                std::process::exit(1);
            }
        }
    } else {
        None
    };
    #[cfg(feature = "center")]
    let boot = std::sync::Mutex::new(Some((instance, presented)));
    #[cfg(not(feature = "center"))]
    let boot = std::sync::Mutex::new(instance);
    enzui_iced_widgets::app_setup::run_with_services(
        iced::application(
            move || {
                #[cfg(feature = "center")]
                {
                    let (inst, pres) = boot
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .take()
                        .unwrap_or((None, None));
                    if let Some(mut app) = pres {
                        app.stop_control = match app.instance.serve_lifecycle(
                            enzui_iced_core::activation::lifecycle::LifecycleCallers::installed(),
                        ) {
                            Ok(control) => control,
                            Err(error) => {
                                eprintln!("Messages could not serve lifecycle reporting: {error}");
                                None
                            }
                        };
                        app.publish_lifecycle();
                        let task = app.present_task();
                        return (app, task);
                    }
                    let (mut app, task) = app::App::new();
                    app.start_center();
                    if let Some(instance) = inst {
                        app.stop_control = match instance.serve_lifecycle(
                            enzui_iced_core::activation::lifecycle::LifecycleCallers::installed(),
                        ) {
                            Ok(control) => control,
                            Err(error) => {
                                eprintln!("Messages could not serve lifecycle reporting: {error}");
                                None
                            }
                        };
                        app.instance = instance;
                        app.serve_search();
                        app.publish_lifecycle();
                    }
                    (app, task)
                }
                #[cfg(not(feature = "center"))]
                {
                    let (mut app, task) = app::App::new();
                    if let Some(instance) = boot
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .take()
                    {
                        app.stop_control = match instance.serve_lifecycle(
                            enzui_iced_core::activation::lifecycle::LifecycleCallers::installed(),
                        ) {
                            Ok(control) => control,
                            Err(error) => {
                                eprintln!("Messages could not serve lifecycle reporting: {error}");
                                None
                            }
                        };
                        app.instance = instance;
                        app.serve_search();
                        app.publish_lifecycle();
                    }
                    (app, task)
                }
            },
            app::App::update,
            view::root,
        )
        .title(|_: &_| platform::localization::text("messages-messages"))
        .theme(app::App::theme)
        .subscription(app::App::subscription)
        .window(settings),
        enzui_iced_widgets::app_setup::AppServices::default()
            .localizer(platform::localization::localizer()),
    )
}
