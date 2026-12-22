# TLS Probe Point Finder

Rust workspace tool for finding TLS plaintext uprobe points.

Build:

```bash
cargo build --release -p tls_probe_point_finder
```

Run:

```bash
target/release/tls-probe-point-finder -h
target/release/tls-probe-point-finder detect -h
target/release/tls-probe-point-finder fast -h
target/release/tls-probe-point-finder detect codex
target/release/tls-probe-point-finder fast /path/to/agent
target/release/tls-probe-point-finder detect --provider=boringssl --source=executable opencode
target/release/tls-probe-point-finder pattern codex --address 0x1a66950 --length 0x20
```

## Detect

`detect` resolves a command or path to a concrete ELF file, reads ELF metadata directly, and reports provider candidates:

- `openssl` executable symbols: requires `SSL_read`, `SSL_write`, `SSL_read_ex`, and `SSL_write_ex`; adds `SSL_write_ex2` to the probe plan when the target exports it.
- `openssl` shared library symbols: reports user-specified, direct `DT_NEEDED`, and transitive `DT_NEEDED` `libssl.so*` candidates with separate confidence. Python executables are also checked by importing `_ssl` with `-S` and following that extension module's direct `DT_NEEDED` `libssl.so*` dependency; this handles native Python and uv virtualenv launchers that map OpenSSL only after `import _ssl`.
- `boringssl` executable symbols: available with `--provider boringssl`; auto mode does not treat shared `SSL_*` names alone as proof of BoringSSL.
- `boringssl` executable byte patterns: built-in x86_64/aarch64 related-entry detection for stripped static BoringSSL binaries.
- `rustls` executable symbols: uses the target ELF symbol table and local demangling for `rustls::common_state::CommonState::buffer_plaintext` and `rustls::common_state::CommonState::take_received_plaintext`, including Rust v0 `<CommonState>::method` symbols with crate disambiguators removed through the demangler's stable alternate format, then emits the runtime `rustls_buffer_plaintext` and `rustls_take_received_plaintext` symbol-map keys.
- `rustls` executable byte patterns: x86_64/aarch64 entry-pattern detection for stripped rustls binaries. These patterns target plaintext inside rustls, not wrapper `PlaintextSink` or `tokio-rustls` call sites.
- `go` executable pclntab symbols: resolves `crypto/tls.(*Conn).Write`, `crypto/tls.(*Conn).Read`, and `runtime.memmove` from `.gopclntab`, including stripped Go binaries. The eBPF collector can use `payload_tls_resolver = go-pclntab` with `payload_tls_library = go` for Go standard-library HTTPS request and response direct-copy capture without Go return uprobes.

`detect` accepts `--provider auto|openssl|boringssl|rustls|go`, `--source auto|executable|shared-library`, and `--arch auto|aarch64|x86_64`. The documented default `--match-limit` is `8`; decimal and `0x` integer forms are accepted.

Detection and rendering are separate. The detection command builds an internal report structure, and `reporter.rs` is the only module that controls terminal formatting, list markers, and indentation. Human-readable output uses two spaces per nesting level.

BoringSSL failures retain architecture and static-candidate rejection reasons. Use `detect --provider boringssl --source executable --scan full /path/to/agent` to inspect the failed entry lookup. Finder output describes the on-disk detector; `actrailctl tls-plan query -- /path/to/agent` describes the running daemon's detector and cached plan.

## Fast

`fast` resolves a command or path to a concrete ELF file and returns the first complete payload-capture probe plan. It is intended for startup-sensitive tools that need attach points, not full human-readable evidence.

`fast` requires a complete payload closure before returning:

- rustls requires both `rustls_buffer_plaintext` and `rustls_take_received_plaintext`.
- OpenSSL requires `SSL_read`, `SSL_write`, `SSL_read_ex`, and `SSL_write_ex`. `SSL_write_ex2` is included as an optional outbound probe point when present.
- BoringSSL static pattern probing must resolve the provider's related read/write entry set; a single isolated byte-pattern hit is not enough.
- Go requires `crypto/tls.(*Conn).Write`, `crypto/tls.(*Conn).Read`, and `runtime.memmove` from `.gopclntab`. The generated plan marks `Conn.Read` as the read-side state point and `runtime.memmove` as the inbound copy point, so it does not require Go return uprobes.

The fast path tries cheaper lookups before slower scans:

