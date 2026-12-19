use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let c_src = out_dir.join("qoa_impl.c");
    let obj = out_dir.join("qoa_impl.o");
    let lib = out_dir.join("libqoa_c.a");

    let qoa_h = PathBuf::from("../../third_party/qoa/qoa.h")
        .canonicalize()
        .expect("third_party/qoa missing: run scripts/fetch_upstream.sh first");

    // Also include zero-malloc buffer-to-buffer wrappers around `qoa_encode_header`/`qoa_encode_frame`
    // and `qoa_decode_header`/`qoa_decode_frame` so C is benchmarked without malloc/free overhead!
    let wrapper_c = format!(
        r#"#define QOA_IMPLEMENTATION
#define QOA_NO_STDIO
#include "{qoa_h}"

unsigned int qoa_c_encode_into_buf(const short *sample_data, qoa_desc *qoa, unsigned char *bytes) {{
    for (unsigned int c = 0; c < qoa->channels; c++) {{
        qoa->lms[c].weights[0] = 0;
        qoa->lms[c].weights[1] = 0;
        qoa->lms[c].weights[2] = -(1<<13);
        qoa->lms[c].weights[3] =  (1<<14);
        for (int i = 0; i < QOA_LMS_LEN; i++) {{
            qoa->lms[c].history[i] = 0;
        }}
    }}
    unsigned int p = qoa_encode_header(qoa, bytes);
    int frame_len = QOA_FRAME_LEN;
    for (unsigned int sample_index = 0; sample_index < qoa->samples; sample_index += frame_len) {{
        frame_len = qoa_clamp(QOA_FRAME_LEN, 0, qoa->samples - sample_index);
        const short *frame_samples = sample_data + sample_index * qoa->channels;
        unsigned int frame_size = qoa_encode_frame(frame_samples, qoa, frame_len, bytes + p);
        p += frame_size;
    }}
    return p;
}}

unsigned int qoa_c_decode_into_buf(const unsigned char *bytes, int size, qoa_desc *qoa, short *sample_data) {{
    unsigned int p = qoa_decode_header(bytes, size, qoa);
    if (!p) return 0;
    unsigned int sample_index = 0;
    unsigned int frame_len = 0;
    unsigned int frame_size = 0;
    do {{
        short *sample_ptr = sample_data + sample_index * qoa->channels;
        frame_size = qoa_decode_frame(bytes + p, size - p, qoa, sample_ptr, &frame_len);
        p += frame_size;
        sample_index += frame_len;
    }} while (frame_len == QOA_FRAME_LEN && sample_index < qoa->samples);
    qoa->samples = sample_index;
    return sample_index;
}}
"#,
        qoa_h = qoa_h.display()
    );

    fs::write(&c_src, wrapper_c).unwrap();

    let clang_bin = if PathBuf::from("/Library/Developer/CommandLineTools/usr/bin/clang").exists() {
        "/Library/Developer/CommandLineTools/usr/bin/clang"
    } else {
        "clang"
    };
    let ar_bin = if PathBuf::from("/Library/Developer/CommandLineTools/usr/bin/ar").exists() {
        "/Library/Developer/CommandLineTools/usr/bin/ar"
    } else {
        "ar"
    };

    let mut cmd = Command::new(clang_bin);
    cmd.args(["-O3", "-Wno-sign-compare"]);
    if PathBuf::from("/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk").exists() {
        cmd.args([
            "-isysroot",
            "/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk",
        ]);
    }
    let status = cmd
        .args([
            "-c",
            c_src.to_str().unwrap(),
            "-o",
            obj.to_str().unwrap(),
        ])
        .status()
        .expect("Failed invoking clang");
    assert!(status.success(), "clang failed compiling qoa.h");

    let ar_status = Command::new(ar_bin)
        .args(["rcs", lib.to_str().unwrap(), obj.to_str().unwrap()])
        .status()
        .expect("Failed invoking ar");
    assert!(ar_status.success(), "ar failed archiving libqoa_c.a");

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=qoa_c");
    println!("cargo:rerun-if-changed={}", qoa_h.display());
}
