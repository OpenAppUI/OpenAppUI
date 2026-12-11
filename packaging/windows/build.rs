// Binary-only Windows resources. Native Windows links must compile resources;
// non-Windows check-only cross checks explicitly opt in through their guarded script.
use std::{env,fs,path::PathBuf,process::Command};

fn main() {
    for key in ["OPENAPP_WINDOWS_CHECK_ONLY","OPENAPP_RC"] {
        println!("cargo:rerun-if-env-changed={key}");
    }
    let root=PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo manifest dir"));
    let assets=root.join("../../packaging/windows");
    for name in ["build.rs","openapp.manifest","openapp.ico"] {
        println!("cargo:rerun-if-changed={}",assets.join(name).display());
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    if env::var("CARGO_CFG_TARGET_OS").as_deref()!=Ok("windows") {return;}
    let host=env::var("HOST").expect("Cargo HOST");
    if !host.contains("windows") {
        assert_eq!(env::var("OPENAPP_WINDOWS_CHECK_ONLY").as_deref(),Ok("1"),
            "Windows linking resources require a Windows host. Use scripts/win_cross_check.sh only for check/clippy.");
        println!("cargo:warning=Windows resources omitted for explicit non-Windows check-only shim; this is not a linked packaging result");
        return;
    }
    assert_eq!(env::var("CARGO_CFG_TARGET_ENV").as_deref(),Ok("msvc"),"Windows packaging supports the MSVC target");
    let out=PathBuf::from(env::var_os("OUT_DIR").expect("Cargo OUT_DIR"));
    fs::copy(assets.join("openapp.ico"),out.join("openapp.ico")).expect("copy existing OpenApp icon representation");
    let package=env::var("CARGO_PKG_NAME").expect("Cargo package name");
    assert!(package.bytes().all(|b|b.is_ascii_alphanumeric() || b==b'-'),"binary package name must be a resource-safe identifier");
    let version=env::var("CARGO_PKG_VERSION").expect("Cargo version");
    assert!(version.bytes().all(|b|b.is_ascii_alphanumeric() || b".-+".contains(&b)),"resource-safe Cargo version");
    let numbers=["MAJOR","MINOR","PATCH"].map(|part|env::var(format!("CARGO_PKG_VERSION_{part}")).expect("Cargo version component").parse::<u16>().expect("VERSIONINFO components must fit u16"));
    let fixed=format!("{},{},{},0",numbers[0],numbers[1],numbers[2]);
    let template=fs::read_to_string(assets.join("openapp.manifest")).expect("read manifest template");
    assert_eq!(template.matches("@ASSEMBLY_NAME@").count(),1,"one assembly-name placeholder required");
    assert_eq!(template.matches("@ASSEMBLY_VERSION@").count(),1,"one assembly-version placeholder required");
    let manifest=template.replace("@ASSEMBLY_NAME@",&format!("OpenApp.Examples.{package}"))
        .replace("@ASSEMBLY_VERSION@",&fixed.replace(',',"."));
    fs::write(out.join("openapp.manifest"),manifest).expect("write package manifest");
    let flags=if env::var("DEBUG").as_deref()==Ok("true") {1} else {0};
    let rc=format!(r#"#pragma code_page(65001)
LANGUAGE 9, 1
1 24 "openapp.manifest"
1 ICON "openapp.ico"
1 VERSIONINFO
FILEVERSION {fixed}
PRODUCTVERSION {fixed}
FILEFLAGSMASK 0x3fL
FILEFLAGS {flags}
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904b0"
  BEGIN
   VALUE "FileDescription", "OpenApp {package}\0"
   VALUE "FileVersion", "{version}\0"
   VALUE "InternalName", "{package}\0"
   VALUE "OriginalFilename", "{package}.exe\0"
   VALUE "ProductName", "OpenApp Examples\0"
   VALUE "ProductVersion", "{version}\0"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x0409, 1200
 END
END
"#);
    fs::write(out.join("openapp.rc"),rc).expect("write resource source");
    let compiler=env::var_os("OPENAPP_RC").unwrap_or_else(||"rc.exe".into());
    let status=Command::new(compiler).current_dir(&out).args(["/nologo","/fo","openapp.res","openapp.rc"]).status().expect("rc.exe unavailable: activate the Windows SDK or set OPENAPP_RC to its executable");
    assert!(status.success(),"Windows resource compiler failed: {status}");
    assert!(out.join("openapp.res").metadata().expect("resource compiler output").len()>0);
    // Scope both arguments to this binary. Library targets must not inherit resources.
    println!("cargo:rustc-link-arg-bin={package}={}",out.join("openapp.res").display());
    // The manifest is already RT_MANIFEST/1 in the resource; prevent linker regeneration.
    println!("cargo:rustc-link-arg-bin={package}=/MANIFEST:NO");
}
