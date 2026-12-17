use std::env;

fn main() {
    println!("cargo::rerun-if-changed=src/subdiv.cpp");
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++17")
        .include(env::var_os("DEP_OPENSUBDIV_INCLUDE").unwrap())
        .define("_USE_MATH_DEFINES", None)
        .define("NOMINMAX", None);
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        build.flag("/EHsc");
    }
    if env::var("DEP_OPENSUBDIV_NDEBUG").unwrap() == "1" {
        build.define("NDEBUG", None);
    }
    build.file("src/subdiv.cpp").compile("mw_subdiv");
}
