# qoa-rattle

A QOA 1.0 ("Quite OK Audio") encoder/decoder in Rust, plus an AnTT-checked specification of the
format and an **unchecked** [Rattle](https://github.com/anthropics/rattle) draft.

QOA 1.0 音频编解码器（Rust 实现），附带一份经 AnTT 机器检查的形式化规约，以及一份**未经检查**的 Rattle 草稿。

> [!IMPORTANT]
> **先看这里：这个仓库里哪些东西经过了验证**
>
> | 部分 | 状态 |
> |---|---|
> | `antt_proofs/` | ✅ 80 个声明在 `antt check --no-cache` 下全部通过，0 洞、0 公理。证明对象是**独立的可执行规约**和代码依赖的算术事实。 |
> | `src/lib.rs` | ⚠️ 手写 Rust，使用 `unsafe`。**不是** Rattle 编译产物，与 AnTT 证明之间**没有**机械化连接。 |
> | `rattle_crate/` | ❌ 未检查的草稿。Rattle 编译器没有构建过。 |
> | 基准测试 | 测的是 `src/lib.rs`，**不能**代表 Rattle 语言的性能。 |

## 评测结论（详见 [docs/EVALUATION.md](docs/EVALUATION.md)）

- **码流一致**：5 个负载上与参考 C 实现 `phoboslab/qoa` **逐字节一致**，三个解码器交叉解码的结果逐样本一致。
- **编码速度**：比 C 快 8–14%。`qoaudio` 对第一个样本先排序再搜索，码流与 C 不同；在 2 个负载上它比本项目快，在另外 3 个负载上更慢。
- **解码速度**：约为 C 的 1.6–2.0 倍。原因是一次读入 8 字节的大端字、LMS 状态放在寄存器里，属于实现差异，与语言无关。`qoaudio` 的解码测量还包含 `io::Read` 和 `Vec` 分配的开销。
- **行为差异**：用 64 位算术计算 LMS 和 `qoa_div`，避免 C 里的 32 位有符号溢出；拒绝超过 24 位的采样率（`qoaudio` 会把帧头里的声道数写错）；拒绝截断的多帧文件。

| 负载 | C 编码 | qoaudio 编码 | 本项目编码 | C 解码 | qoaudio 解码 | 本项目解码 |
|---|---:|---:|---:|---:|---:|---:|
| 立体声音乐 44.1 kHz | 41.9 | 48.8 | 45.8 | 188.5 | 247.1 | 372.4 |
| 单声道语音 48 kHz | 37.4 | 38.0 | 40.3 | 182.5 | 130.1 | 295.7 |
| 立体声拨弦 48 kHz | 29.3 | 30.7 | 32.4 | 190.4 | 247.6 | 383.1 |
| 5.1 环绕声（6 声道） | 42.9 | 50.2 | 46.9 | 191.6 | 259.9 | 374.9 |
| 满幅方波 | 13.3 | 10.4 | 15.2 | 182.4 | 131.2 | 317.3 |

单位：每秒处理的样本数（百万，所有声道合计）。测试机为 Apple M1 Pro。原始输出见 [docs/bench_results.txt](docs/bench_results.txt)。

## 目录

- `src/lib.rs`：`#![no_std]` 编解码器
- `antt_proofs/`：AnTT 规约与证明（`Specs`、`DspProofs`、`BitpackProofs`、`SafetyProofs`）
- `rattle_crate/`：未检查的 Rattle 草稿
- `bench_eval/`：三方差分测试、SNR 与基准测试
- `docs/`：评测报告与原始输出

## 复现

```bash
cargo test --release
ANTT_DIR=/path/to/rattle/antt ANTT_BIN=/path/to/antt ./antt_proofs/check.sh
./scripts/fetch_upstream.sh && cd bench_eval && cargo run --release -p runner
```

## License

可任选 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE)。QOA 格式由 Dominic Szablewski 设计，见 [NOTICE](NOTICE)。