- executable symbol-table matches,
- user-specified or direct `DT_NEEDED` OpenSSL shared libraries,
- executable `.gopclntab` matches for Go,
- executable static byte-pattern matches,
- transitive `DT_NEEDED` OpenSSL shared libraries.

It does not invoke the `tls-probe-point-finder` CLI recursively and does not run `nm`; future capture tools should import the crate and call the fast resolver directly.

## Pattern

`pattern` extracts bytes from a known virtual address and reports how many times the byte sequence appears in the ELF. It is for maintaining stripped binary signatures after an address has been verified elsewhere.

`pattern --address`, `--length`, and `--match-limit` accept decimal or `0x` integer values.

## Documented Constants

The ELF parser constants live under `src/elf/constants.rs` and cover ELF64 little-endian x86_64/aarch64 headers, program headers, section headers, symbol tables, notes, and dynamic entries.

OpenSSL shared-library probing resolves library names that are already present in the target ELF's direct or transitive `DT_NEEDED` dependency graph. It uses these documented dependency-resolution directories:

- `/lib`
- `/lib64`
- `/usr/lib`
- `/usr/lib64`
- `/lib/x86_64-linux-gnu`
- `/usr/lib/x86_64-linux-gnu`
- `/lib/aarch64-linux-gnu`
- `/usr/lib/aarch64-linux-gnu`

These paths do not create standalone system candidates. They are only searched after a `DT_NEEDED` entry names a dependency, or when the user passes `--library`.

Codex 0.146.0 embeds OpenSSL 3.6.3 in a stripped x86_64 musl executable. The x86_64 executable detector falls back to the following unique static entry patterns when the symbol table is absent (verified on identity `6948d0811ec18dab404ee6949296b85dc192126a6033ab17918b9b61d8bdc168`):

- `SSL_read_ex`, 18 bytes: `55 48 89 e5 e8 c7 fb ff ff 31 c9 85 c0 0f 4e c1 5d c3`
- `SSL_write_ex`, 30 bytes: `55 48 89 e5 53 50 49 89 c8 31 db 31 c9 e8 be fd ff ff 85 c0 0f 4e c3 48 83 c4 08 5b 5d c3`

The two `_ex` entries form the complete inbound and outbound plaintext closure for this binary. A real Codex request produced 1,962 `SSL_read_ex` hits and 54 `SSL_write_ex` hits; `SSL_read` was present but inactive, and `SSL_write` was removed by section garbage collection.

Codex 0.146.0 also embeds OpenSSL 3.6.3 in the stripped aarch64 musl executable. The aarch64 executable detector falls back to the following unique static entry patterns when the symbol table is absent (verified on identity `c80ca3c22e034fbf5e4de424377663d4073fc4a12ebbc689f1d093869462de16`):

- `SSL_read_ex`, 32 bytes: `fd 7b bf a9 fd 03 00 91 eb fe ff 97 00 7c a0 0a fd 7b c1 a8 c0 03 5f d6 ff c3 01 d1 fd 7b 03 a9`
- `SSL_write_ex`, 32 bytes: `fd 7b bf a9 fd 03 00 91 e4 03 03 aa e3 03 1f aa 72 ff ff 97 00 7c a0 0a fd 7b c1 a8 c0 03 5f d6`

A real aarch64 Codex request produced 86 `SSL_read_ex` hits and 21 `SSL_write_ex` hits. These points are used by the API-key/OpenSSL route and can be attached alongside the rustls points below.

The independent BoringSSL x86_64 `read-write-pair-19-40` candidate is enabled only for GNU BuildID `588d7307f333293c728b74df19b7323c20736899`, verified with OpenCode 1.19.5. Both pattern registration and matching check the existing ELF identity before scanning. This ELF retains public ABI symbols but has no TLS function symbols. Both executable entry patterns must match uniquely and BoringSSL identity markers must be present:

- `SSL_read`, 19 bytes: `55 48 89 e5 41 57 41 56 53 50 48 83 bf 98 00 00 00 00 74`
- `SSL_write`, 40 bytes: `55 48 89 e5 41 57 41 56 41 55 41 54 53 48 83 ec 18 41 89 d7 49 89 f6 48 89 fb 48 8b 47 30 c7 80 c4 00 00 00 00 00 00 00`

The verified read entry is VA `0x28673b0`, file offset `0x265f3b0`; the write entry is VA `0x28fd5c0`, file offset `0x26f55c0`. Their separation is `0x96210`. The write prefix includes clearing the SSL record's error state and contains no position-dependent calls. Function bodies, BoringSSL source-location references, and Bun TLS callers verify the existing capture ABI: `rdi` is the same `SSL*` connection, `rsi` is the plaintext buffer, `edx` is the signed requested length, and positive `eax` is the completed byte count.

