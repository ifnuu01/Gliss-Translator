use std::env;
use std::fs;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    tauri_build::build();

    // WinLibs MinGW-w64 (GCC 16+ / Binutils 2.44+) automatically appends `default-manifest.o`
    // via GCC's `*endfile:` spec, which collides with Tauri's embedded Common-Controls v6
    // application manifest (`ld.exe: .rsrc merge failure: multiple non-default manifests`).
    // Dropping `default-manifest.o` via a generated specs override keeps Tauri's manifest intact
    // (required for comctl32 v6 symbols) and eliminates the linker warning on GNU targets.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
    {
        let out_dir = PathBuf::from(env::var_os("OUT_DIR").ok_or("OUT_DIR not set")?);
        let specs_path = out_dir.join("no-default-manifest.specs");
        let specs = "*endfile:\n%{mdaz-ftz:crtfastmath.o%s;Ofast|ffast-math|funsafe-math-optimizations:%{!shared:%{!mno-daz-ftz:crtfastmath.o%s}}} %{fvtable-verify=none:%s;fvtable-verify=preinit:vtv_end.o%s;fvtable-verify=std:vtv_end.o%s} crtend.o%s\n";
        fs::write(&specs_path, specs)?;
        println!("cargo:rustc-link-arg-bins=-specs={}", specs_path.display());
    }

    Ok(())
}
