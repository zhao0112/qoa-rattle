# rattle_crate (unchecked draft)

This folder is a **draft** port to [Rattle](https://github.com/anthropics/rattle): `src/lib.rt`,
`specs/Lib.antt`, `proofs/Invariants.antt`, `proofs/Lib.antt` and `BUILD.bazel`.

It has **never been built or proved**. Building the Rattle compiler takes hours with Bazel and
Rattle currently targets only x86-64 Linux, so it was not available on the Apple Silicon
machine used for this project. Expect compile errors, unsupported library calls and open
proof goals. Running `bazel build //...:httparse_rattle` (or `qoa_rattle`) inside a Rattle
checkout on x86-64 Linux is the next step.

Nothing in the benchmarks or tests of this repository comes from this folder.