The related-entry detector and this pair are independent candidates with sibling paths `tls/boringssl/x86_64/static-pattern` and `tls/boringssl/x86_64/read-write-pair-19-40`. Selection accepts identical complete read/write closures and rejects conflicting closures in both Single and All resolution modes. Their shared read pattern uses the existing scan cache; registration adds only the 40-byte write pattern for the verified build. BoringSSL marker checks run after both entries match uniquely. GNU BuildID identifies the linked runtime build; packaged clients may share it, and a modified ELF may retain it. Conflict detection remains required after the build check. The related-entry detector retains its existing offsets and search window.

The BoringSSL x86_64 `read-write-pair-19-53` candidate supports native Claude 2.1.325 with GNU BuildID `d72a729b5627657c0649e49ae9d771fec0783039`. Pattern registration and matching require this BuildID. Selection requires a unique match for each executable entry pattern and the presence of BoringSSL identity markers:

- `SSL_read`, 19 bytes: `55 48 89 e5 41 57 41 56 53 50 48 83 bf 98 00 00 00 00 74`
- `SSL_write`, 53 bytes: `55 48 89 e5 41 57 41 56 41 55 41 54 53 48 83 ec 18 41 89 d7 49 89 f6 48 89 fb 64 48 8b 04 25 28 00 00 00 48 89 45 d0 48 8b 47 30 c7 80 c4 00 00 00 00 00 00 00`

For this build, the read entry is VA `0x331e810`, file offset `0x311d810`; the write entry is VA `0x331e660`, file offset `0x311d660`. The write entry precedes the read entry by `0x1b0`. Its signature includes stack canary handling and clearing the SSL record's error state. The capture ABI uses `rdi` for `SSL*`, `rsi` for the plaintext buffer, `edx` for the signed requested length, and positive `eax` for the completed byte count. The read body copies and consumes the internal plaintext buffer. Both callers obtain the connection from their TLS wrapper's `+0xb0` field.

The candidate path is `tls/boringssl/x86_64/read-write-pair-19-53`. It uses complete-closure conflict selection, reuses read-pattern scan results, and registers the 53-byte write pattern for this BuildID. `--match-limit` controls the reported matches. Build the finder and daemon from the same checkout, then restart the daemon to refresh its TLS plan cache.

The aarch64 BoringSSL detector uses the following ELF file offsets for native OpenCode and Claude Code builds.

| Executable | GNU Build ID | `SSL_read` | `SSL_read_internal` | `SSL_write` |
| --- | --- | --- | --- | --- |
| OpenCode 1.19.5 | `575f3e2cbf93171450778aa621b817e388d140aa` | `0x2449680` | `0x2449780` | `0x24c8280` |
| Claude Code 2.1.325 | `74507c06dbb3aa7767fda21db32e442b13f9ca9a` | `0x2d160c0` | `0x2d161c0` | `0x2d15f00` |

OpenCode's write entry follows the read wrapper by `0x7ec00` bytes. Claude Code's write entry precedes the wrapper by `0x1c0` bytes, and its write and internal read functions use stack canaries. The detector matches the Build ID and requires a unique executable signature for each entry. It checks the wrapper's call to the internal read, the write displacement, and the BoringSSL source marker. The probe plan uses the public read and write entries. They take `SSL*` in `x0`, the buffer in `x1`, and the requested size in `w2`. A positive return value in `w0` gives the completed byte count.

Rustls stripped x86_64 probing uses these documented entry patterns:

- `rustls_buffer_plaintext`, `CommonState::buffer_plaintext`, 27 bytes: `55 41 57 41 56 41 55 41 54 53 48 83 ec 28 49 89 d6 48 89 f3 4c 8b a7 08 03 00 00`
- `rustls_take_received_plaintext`, `CommonState::take_received_plaintext`, 32 bytes: `41 57 41 56 41 54 53 50 49 89 ff c6 87 2e 03 00 00 20 4c 8b 26 4c 8b 76 08 4c 89 e0 48 f7 d8 48`

The independent x86_64 `common-state-pair-28-36-stack72` candidate supports the stripped xiaoO ELF with GNU BuildID `b4d3610f17f2e51ade209618330d2bbd4eab068d`, which embeds Rustls 0.23.43 and tokio-rustls 0.26.4. Its unoptimized outbound entry reserves a 72-byte stack frame. Both entry signatures must match uniquely:

