fn main() {
    // sqlx::migrate! 在编译时嵌入迁移：新增迁移文件时必须重新编译，否则应用里跑的还是旧的迁移集合
    println!("cargo:rerun-if-changed=migrations");
    // Windows：tauri-build 只把 Common-Controls v6 清单打进 --bin（resource.lib），而 --lib 单测可执行文件
    // 也因 rfd（tauri-plugin-dialog）引用 TaskDialogIndirect 需要 v6，否则 cargo test 启动报 0xc0000139
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        println!(
            "cargo:rustc-link-arg=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
        );
    }
    tauri_build::build()
}
