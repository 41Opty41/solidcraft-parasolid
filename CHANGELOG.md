# Changelog

All notable changes to `solidcraft-parasolid` are documented in this file.

## [0.3.2] - 2026-12-06

### Changed
- **Importer memory ceiling (`4096 MiB`):** Raised `solidcraft-parasolid` `runtime.limits.memory_mib` to `4096` to handle large Parasolid `.x_t`/`.x_b` files (PR [#2](https://github.com/41Opty41/solidcraft-parasolid/pull/2) by `@tommrazek`).
- **Peak memory optimization:** Made `.x_t` text parsing zero-copy (eliminating the full-file newline-stripping copy in `xt.rs`), pre-reserved exact input buffer capacity in `solidcraft-parasolid-wasm`, dropped raw input and extracted B-rep buffers before STEP/JSON phases, and streamed the design JSON directly to `design::write` in 1 MiB chunks.

## [0.3.1] - 2026-12-02

### Fixed
- **Cones & apex vertices (`VERTEX_LOOP`):** Aligned `CONE` surface axis orientation with Parasolid XT convention (pointing toward increasing radius) across STEP export and tessellation, added isolated vertex loop (`VERTEX_LOOP`) extraction/STEP/XT/tessellation support for cones ending in an apex vertex, and added `dropped_face` loss-report warnings whenever a face cannot be emitted due to missing bounds.
- **Large binary `.x_b` node indices (`> 65,531`):** Fixed `Cur::index()` in `xb.rs` to read raw `i16` instead of treating `-32764` (`UNSET_I`) as NULL, eliminating stream desynchronization (`Negative node type`) when extended indices hit `rem == -32764`.
- **SP-curves & rational NURBS evaluation:** Fixed SP-curve parameter domain (`[u[p], u[n+1]]`), adaptive sampling density against host NURBS pole count, 3D closure detection on periodic host surfaces, and 4D homogeneous rational NURBS surface evaluation.
- **Tessellator sleeve winding:** Wrapped angular deltas into `[-π, π]` when matching closed circular loops on cylinders and cones.

## [0.1.0] - 2026-11-26

### Added
- `xtopen-core`: clean-room zero-dependency Rust parser for Form-1/Form-2 binary (`.x_b`, `.x_p`) and text (`.x_t`) Parasolid XT streams, B-rep model extractor, and STEP AP214/AP242 writer.
- `xtopen-cli`: native CLI with `convert`, `inspect`, and `bench` commands.
- `solidcraft-parasolid`: `craft:plugin@0.2.0` WebAssembly component (`wasm32-unknown-unknown`, zero WASI imports) claiming `.x_b`, `.x_t`, `.x_p`, `.xmt_txt`, `.xmt_bin`, `.xb`, and `.xt` in SolidCraft `v0.50.0+`.
- End-to-end verification suite with 10 synthetic test fixtures checked by `solidcraft-cli plugin test` and cross-checked against OCCT.
