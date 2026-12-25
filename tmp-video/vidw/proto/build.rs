fn main() {
    let inc = std::env::var("FF_INCLUDE").expect("FF_INCLUDE");
    let lib = std::env::var("FF_LIB").expect("FF_LIB");
    let mut b = cc::Build::new();
    b.file("c/ff.c").include(&inc).warnings(false).opt_level(2);
    if std::env::var_os("CARGO_FEATURE_MPV").is_some() {
        b.file("c/mpvplay.c").include(std::env::var("MPV_INCLUDE").expect("MPV_INCLUDE"));
    }
    b.compile("shim");
    println!("cargo:rustc-link-search=native={lib}");
    let st = if std::env::var_os("FF_STATIC").is_some() { "static=" } else { "" };
    if std::env::var_os("CARGO_FEATURE_MPV").is_some() {
        println!("cargo:rustc-link-search=native={}", std::env::var("MPV_LIB").expect("MPV_LIB"));
        println!("cargo:rustc-link-lib={}", std::env::var("MPV_NAME").unwrap_or("mpv".into()));
    }
    for l in ["avformat", "avcodec", "swscale", "swresample", "avutil"] {
        println!("cargo:rustc-link-lib={st}{l}");
    }
    if !st.is_empty() {
        let more = std::env::var("FF_MORE").unwrap_or("dav1d z m".into());
        for l in more.split_whitespace() { println!("cargo:rustc-link-lib={l}"); }
    }
    println!("cargo:rerun-if-changed=c");
}
