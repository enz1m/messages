use enzui_iced_core::localization::{CatalogBuilder, Localizer, preferred_locales};

pub fn localizer() -> Localizer {
    let mut catalog = CatalogBuilder::new();
    for (locale, resource) in [
        ("en-US", include_str!("../../assets/locales/en-US.ftl")),
        ("ar", include_str!("../../assets/locales/ar.ftl")),
        ("de", include_str!("../../assets/locales/de.ftl")),
        ("es", include_str!("../../assets/locales/es.ftl")),
        ("fr", include_str!("../../assets/locales/fr.ftl")),
        ("hu", include_str!("../../assets/locales/hu.ftl")),
        ("it", include_str!("../../assets/locales/it.ftl")),
        ("nl", include_str!("../../assets/locales/nl.ftl")),
        ("pl", include_str!("../../assets/locales/pl.ftl")),
        ("pt-BR", include_str!("../../assets/locales/pt-BR.ftl")),
        ("sv", include_str!("../../assets/locales/sv.ftl")),
    ] {
        catalog
            .add_resource(locale, resource)
            .expect("valid bundled Messages catalog");
    }
    Localizer::new(
        catalog.build(),
        preferred_locales(),
        "en-US".parse().expect("valid fallback locale"),
    )
}
