fn main() {
    // Translations are .po files in lang/<language>/LC_MESSAGES/nisse-gui.po, built into the program.
    // Strings have no context, so that one text is translated once.
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent-dark".into())
        .with_bundled_translations("lang")
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    println!("cargo:rerun-if-changed=lang");
    slint_build::compile_with_config("ui/app.slint", config).unwrap();
}
