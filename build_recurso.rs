// Recursos Windows (icono + VERSIONINFO) para los ejecutables de Forja.
// Lo incluyen `build.rs` (lsp, dap, rt) y `src/tools/forja-cli/build.rs`.

fn incrustar_recurso_windows() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let directorio = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let Some(raiz) = directorio
        .ancestors()
        .find(|p| p.join("forge.ico").exists())
        .map(|p| p.to_owned())
    else {
        println!("cargo:warning=forge.ico no encontrado. El .exe se generó sin ícono.");
        return;
    };
    let icono = raiz.join("forge.ico");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let bin = match std::env::var("CARGO_PKG_NAME").as_deref() {
        Ok("forja-cli") => "forja",
        Ok(otro) => otro,
        Err(_) => "forja",
    }
    .to_string();

    let mut res = winresource::WindowsResource::new();
    res.set_icon(icono.to_str().unwrap());
    res.set_language(0x0C0A); // Español (España)
    res.set("ProductName", "Forja");
    res.set("FileDescription", "Forja");
    res.set("CompanyName", "Forja Lang");
    res.set("LegalCopyright", "Copyright (c) Forja Lang. All rights reserved.");
    res.set("OriginalFilename", &format!("{bin}.exe"));
    res.set("InternalName", &bin);
    res.set("FileVersion", &version);
    res.set("ProductVersion", &version);

    if let Err(e) = res.compile() {
        println!("cargo:warning=No se pudo incrustar el ícono: {}", e);
    }
    println!("cargo:rerun-if-changed={}", icono.display());
    println!("cargo:rerun-if-changed={}", raiz.join("build_recurso.rs").display());
}