- `rustls_buffer_plaintext`, 28 bytes: `48 83 ec 48 48 89 7c 24 08 48 89 34 24 48 89 54 24 10 48 89 7c 24 18 48 89 54 24 20`
- `rustls_take_received_plaintext`, 36 bytes: `48 83 ec 68 48 89 7c 24 08 48 89 74 24 10 48 89 7c 24 50 c6 44 24 4f 00 c6 44 24 4f 01 48 81 c7 2c 03 00 00`

The verified entry virtual addresses and ELF file offsets are both `0x289d6f0` outbound and `0x289b2d0` inbound. Both functions receive the same CommonState pointer in `rdi` and their payload object in `rsi`; the outbound function returns the accepted plaintext length in `rax`. Outbound Single chunks use `[0, pointer, length]`, Multiple chunks use `[chunks, count, start, end]`, and inbound borrowed Payload uses `[-1, pointer, length]`. These layouts use the existing Rustls collector ABI. The x86_64 candidate uses CommonState pointer connection identity. Source paths, caller locations, function bodies, ELF unwind boundaries, and unique `pattern` results establish these entries; Rustls and tokio-rustls version numbers identify separate crates.

The x86_64 `common-state-pair-40-31` candidate and the two outlined aarch64 candidates below identify the Rustls 0.23.43 layouts observed in stripped xiaoO RPMs. All three accept an unfamiliar or absent GNU Build ID. The ELF identity remains available for diagnostics and caching. The candidate names retain their historical signature lengths for compatibility.

Each plaintext entry must have one unique match in executable code. The finder checks the entry and helper boundaries against `.eh_frame_hdr` and `.eh_frame`. It resolves relative calls in the target ELF and checks the outbound four-word chunk copy, the inbound three-word payload copy, the borrowed payload tag and the CommonState field accesses. Missing unwind information, ambiguous entries or incompatible layouts reject these candidates.

In the x86_64 xiaoO `0.3.0-1.oe2403sp5` samples, the finder locates `buffer_plaintext` at file offset `0x253b140` and `take_received_plaintext` at `0x2538ae0`. It scans 19 and 31 bytes respectively, then follows the `call rel32` instructions and the RIP-relative reference to the payload converter. Both functions receive CommonState in `rdi` and the payload in `rsi`. The outbound point returns the accepted length in `rax`. The collector uses the CommonState pointer as the connection identity.

Rustls stripped aarch64 probing uses these documented entry patterns, collected from stripped `xiaoo`/`xiaoo-tui` aarch64 rustls 0.23.40 ThinLTO release binaries and verified with `pattern` as unique in both binaries:

- `rustls_buffer_plaintext`, `CommonState::buffer_plaintext`, 52 bytes: `ff 83 01 d1 fd 7b 02 a9 f8 5f 03 a9 f6 57 04 a9 f4 4f 05 a9 fd 83 00 91 17 84 41 f9 08 00 f0 d2 f4 03 02 aa f3 03 01 aa f5 03 00 aa 08 84 01 f9 ff 02 08 eb`
- `rustls_take_received_plaintext`, `CommonState::take_received_plaintext`, 64 bytes: `fd 7b bc a9 f7 0b 00 f9 f6 57 02 a9 f4 4f 03 a9 fd 03 00 91 37 50 40 a9 09 00 f0 d2 33 08 40 f9 f5 03 00 aa 08 04 80 52 08 b8 0c 39 ff 02 09 eb a1 00 00 54 73 01 f8 b6 e0 03 1f aa e1 03 13 aa`

Rustls versions and compiler output shapes are modeled as independent candidates. A candidate is selected only when both plaintext directions match uniquely; adding a newer candidate does not replace or widen earlier signatures. The aarch64 rustls 0.23.42 ThinLTO candidate was collected from the stripped xiaoO release binary and verified as unique:

- `rustls_buffer_plaintext`, `CommonState::buffer_plaintext`, 48 bytes: `fd 7b bc a9 f8 5f 01 a9 f6 57 02 a9 f4 4f 03 a9 fd 03 00 91 17 84 41 f9 08 00 f0 d2 f5 03 02 aa f3 03 01 aa f4 03 00 aa 08 84 01 f9 ff 02 08 eb`
- `rustls_take_received_plaintext`, `CommonState::take_received_plaintext`, 56 bytes: `fd 7b bd a9 f6 57 01 a9 f4 4f 02 a9 fd 03 00 91 36 50 40 a9 09 00 f0 d2 33 08 40 f9 f5 03 00 aa 08 04 80 52 08 b8 0c 39 df 02 09 eb 81 02 00 54 d3 00 f8 b6 e0 03 1f aa`

