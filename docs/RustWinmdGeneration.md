# Generating Service Fabric metadata with Rust

`rust-metadata` is the repository's supported generator for
`mssf-metadata/Windows.ServiceFabric.winmd`. It uses the published
windows-rs metadata crates and does not require a separate managed SDK or
package restore.

Service Fabric types are emitted under `Windows.ServiceFabric.*`. Sharing the
`Windows` top-level root with `Windows.Win32.*` lets metadata reference
`Windows.Win32.FILETIME` directly without defining a Service Fabric-local copy.

## Pipeline

1. `run.ps1` discovers Visual Studio and the Windows SDK, then enters an x64
   developer environment.
2. Unless `LIBCLANG_PATH` is set, the script builds the matched libclang and
   native companion pair using the native build script published in
   `windows-clang-sys` 0.101.0. The source and build cache stay under `target`.
3. The Windows SDK `midl.exe` compiles the Service Fabric IDL files into
   headers.
4. `windows-clang` captures each header for x86, x64, and ARM64, merges its observations,
   and projects RDL directly into `Windows.ServiceFabric.<Partition>`.
   Authoritative references to Win32 and previously compiled partitions
   prevent duplicate definitions and preserve cross-namespace ownership.
5. `windows-rdl` compiles each partition directly from its in-memory RDL for use
   by subsequent captures, then compiles all transformed RDL inputs and the
   agility seed into the single `Windows.ServiceFabric.winmd`.
   The Win32 metadata reference preserves external assembly-resolution
   scopes without a remapper or a scope-repair roundtrip.

The current tools are `windows-clang` 0.101.0, `windows-rdl` 0.102.0,
`windows-metadata` 0.102.0, `windows-default` 0.102.1, and
`windows-bindgen` 0.103.1. Because the clang projection API exposes metadata
0.101 types, its references use a separate `windows-clang-metadata` alias
for `windows-metadata` 0.101.1.

