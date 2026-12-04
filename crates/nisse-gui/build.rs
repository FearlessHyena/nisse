fn main() {
    // Translations are .po files in lang/<language>/LC_MESSAGES/nisse-gui.po, built into the program.
    // Slint's own widgets follow the theme (Palette.color-scheme, set in app.slint).
    // Strings have no context, so that one text is translated once.
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        // pictures and fonts are stored in the program as they are (compressed) and decoded when first shown;
        // EmbedForSoftwareRenderer would store raw pixels and make the program much bigger
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles)
        .with_bundled_translations("lang")
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    println!("cargo:rerun-if-changed=lang");
    slint_build::compile_with_config("ui/app.slint", config).unwrap();
}
