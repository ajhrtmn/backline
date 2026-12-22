//! Builds Rubber Band from its own source (vendor/rubberband, with one
//! change: CHANGES-BACKLINE.md there)
//! as its single-file build does, but with KissFFT, which it ships (BSD):
//! up to twice as fast as its built-in FFT. On a Mac, Apple's own (vDSP).

fn main() {
    let rb = "vendor/rubberband";
    let kiss = format!("{rb}/src/ext/kissfft");

    let apple = std::env::var("CARGO_CFG_TARGET_VENDOR").as_deref() == Ok("apple");
    if apple {
        println!("cargo:rustc-link-lib=framework=Accelerate");
    } else {
        cc::Build::new()
            .opt_level(3)
            .warnings(false)
            .include(&kiss)
            .file(format!("{kiss}/kiss_fft.c"))
            .file(format!("{kiss}/kiss_fftr.c"))
            .compile("bl_kissfft");
    }

    let mut b = cc::Build::new();
    // Optimised in debug builds too: it's half the work of a tempo change.
    b.cpp(true)
        .std("c++14")
        .opt_level(3)
        .warnings(false)
        .flag_if_supported("/EHsc")
        .include(rb)
        .include(&kiss);
    for d in [
        "ALREADY_CONFIGURED",
        if apple { "HAVE_VDSP" } else { "HAVE_KISSFFT" },
        "USE_BQRESAMPLER",
        "NO_TIMING",
        "NO_THREADING",
        "NO_THREAD_CHECKS",
    ] {
        b.define(d, "1");
    }
    // Single precision, as the sound is: a fifth faster than double.
    b.define("PROCESS_SAMPLE_TYPE", "float");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        b.define("NOMINMAX", "1").define("_USE_MATH_DEFINES", "1");
    }
    b.file(format!("{rb}/single/RubberBandSingle.cpp"))
        .file("src/wrap.cpp")
        .compile("bl_rubberband");

    println!("cargo:rerun-if-changed=src/wrap.cpp");
    println!("cargo:rerun-if-changed={rb}");
}
