use std::{env,path::PathBuf,process::Command};
fn main(){
    println!("cargo:rerun-if-changed=Rvisor.ico");
    println!("cargo:rerun-if-changed=Rvisor.rc");
    println!("cargo:rerun-if-changed=src/shell_bridge.cpp");
    if env::var("CARGO_CFG_TARGET_OS").as_deref()!=Ok("windows")||env::var("CARGO_CFG_TARGET_ENV").as_deref()!=Ok("msvc"){return}
    let out=PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR")).join("rvisor.res");
    let root=PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let status=Command::new("rc.exe").current_dir(&root).arg("/nologo").arg("/fo").arg(&out).arg("Rvisor.rc").status().expect("Abra una terminal x64 de Visual Studio Build Tools con Windows SDK (rc.exe).");
    assert!(status.success(),"No se pudo compilar el recurso de icono Rvisor");
    println!("cargo:rustc-link-arg-bin=rvisor={}",out.display());
    let object=out.with_file_name("shell_bridge.obj");
    let sdk=env::var_os("WindowsSdkDir").expect("Windows SDK");
    let version=env::var("WindowsSDKVersion").expect("Version de Windows SDK");
    let cppwinrt=PathBuf::from(sdk).join("Include").join(version.trim_end_matches(['\\','/'])).join("cppwinrt");
    let status=Command::new("cl.exe").current_dir(&root)
        .args(["/nologo","/c","/O2","/MT","/EHsc","/std:c++20","/permissive-","/utf-8"])
        .arg(format!("/I{}",cppwinrt.display()))
        .arg(format!("/Fo{}",object.display())).arg("src/shell_bridge.cpp")
        .status().expect("No se encontro cl.exe");
    assert!(status.success(),"No se pudo compilar el adaptador de servicios de Windows");
    println!("cargo:rustc-link-arg={}",object.display());
    for lib in ["windowsapp","runtimeobject","ole32","shell32","uuid","comdlg32","user32","gdi32"]{println!("cargo:rustc-link-lib={lib}");}
}