The independent `common-state-pair-52-64-x22` candidate supports the stripped Codex 0.155.1 aarch64 musl executable. Its entry code uses `x22` for the tag temporary. Both functions retain the existing entry ABI: `x0` carries the CommonState pointer and `x1` carries the payload object pointer. Both complete signatures must match uniquely:

- `rustls_buffer_plaintext`, 52 bytes: `ff 83 01 d1 fd 7b 02 a9 f8 5f 03 a9 f6 57 04 a9 f4 4f 05 a9 fd 83 00 91 16 84 41 f9 08 00 f0 d2 f4 03 02 aa f3 03 01 aa f5 03 00 aa 08 84 01 f9 df 02 08 eb`
- `rustls_take_received_plaintext`, 64 bytes: `fd 7b bc a9 f7 0b 00 f9 f6 57 02 a9 f4 4f 03 a9 fd 03 00 91 36 50 40 a9 09 00 f0 d2 33 08 40 f9 f5 03 00 aa 08 04 80 52 08 b8 0c 39 df 02 09 eb a1 00 00 54 73 01 f8 b6 e0 03 1f aa e1 03 13 aa`

The independent `common-state-pair-52-64-stack160` candidate supports the stripped Grok 1.0.70 aarch64 static executable, built with rustc 1.94.0 and rustls 0.23.37. The outbound entry reserves a 160-byte frame and loads all three queued-update Vec fields. Both entry signatures must match uniquely. `x0` carries CommonState, `x1` carries the payload, and the outbound return value is the accepted plaintext length:

- `rustls_buffer_plaintext`, 52 bytes: `ff 83 02 d1 fd 7b 06 a9 f8 5f 07 a9 f6 57 08 a9 f4 4f 09 a9 fd 83 01 91 14 84 41 f9 08 00 f0 d2 15 88 41 f9 16 8c 41 f9 f3 03 02 aa 08 84 01 f9 9f 02 08 eb`
- `rustls_take_received_plaintext`, 64 bytes: `fd 7b bc a9 f7 0b 00 f9 f6 57 02 a9 f4 4f 03 a9 fd 03 00 91 36 54 40 a9 09 00 f0 d2 33 08 40 f9 f4 03 00 aa 08 04 80 52 08 b8 0c 39 df 02 09 eb c1 02 00 54 b3 00 f8 b6 f7 03 1f aa e0 03 17 aa`

Connection identity augmentation also validates certificate ownership through the inline or called destructor shapes documented in `src/probe_detector/detector/tls/rustls/handshake_locator/README.md`. Rebuild both the finder and the daemon after adding a candidate. Restart the daemon to clear cached unavailable plans before retrying the same executable.

The aarch64 outlined candidates distinguish the 96-byte and 80-byte outbound stack frames observed in xiaoO 0.2.3 and 0.3.0. The finder resolves each `BL` displacement in the image. The following offsets illustrate how the same layout can move between builds.

| xiaoO | Detector path suffix | `buffer_plaintext` | `take_received_plaintext` | `start_outgoing_traffic` |
| --- | --- | --- | --- | --- |
| 0.2.3 | `common-state-pair-outlined-84-52` | `0x1fdcc48` | `0x1fdb404` | `0x1fdb328` |
| 0.2.3 | `common-state-pair-outlined-84-52` | `0x1fe5e78` | `0x1fe4268` | `0x1fe418c` |
| 0.3.0 | `common-state-pair-outlined-72-48` | `0x1d5db08` | `0x1d5c090` | `0x1d5bfd4` |
| 0.3.0 | `common-state-pair-outlined-72-48` | `0x1d7ab3c` | `0x1d790c4` | `0x1d79008` |

Both plaintext functions receive CommonState in `x0` and the payload in `x1`. The outbound function returns the accepted length in `x0`. For native connection tracking, the caller must set the receive flag at offset 823 and call the unique handshake entry that sets the send flag at offset 822. The certificate assignment and destructor must call the same drop helper for the chain at `CommonState + 0x2f0`. The finder follows the normal assignment branch to distinguish it from unwind cleanup. The collector uses the certificate chain allocation to associate both directions with the handshake generation.
