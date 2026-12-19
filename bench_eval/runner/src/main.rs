use std::ffi::{c_int, c_uint, c_void};
use std::hint::black_box;
use std::io::Cursor;
use std::slice;
use std::time::Instant;

use qoa_c_sys::{free, qoa_c_decode_into_buf, qoa_c_encode_into_buf, qoa_decode, QoaDescC};
use qoa_rattle::{
    decode_into as rattle_decode_into, encode_into as rattle_encode_into, qoa_div_verified,
    qoa_encoded_size, DecodeError as RattleDecodeError, EncodeError as RattleEncodeError,
    QoaDesc as RattleDesc, QoaLms as RattleLms,
};
use qoaudio::{decode_all as qoaudio_decode_all, encode_all as qoaudio_encode_all, QoaDesc as QoaudioDesc};

fn verify_cross_language_bugs_live() {
    println!("=== 1. Behaviour differences vs phoboslab/qoa (C) and qoaudio (Rust); see docs/EVALUATION.md ===");

    // -------------------------------------------------------------------------
    // Bug 1: Safe-Rust `qoaudio` v1.0.0 (`#![forbid(unsafe_code)]`) forgets `sample_rate <= 0xFF_FFFF`,
    // silently corrupting `num_channels` in bits 56..63 of the encoded frame header!
    // -------------------------------------------------------------------------
    let mono_pcm = vec![1000i16; 40];
    let bad_sr: u32 = 0x0200_AC44; // 33,598,532 Hz (> 24-bit max 16,777,215)
    let qoaudio_corrupted = qoaudio_encode_all(
        &mono_pcm,
        &QoaudioDesc {
            channels: 1,
            sample_rate: bad_sr,
            samples: 40,
        },
    )
    .expect("qoaudio accepted out-of-range 32-bit sample_rate!");
    let corrupted_header_channels = qoaudio_corrupted[8]; // byte 8 is frame 0 `num_channels`!
    assert_eq!(corrupted_header_channels, 3); // 1 | 2 == 3!

    let mut rattle_buf = vec![0u8; 128];
    let rattle_sr_res = rattle_encode_into(
        RattleDesc {
            channels: 1,
            samplerate: bad_sr,
            samples: 40,
        },
        &mono_pcm,
        &mut rattle_buf,
    );
    assert_eq!(rattle_sr_res, Err(RattleEncodeError::InvalidSampleRate));
    println!(
        "  [Diff 1] qoaudio with channels=1, sample_rate=0x0200AC44 (> 24 bits) writes frame header num_channels = {} | qoa_rattle: {:?}",
        corrupted_header_channels, rattle_sr_res
    );

    // -------------------------------------------------------------------------
    // Bug 2: Truncated Multi-Frame QOA File Silently Accepted by BOTH C `qoa.h` AND Safe-Rust `qoaudio`!
    // -------------------------------------------------------------------------
    let two_frame_samples = 6000usize; // Frame 0 = 5120 samples, Frame 1 = 880 samples
    let valid_pcm: Vec<i16> = (0..two_frame_samples)
        .map(|i| ((i as i32 * 97) % 20000 - 10000) as i16)
        .collect();
    let mut full_qoa = vec![0u8; qoa_encoded_size(two_frame_samples, 1)];
    rattle_encode_into(
        RattleDesc {
            channels: 1,
            samplerate: 44100,
            samples: two_frame_samples as u32,
        },
        &valid_pcm,
        &mut full_qoa,
    )
    .unwrap();
    // Truncate right after Frame 0 (`8` file hdr + `8 + 16 + 256*8 = 2072` frame 0 = `2080` bytes):
    let truncated_qoa = &full_qoa[..2080];

    let mut c_desc = QoaDescC::default();
    let c_ptr = unsafe {
        qoa_decode(
            truncated_qoa.as_ptr(),
            truncated_qoa.len() as c_int,
            &mut c_desc,
        )
    };
    assert!(!c_ptr.is_null() && c_desc.samples == 5120);
    unsafe { free(c_ptr as *mut c_void) };

    let rust_dec = qoaudio_decode_all(Cursor::new(truncated_qoa))
        .expect("qoaudio::decode_all silently accepted truncated multi-frame file!");
    assert_eq!(rust_dec.samples.len(), 5120);

    let mut rattle_pcm_out = vec![0i16; two_frame_samples];
    let rattle_trunc_res = rattle_decode_into(truncated_qoa, &mut rattle_pcm_out);
    assert_eq!(rattle_trunc_res, Err(RattleDecodeError::UnexpectedEof));
    println!(
        "  [Diff 2] Truncated 6000-sample file (frame 1 missing): C qoa_decode returns {} samples, qoaudio returns {} samples (lenient by design) | qoa_rattle: {:?}",
        c_desc.samples,
        rust_dec.samples.len(),
        rattle_trunc_res
    );

    // -------------------------------------------------------------------------
    // Bug 3: 32-Bit Signed Overflow UB / Full-Scale Polarity Inversion in `lms.predict()` & `qoa_div()`
    //        in BOTH C `qoa.h` AND Safe-Rust `qoaudio`!
    // -------------------------------------------------------------------------
    // Craft a 100% legal 1-sample mono QOA file where LMS `history = [-32768, -32768, 0, 0]`,
    // `weights = [-32768, -32768, 0, 0]`, and slice `sf = 0, qr0 = 0 (dequant = +1)`:
    // True mathematical dot-product: `((-32768)*(-32768) + (-32768)*(-32768)) >> 13 = 2^31 >> 13 = +262144`
    // -> `clamp_s16(+262144 + 1) = +32767`!
    // C `qoa.h` (32-bit `int` UB) & Rust `qoaudio` (`i32::wrapping_add`): `2^31` wraps to `-2147483648`
    // -> `(-2147483648 >> 13) = -262144` -> `clamp_s16(-262144 + 1) = -32768` (65,535-LSB FULL-SCALE POP!)
    let mut craft_lms_qoa = Vec::with_capacity(40);
    craft_lms_qoa.extend_from_slice(b"qoaf");
    craft_lms_qoa.extend_from_slice(&1u32.to_be_bytes()); // 1 sample
    let fhdr: u64 = (1u64 << 56) | (44100u64 << 32) | (1u64 << 16) | 32u64;
    craft_lms_qoa.extend_from_slice(&fhdr.to_be_bytes());
    let hist_bits: u64 = (0x8000u64 << 48) | (0x8000u64 << 32); // [-32768, -32768, 0, 0]
    let weight_bits: u64 = (0x8000u64 << 48) | (0x8000u64 << 32); // [-32768, -32768, 0, 0]
    craft_lms_qoa.extend_from_slice(&hist_bits.to_be_bytes());
    craft_lms_qoa.extend_from_slice(&weight_bits.to_be_bytes());
    craft_lms_qoa.extend_from_slice(&0u64.to_be_bytes()); // sf = 0, qr0 = 0 (+1)

    let mut c_lms_desc = QoaDescC::default();
    let c_lms_pcm_ptr = unsafe {
        qoa_decode(
            craft_lms_qoa.as_ptr(),
            craft_lms_qoa.len() as c_int,
            &mut c_lms_desc,
        )
    };
    let c_sample = unsafe { *c_lms_pcm_ptr };
    unsafe { free(c_lms_pcm_ptr as *mut c_void) };

    let rust_lms_sample = qoaudio_decode_all(Cursor::new(&craft_lms_qoa)).unwrap().samples[0];

    let mut rattle_lms_out = [0i16; 1];
    rattle_decode_into(&craft_lms_qoa, &mut rattle_lms_out).unwrap();
    let rattle_sample = rattle_lms_out[0];

    assert_eq!(c_sample, -32768);
    assert_eq!(rust_lms_sample, -32768);
    assert_eq!(rattle_sample, 32767);

    // Also check `qoa_div(32768, 0)` sign flip:
    let c_rust_div_32768 = (32768i32.wrapping_mul(65536).wrapping_add(1 << 15)) >> 16;
    assert_eq!(c_rust_div_32768, -32768);
    assert_eq!(qoa_div_verified(32768, 0), 32768);
    let _ = RattleLms::initial();
    println!(
        "  [Diff 3] Crafted LMS state [-32768,-32768,0,0] (32-bit overflow; UB in C): C decodes {}, qoaudio decodes {} | qoa_rattle (64-bit): +{}",
        c_sample, rust_lms_sample, rattle_sample
    );

    // -------------------------------------------------------------------------
    // Bug 4: C `qoa.h:496-503` 32-bit `unsigned int` `encoded_size` heap-malloc wrap-around
    // -------------------------------------------------------------------------
    let c_samples_wrap: u32 = 0xFFFF_FFFB; // 4,294,967,291: both `+ 5119` and `+ 19` wrap mod 2^32!
    let c_num_frames_u32 = c_samples_wrap.wrapping_add(5120 - 1) / 5120;
    let c_num_slices_u32 = c_samples_wrap.wrapping_add(20 - 1) / 20;
    let c_malloc_bytes = 8u32
        .wrapping_add(c_num_frames_u32.wrapping_mul(24))
        .wrapping_add(c_num_slices_u32.wrapping_mul(8));
    assert_eq!(c_malloc_bytes, 8); // allocates JUST 8 BYTES for 4.29 BILLION samples!
    println!(
        "  [Diff 4] C qoa_encode size arithmetic at samples = 0xFFFFFFFB (arithmetic only, not executed): QOA_MALLOC({}) bytes | qoa_rattle: rejected (samples > QOA_MAX_SAMPLES)",
        c_malloc_bytes
    );
}

