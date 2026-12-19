//! Generates the C++ side of the bridge and compiles its glue into this
//! static library. If BL_CXX_HEADER_DIR is set (CMake sets it), the generated
//! headers are also copied there as `bl/bridge.h` and `rust/cxx.h`, so the C++
//! app can include them from a fixed place.

use std::{env, fs, path::PathBuf};

fn main() {
    cxx_build::bridge("src/lib.rs")
        .std("c++17")
        .compile("bl_bridge_cxx");
    println!("cargo:rerun-if-changed=src/lib.rs");
    println!("cargo:rerun-if-env-changed=BL_CXX_HEADER_DIR");

    if let Ok(dir) = env::var("BL_CXX_HEADER_DIR") {
        let out = PathBuf::from(env::var("OUT_DIR").unwrap());
        let gen = out.join("cxxbridge");
        let dir = PathBuf::from(dir);
        fs::create_dir_all(dir.join("bl")).unwrap();
        fs::create_dir_all(dir.join("rust")).unwrap();
        let header = fs::read_to_string(gen.join("include/bl-bridge/src/lib.rs.h")).unwrap();
        fs::write(dir.join("bl/bridge.h"), header).unwrap();
        fs::copy(gen.join("include/rust/cxx.h"), dir.join("rust/cxx.h")).unwrap();
    }
}
