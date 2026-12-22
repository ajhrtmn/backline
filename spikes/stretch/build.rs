fn main() {
    let common = |b: &mut cc::Build| {
        b.cpp(true).std("c++14").opt_level(3).warnings(false);
        b.flag_if_supported("/EHsc").define("NOMINMAX", None).define("_USE_MATH_DEFINES", None);
    };
    let mut b = cc::Build::new();
    common(&mut b);
    b.include("lib/rubberband").file("lib/rubberband/single/RubberBandSingle.cpp");
    // Which FFT: its own (or Apple's vDSP), or KissFFT, which it ships (BSD).
    println!("cargo:rerun-if-env-changed=SPIKE_FFT");
    if std::env::var("SPIKE_FFT").as_deref() == Ok("kiss") {
        let kiss = "lib/rubberband/src/ext/kissfft";
        for d in ["ALREADY_CONFIGURED", "HAVE_KISSFFT", "USE_BQRESAMPLER", "NO_TIMING", "NO_THREADING", "NO_THREAD_CHECKS"] {
            b.define(d, "1");
        }
        b.include(kiss);
        let mut k = cc::Build::new();
        k.opt_level(3).warnings(false).include(kiss);
        k.file(format!("{kiss}/kiss_fft.c")).file(format!("{kiss}/kiss_fftr.c")).compile("kissfft");
    }
    b.compile("rubberband");
    let mut b = cc::Build::new();
    common(&mut b);
    b.include("lib/rubberband").include("lib/signalsmith-stretch").include("lib/linear/include");
    b.file("src/wrap.cpp").compile("wrap");
    if std::env::var("CARGO_CFG_TARGET_VENDOR").as_deref() == Ok("apple") {
        println!("cargo:rustc-link-lib=framework=Accelerate");
    }
    println!("cargo:rerun-if-changed=src/wrap.cpp");
}