struct AudioWorkload {
    name: &'static str,
    channels: u8,
    samplerate: u32,
    samples_per_ch: usize,
    pcm: Vec<i16>,
}

fn generate_audio_workloads() -> Vec<AudioWorkload> {
    // 1. 44.1 kHz Stereo Synth Polyphonic Chord + Bass Drum (3 sec = 132,300 samples/ch)
    let n1 = 132_300usize;
    let mut pcm1 = Vec::with_capacity(n1 * 2);
    for i in 0..n1 {
        let t = i as f64 / 44_100.0;
        let env = (1.0 - (t * 2.0).fract()).powi(2);
        let chord = (t * 261.63 * std::f64::consts::TAU).sin() * 0.30
            + (t * 329.63 * std::f64::consts::TAU).sin() * 0.25
            + (t * 392.00 * std::f64::consts::TAU).sin() * 0.25;
        let kick = (t * (55.0 + 90.0 * env) * std::f64::consts::TAU).sin() * 0.20 * env;
        let l = ((chord + kick) * 24_000.0).clamp(-32767.0, 32767.0) as i16;
        let r = ((chord * 0.92 - kick * 0.85) * 24_000.0).clamp(-32767.0, 32767.0) as i16;
        pcm1.push(l);
        pcm1.push(r);
    }

    // 2. 48 kHz Mono Vocal Formant Speech Simulation (4 sec = 192,000 samples/ch)
    let n2 = 192_000usize;
    let mut pcm2 = Vec::with_capacity(n2);
    for i in 0..n2 {
        let t = i as f64 / 48_000.0;
        let pitch = 135.0 + 25.0 * (t * 3.0).sin();
        let f1 = (t * pitch * std::f64::consts::TAU).sin() * 0.45;
        let f2 = (t * 730.0 * std::f64::consts::TAU).sin() * 0.25 * (t * 7.0).sin().abs();
        let f3 = (t * 1090.0 * std::f64::consts::TAU).sin() * 0.15;
        let syll = ((t * 4.5 * std::f64::consts::PI).sin().abs()).powf(0.6);
        pcm2.push(((f1 + f2 + f3) * syll * 22_000.0) as i16);
    }

    // 3. 48 kHz Stereo Karplus-Strong Plucked Acoustic Strings (3 sec = 144,000 samples/ch)
    let n3 = 144_000usize;
    let mut pcm3 = Vec::with_capacity(n3 * 2);
    let mut delay_l = [0.0f64; 196];
    let mut delay_r = [0.0f64; 147];
    let mut rng = 0x1234_5678_9ABC_DEF0u64;
    for i in 0..n3 {
        if i % 24_000 == 0 {
            for d in &mut delay_l {
                rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
                *d = ((rng >> 33) as f64 / (u32::MAX as f64 / 2.0)) - 0.5;
            }
            for d in &mut delay_r {
                rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
                *d = ((rng >> 33) as f64 / (u32::MAX as f64 / 2.0)) - 0.5;
            }
        }
        let il = i % delay_l.len();
        let nl = (il + 1) % delay_l.len();
        let sl = delay_l[il];
        delay_l[il] = 0.994 * 0.5 * (delay_l[il] + delay_l[nl]);

        let ir = i % delay_r.len();
        let nr = (ir + 1) % delay_r.len();
        let sr = delay_r[ir];
        delay_r[ir] = 0.993 * 0.5 * (delay_r[ir] + delay_r[nr]);

        pcm3.push((sl * 28_000.0).clamp(-32767.0, 32767.0) as i16);
        pcm3.push((sr * 28_000.0).clamp(-32767.0, 32767.0) as i16);
    }

    // 4. 48 kHz 6-Channel (5.1 Surround Cinema Mix, 1 sec = 48,000 samples/ch = 288,000 total samples)
    let n4 = 48_000usize;
    let mut pcm4 = Vec::with_capacity(n4 * 6);
    for i in 0..n4 {
        let t = i as f64 / 48_000.0;
        for ch in 0..6 {
            let freq = 110.0 * (1.0 + 0.5 * (ch as f64));
            let s = (t * freq * std::f64::consts::TAU).sin() * 18_000.0;
            pcm4.push(s as i16);
        }
    }

    // 5. Full-Scale Transient / Step Stress Signal (triggers `|residual| >= 32768` in C/qoaudio!)
    let n5 = 100_000usize;
    let mut pcm5 = Vec::with_capacity(n5);
    for i in 0..n5 {
        let s = if (i / 17) % 2 == 0 { 32767i16 } else { -32767i16 };
        pcm5.push(s);
    }

    vec![
        AudioWorkload {
            name: "1. Stereo Music 44.1kHz",
            channels: 2,
            samplerate: 44_100,
            samples_per_ch: n1,
            pcm: pcm1,
        },
        AudioWorkload {
            name: "2. Mono Speech 48kHz",
            channels: 1,
            samplerate: 48_000,
            samples_per_ch: n2,
            pcm: pcm2,
        },
        AudioWorkload {
            name: "3. Acoustic Pluck 48kHz",
            channels: 2,
            samplerate: 48_000,
            samples_per_ch: n3,
            pcm: pcm3,
        },
        AudioWorkload {
            name: "4. 5.1 Surround (6ch)",
            channels: 6,
            samplerate: 48_000,
            samples_per_ch: n4,
            pcm: pcm4,
        },
        AudioWorkload {
            name: "5. Full-Scale Transient",
            channels: 1,
            samplerate: 44_100,
            samples_per_ch: n5,
            pcm: pcm5,
        },
    ]
}

