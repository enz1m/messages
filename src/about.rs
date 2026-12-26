use enzui_iced_widgets::about_dialog::AppAbout;

pub(crate) const INFO: AppAbout = AppAbout {
    name: "Messages",
    icon: include_bytes!("../assets/dev.enzim.Messages.svg"),
    description: "Chat with contacts across messaging services.",
    version: env!("CARGO_PKG_VERSION"),
    license: env!("CARGO_PKG_LICENSE"),
    repository: env!("CARGO_PKG_REPOSITORY"),
};
