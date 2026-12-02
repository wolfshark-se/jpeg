// Builds jpegli (third_party/jpegli submodule) with CMake for the current target,
// then the C ABI shim with cc. Host builds back `cargo test`; wasm32-unknown-emscripten
// builds use the Emscripten CMake toolchain (emcc must be on PATH).
use std::{env, path::PathBuf, process::Command};

fn run(cmd: &mut Command) {
    let status = cmd.status().unwrap_or_else(|e| panic!("failed to run {cmd:?}: {e}"));
    assert!(status.success(), "{cmd:?} failed with {status}");
}

fn emscripten_toolchain() -> PathBuf {
    let out = Command::new("em-config").arg("EMSCRIPTEN_ROOT").output().expect("em-config not found; activate emsdk");
    let root = String::from_utf8(out.stdout).unwrap();
    PathBuf::from(root.trim()).join("cmake/Modules/Platform/Emscripten.cmake")
}

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let src = manifest.join("../third_party/jpegli");
    let build = PathBuf::from(env::var("OUT_DIR").unwrap()).join("jpegli");
    let emscripten = env::var("CARGO_CFG_TARGET_OS").unwrap() == "emscripten";
    println!("cargo:rerun-if-changed=src/jpegli_shim.cc");
    println!("cargo:rerun-if-changed=../third_party/jpegli/lib");
    assert!(
        src.join("third_party/highway/CMakeLists.txt").exists(),
        "jpegli submodules missing; see README (Build and test)"
    );

    let flags = if emscripten { "-msimd128 -fwasm-exceptions" } else { "" };
    let mut configure = Command::new("cmake");
    configure
        .arg("-S")
        .arg(&src)
        .arg("-B")
        .arg(&build)
        .args(["-G", "Ninja", "-DCMAKE_BUILD_TYPE=Release", "-DBUILD_SHARED_LIBS=OFF", "-DBUILD_TESTING=OFF"])
        .args(["-DCMAKE_POSITION_INDEPENDENT_CODE=ON", "-Wno-dev", "--no-warn-unused-cli"])
        .args([
            "-DJPEGLI_ENABLE_TOOLS=OFF",
            "-DJPEGLI_ENABLE_DEVTOOLS=OFF",
            "-DJPEGLI_ENABLE_BENCHMARK=OFF",
            "-DJPEGLI_ENABLE_DOXYGEN=OFF",
            "-DJPEGLI_ENABLE_MANPAGES=OFF",
            "-DJPEGLI_ENABLE_JNI=OFF",
            "-DJPEGLI_ENABLE_SJPEG=OFF",
            "-DJPEGLI_ENABLE_OPENEXR=OFF",
            "-DJPEGLI_ENABLE_SKCMS=OFF",
            "-DJPEGLI_ENABLE_FUZZERS=OFF",
            "-DJPEGLI_ENABLE_JPEGLI_LIBJPEG=OFF",
            "-DJPEGLI_ENABLE_WASM_THREADS=OFF",
            "-DJPEGLI_BUNDLE_LIBPNG=OFF",
        ])
        .arg(format!("-DCMAKE_C_FLAGS={flags}"))
        .arg(format!("-DCMAKE_CXX_FLAGS={flags}"));
    if emscripten {
        configure.arg(format!("-DCMAKE_TOOLCHAIN_FILE={}", emscripten_toolchain().display()));
    }
    run(&mut configure);
    run(Command::new("cmake").arg("--build").arg(&build).args(["--target", "jpegli-static", "hwy"]));

    let mut cc = cc::Build::new();
    cc.cpp(true)
        .std("c++17")
        .file("src/jpegli_shim.cc")
        .include(&src)
        .include(build.join("lib/include/jpegli"));
    if emscripten {
        cc.flag("-msimd128").flag("-fwasm-exceptions");
    }
    cc.compile("jpegli_shim");

    println!("cargo:rustc-link-search=native={}", build.join("lib").display());
    println!("cargo:rustc-link-search=native={}", build.join("third_party/highway").display());
    println!("cargo:rustc-link-lib=static=jpegli-static");
    println!("cargo:rustc-link-lib=static=hwy");
    if emscripten {
        // rustc links through emcc, which omits libc++ unless told otherwise
        println!("cargo:rustc-link-arg=-sDEFAULT_TO_CXX");
    }
}