fn compute_snr_db(orig: &[i16], dec: &[i16]) -> f64 {
    assert_eq!(orig.len(), dec.len());
    let mut sig = 0.0f64;
    let mut err = 0.0f64;
    for (&a, &b) in orig.iter().zip(dec.iter()) {
        let af = a as f64;
        let ef = af - (b as f64);
        sig += af * af;
        err += ef * ef;
    }
    if err == 0.0 {
        999.0
    } else {
        10.0 * (sig / err).log10()
    }
}

fn bench_best_of_5<F: FnMut() -> usize>(iters: usize, mut f: F) -> f64 {
    for _ in 0..(iters / 5).max(2) {
        black_box(f());
    }
    let mut best = f64::MAX;
    for _ in 0..5 {
        let t0 = Instant::now();
        let mut acc = 0usize;
        for _ in 0..iters {
            acc = acc.wrapping_add(f());
        }
        black_box(acc);
        let dt = t0.elapsed().as_secs_f64();
        if dt < best {
            best = dt;
        }
    }
    best
}

fn verify_bitstream_parity_snr_and_benchmarks() {
    let workloads = generate_audio_workloads();

    println!("\n=== 2. Bitstream Reference Parity, Cross-Decode Equivalence & Audio SNR (dB) ===");
    for (idx, w) in workloads.iter().enumerate() {
        let enc_len = qoa_encoded_size(w.samples_per_ch, w.channels as usize);
        let mut c_bytes = vec![0u8; enc_len];
        let mut c_desc = QoaDescC {
            channels: w.channels as c_uint,
            samplerate: w.samplerate as c_uint,
            samples: w.samples_per_ch as c_uint,
            ..Default::default()
        };
        let c_written = unsafe {
            qoa_c_encode_into_buf(w.pcm.as_ptr(), &mut c_desc, c_bytes.as_mut_ptr()) as usize
        };
        assert_eq!(c_written, enc_len);

        let rust_bytes = qoaudio_encode_all(
            &w.pcm,
            &QoaudioDesc {
                channels: w.channels,
                sample_rate: w.samplerate,
                samples: w.samples_per_ch as u32,
            },
        )
        .unwrap();
        assert_eq!(rust_bytes.len(), enc_len);

        let mut rattle_bytes = vec![0u8; enc_len];
        let rattle_written = rattle_encode_into(
            RattleDesc {
                channels: w.channels,
                samplerate: w.samplerate,
                samples: w.samples_per_ch as u32,
            },
            &w.pcm,
            &mut rattle_bytes,
        )
        .unwrap();
        assert_eq!(rattle_written, enc_len);

        // On normal musical signals (Workloads 1..=4, where `|residual| < 32768`), `qoa_rattle` is
        // 100% BYTE-FOR-BYTE IDENTICAL to Dominic Szablewski's reference C `qoa.h`!
        let byte_exact_c = c_bytes == rattle_bytes;
        if idx < 4 {
            assert!(
                byte_exact_c,
                "Expected 100% byte-for-byte parity with C qoa.h on {}",
                w.name
            );
        }

        // Cross-decode `rattle_bytes` with all 3 decoders and verify sample-for-sample identity!
        let mut c_dec_pcm = vec![0i16; w.pcm.len()];
        let mut c_dec_desc = QoaDescC::default();
        let c_dec_samples = unsafe {
            qoa_c_decode_into_buf(
                rattle_bytes.as_ptr(),
                rattle_bytes.len() as c_int,
                &mut c_dec_desc,
                c_dec_pcm.as_mut_ptr(),
            ) as usize
        };
        assert_eq!(c_dec_samples, w.samples_per_ch);

        let rust_dec_pcm = qoaudio_decode_all(Cursor::new(&rattle_bytes)).unwrap().samples;
        let mut rattle_dec_pcm = vec![0i16; w.pcm.len()];
        rattle_decode_into(&rattle_bytes, &mut rattle_dec_pcm).unwrap();

        assert_eq!(rattle_dec_pcm, c_dec_pcm);
        assert_eq!(rattle_dec_pcm, rust_dec_pcm);

        // Compare SNR across C, `qoaudio`, and `qoa_rattle`:
        let mut c_own_dec = vec![0i16; w.pcm.len()];
        rattle_decode_into(&c_bytes, &mut c_own_dec).unwrap();
        let mut rust_own_dec = vec![0i16; w.pcm.len()];
        rattle_decode_into(&rust_bytes, &mut rust_own_dec).unwrap();

        let snr_c = compute_snr_db(&w.pcm, &c_own_dec);
        let snr_rust = compute_snr_db(&w.pcm, &rust_own_dec);
        let snr_rattle = compute_snr_db(&w.pcm, &rattle_dec_pcm);

        println!(
            "  {:<25} | C==ours bytes: {:<5} | SNR: C={:>5.2} dB, qoaudio={:>5.2} dB, qoa_rattle={:>5.2} dB",
            w.name, byte_exact_c, snr_c, snr_rust, snr_rattle
        );
    }

    println!("\n=== 3. Three-Way Throughput Benchmark in MSamples/sec (Total Channel-Samples/s, Best of 5) ===");
    println!(
        "{:<25} | {:>9} | {:>9} | {:>10} | {:>9} | {:>9} | {:>10}",
        "Audio Workload", "C qoa Enc", "Rust Enc", "Ours Enc", "C qoa Dec", "Rust Dec", "Ours Dec"
    );
    println!("{}", "-".repeat(99));

    for w in &workloads {
        let total_ch_samples = w.pcm.len();
        let enc_len = qoa_encoded_size(w.samples_per_ch, w.channels as usize);
        let enc_iters = (6_000_000usize / total_ch_samples).clamp(15, 200);
        let dec_iters = (60_000_000usize / total_ch_samples).clamp(150, 2000);

        let mut c_out = vec![0u8; enc_len];
        let mut r_out = vec![0u8; enc_len];
        let r_desc = RattleDesc {
            channels: w.channels,
            samplerate: w.samplerate,
            samples: w.samples_per_ch as u32,
        };
        rattle_encode_into(r_desc, &w.pcm, &mut r_out).unwrap();

        let c_enc_s = bench_best_of_5(enc_iters, || unsafe {
            let pcm = black_box(w.pcm.as_slice());
            let mut d = QoaDescC {
                channels: w.channels as c_uint,
                samplerate: w.samplerate as c_uint,
                samples: w.samples_per_ch as c_uint,
                ..Default::default()
            };
            qoa_c_encode_into_buf(pcm.as_ptr(), &mut d, c_out.as_mut_ptr()) as usize
        });

        let rust_enc_s = bench_best_of_5(enc_iters, || {
            let pcm = black_box(w.pcm.as_slice());
            let v = qoaudio_encode_all(
                pcm,
                &QoaudioDesc {
                    channels: w.channels,
                    sample_rate: w.samplerate,
                    samples: w.samples_per_ch as u32,
                },
            )
            .unwrap();
            v.len()
        });

        let rattle_enc_s = bench_best_of_5(enc_iters, || {
            let pcm = black_box(w.pcm.as_slice());
            let mut out_b = vec![0u8; enc_len];
            let n = rattle_encode_into(r_desc, pcm, &mut out_b).unwrap();
            black_box(out_b[n - 1] as usize) + n
        });

        let mut c_dec_buf = vec![0i16; total_ch_samples];
        let c_dec_s = bench_best_of_5(dec_iters, || unsafe {
            let src = black_box(r_out.as_slice());
            let mut d = QoaDescC::default();
            let n = qoa_c_decode_into_buf(
                src.as_ptr(),
                src.len() as c_int,
                &mut d,
                c_dec_buf.as_mut_ptr(),
            ) as usize;
            black_box(c_dec_buf[0] as usize) + n
        });

        let rust_dec_s = bench_best_of_5(dec_iters, || {
            let src = black_box(r_out.as_slice());
            let dec = qoaudio_decode_all(Cursor::new(src)).unwrap();
            black_box(dec.samples[0] as usize) + dec.samples.len()
        });

        let mut r_dec_buf = vec![0i16; total_ch_samples];
        let rattle_dec_s = bench_best_of_5(dec_iters, || {
            let src = black_box(r_out.as_slice());
            let (_, n) = rattle_decode_into(src, &mut r_dec_buf).unwrap();
            black_box(r_dec_buf[0] as usize) + n
        });

        let enc_msamp = (total_ch_samples as f64 * enc_iters as f64) / 1_000_000.0;
        let dec_msamp = (total_ch_samples as f64 * dec_iters as f64) / 1_000_000.0;
        let _ = slice::from_ref(&r_desc);

        println!(
            "{:<25} | {:>7.1} M | {:>7.1} M | {:>8.1} M | {:>7.1} M | {:>7.1} M | {:>8.1} M",
            w.name,
            enc_msamp / c_enc_s,
            enc_msamp / rust_enc_s,
            enc_msamp / rattle_enc_s,
            dec_msamp / c_dec_s,
            dec_msamp / rust_dec_s,
            dec_msamp / rattle_dec_s
        );
    }
}

fn main() {
    verify_cross_language_bugs_live();
    verify_bitstream_parity_snr_and_benchmarks();
}