The generator follows upstream's
[reference-aware projection example](https://github.com/microsoft/windows-rs/blob/101/crates/tests/libs/clang/tests/external_references.rs),
including its `reader().input_texts(...)` compilation pattern.
Intermediate headers, partition metadata, the embedded flat Win32 reference,
and a final diagnostic RDL snapshot remain under `target/metadata-gen`.
Per-partition RDL is kept in memory rather than written and read back.
Only the final Service Fabric metadata file is committed.

## Required transformations

Reference-aware projection applies the same structural canonicalization used to build
the base windows-rs Win32 metadata:

- Preserves `FABRIC_STRING_PAIR` automatically as a secondary record alias of
  `FABRIC_APPLICATION_PARAMETER`.
- Emits `FABRIC_URI` as its source-defined transparent alias of `PCWSTR`,
  rather than manufacturing a distinct handle-like newtype.
- Preserves source IDL spellings, including
  `FABRIC_AAD_ClAIMS_RETRIEVAL_METADATA`, rather than applying name-specific
  corrections after scraping.
- Keeps `FILETIME` as `Windows.Win32.FILETIME`; Service Fabric metadata also
  uses the `Windows` root, so the final metadata remains single-rooted without
  a local duplicate definition.

The generator performs only the Service Fabric-specific metadata additions
after scraping:

- Canonicalizes `LPCWSTR` references to `Windows.Win32.PCWSTR`.
- Marks C-style enums as scoped so binding generation preserves their newtype
  representation.
- Marks interfaces whose names match `IFabric\w+` with
  `MarshalingBehaviorAttribute(Agile)` so binding generation retains the
  expected thread-agility behavior. Non-matching interfaces are not marked.

The agility marker definitions are in `rust-metadata/seed/FabricAgile.rdl`.
These compatibility transformations are applied only after compiling the
intermediate references: clang validates those references against the native,
unscoped enum declarations.

Capture and projection use upstream's partial generation APIs, continuing with
supported declarations and printing omission diagnostics. There is no
repository-specific omission allowlist. Compiler errors and invalid or empty
output still stop generation.

## Generate

Prerequisites are a stable Rust toolchain, Visual Studio C++ build tools with
the CMake/Ninja component, a Windows 10 or 11 SDK containing x64 `midl.exe`,
PowerShell 7 (`pwsh`), and `just`. The first run downloads the pinned LLVM
development archive and builds the native companion. Both DLLs are cached
under `target/windows-clang-0.101.0/`; a compatible prebuilt pair can instead
be supplied through `LIBCLANG_PATH`.

Use the standard recipe:

```pwsh
just generate
```

Or run the generator directly:

```pwsh
pwsh -File rust-metadata/run.ps1
```

Both commands write `mssf-metadata/Windows.ServiceFabric.winmd`. Run
`just fetch` manually beforehand to restore any missing IDL inputs; no other
recipe depends on it.

## Validate

```pwsh
just validate
```

Validation regenerates metadata, runs the focused integration tests, and then
requires the binary to match both the index and `HEAD`:

```pwsh
cargo test --workspace --locked
git diff --exit-code -- mssf-metadata/Windows.ServiceFabric.winmd
git diff --cached --exit-code HEAD -- mssf-metadata/Windows.ServiceFabric.winmd
```

Use `just ci` for the cold CI sequence. It removes `target` and
`rust-metadata/target` before validation; the committed winmd is overwritten
in place by `generate`.

## Consuming the metadata

The [`mssf-metadata`](../mssf-metadata) crate embeds its committed
`Windows.ServiceFabric.winmd` (living alongside its `Cargo.toml`) as a
`pub static METADATA: &[u8]`, the same pattern the
[`windows-default`](https://crates.io/crates/windows-default) crate uses for
`Windows.Win32.winmd` and `Windows.winmd`. Downstream tools such as
`windows-bindgen` can consume `METADATA` directly instead of locating or
distributing the `.winmd` file separately, and because the file lives inside
the crate directory, `mssf-metadata` packages and publishes correctly with
`cargo package`/`cargo publish`.

The tests check namespace ownership, type counts and uniqueness, canonical
Win32 references, Service Fabric aliases, source-defined spellings, and the
`IFabric*` agility contract. A raw ECMA-335 check also verifies that every
external `Windows.Win32` TypeRef resolves through the `Windows.Win32`
AssemblyRef rather than the local module.

The suite also runs the downstream package scenario with
`windows-bindgen 0.103.1`, the custom Service Fabric winmd, `--in default`, and
`--package --full`. It also verifies enum-wrapper and thread-agility bindings.
Keeping all owned metadata under the top-level `Windows` root
avoids the package writer's multiple-root panic.

The initial Rust migration was checked once against the retired baseline: the
previous artifact contained 1,263 types and the Windows-rooted Rust artifact
contains 1,278 types. All 272 real `IFabric*` interfaces retained their short
names, GUIDs, and ordered method names. Three duplicate mangled artifacts that
did not represent distinct APIs were intentionally omitted:

- `IFabricClientConnectionEventHandler0000`
- `IFabricClientConnectionEventHandler0001`
- `IFabricServiceNotificationEventHandler0000`

The current projection emits 1,277 types: the empty `FabricTypes.Apis`
container is no longer manufactured. All named API declarations remain.
Exported functions now record their owning `FabricCommon.dll`,
`FabricClient.dll`, `FabricRuntime.dll`, or `FabricTransport.dll` explicitly.
Native typedefs and pointer constness are retained by the new projection, so
regenerating downstream Rust bindings can change source-level signatures even
when the native ABI is unchanged.

## Troubleshooting

- **`just` is missing**: install version 1.58.0 with Cargo, install
  `Casey.Just` with WinGet, or download a prebuilt Windows release.
- **Visual Studio discovery fails**: install Visual Studio C++ build tools, or
  set `SF_METADATA_VSWHERE` / `SF_METADATA_VS_INSTALL_PATH`.
- **`midl.exe` is missing**: install a Windows 10 or 11 SDK, or set
  `SF_METADATA_WINDOWS_KITS_BIN`.
- **libclang provisioning fails**: verify network access and the Visual Studio
  CMake/Ninja component. Both `libclang.dll` and `windows_clang.dll` must match
  `windows-clang-sys`; an explicitly set `LIBCLANG_PATH` is not overwritten.
- **Validation reports differences**: inspect the failing invariant or generated
  binary diff, and commit the updated winmd only when the metadata change is
  expected.
