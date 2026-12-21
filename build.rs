// 动态链接 vcpkg 的 DLL 时，把 DLL 复制到 exe 旁边，运行时不用改 PATH。
// Windows 加载 DLL 会先查 exe 所在目录：
//   target/<profile>/       -> rhumb.exe
//   target/<profile>/deps/  -> cargo test 生成的测试程序
use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=VCPKG_ROOT");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let Some(root) = env::var_os("VCPKG_ROOT") else {
        println!("cargo:warning=build.rs：未设置 VCPKG_ROOT，跳过复制 DLL（请通过 dev/release 任务构建）");
        return;
    };
    let bin = PathBuf::from(root).join("bin");
    println!("cargo:rerun-if-changed={}", bin.display());
    let Ok(entries) = fs::read_dir(&bin) else {
        println!("cargo:warning=找不到 DLL 目录：{}", bin.display());
        return;
    };

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let Some(profile_dir) = out_dir
        .ancestors()
        .find(|p| p.file_name().is_some_and(|n| n == "build"))
        .and_then(|p| p.parent())
    else {
        println!(
            "cargo:warning=build.rs：无法从 OUT_DIR 推断输出目录：{}",
            out_dir.display()
        );
        return;
    };
    let dests = [profile_dir.to_path_buf(), profile_dir.join("deps")];

    println!(
        "cargo:warning=build.rs：从 {} 复制 DLL 到 {}",
        bin.display(),
        profile_dir.display()
    );
    for entry in entries.flatten() {
        let path = entry.path();
        let is_dll = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("dll"));
        if !is_dll {
            continue;
        }
        for dest in &dests {
            let _ = fs::create_dir_all(dest);
            if let Err(e) = fs::copy(&path, dest.join(entry.file_name())) {
                println!("cargo:warning=复制 {} 失败：{e}", path.display());
            }
        }
    }
}
