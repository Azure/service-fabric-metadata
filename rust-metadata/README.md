# rust-metadata

Rust-based generator for `mssf-metadata/Windows.ServiceFabric.winmd`, using
the published `windows-clang` 0.101.0, `windows-rdl` 0.102.0,
`windows-metadata` 0.102.0, and `windows-default` 0.102.1 crates.
The projection API additionally requires `windows-metadata` 0.101.1, exposed
only as the `windows-clang-metadata` dependency.

All Service Fabric namespaces use the `Windows.ServiceFabric.*` root, allowing
direct references to types such as `Windows.Win32.FILETIME`.

## Pipeline

1. Build the matched libclang/native companion pair using the build script
   shipped with `windows-clang-sys`, unless `LIBCLANG_PATH` is already set.
2. Compile Service Fabric IDL files into headers with the Windows SDK
   `midl.exe`.
3. Capture each header for x86, x64, and ARM64 and project RDL directly into its
   `Windows.ServiceFabric.*` namespace, using Win32 metadata and previously
   compiled partitions as authoritative references.
4. Preserve canonical `PCWSTR` references and apply the Service Fabric-specific
   enum and agility metadata in
   `app/generate.rs`
   and `seed/FabricAgile.rdl`.
5. Compile all partitions with the Win32 reference and write
   `mssf-metadata/Windows.ServiceFabric.winmd`.

Projected RDL stays in memory and is compiled through `windows-rdl`'s
`input_texts` API. Intermediate headers, partition metadata, the embedded
Win32 reference, and a final diagnostic RDL snapshot are written under the
repository-root `target/metadata-gen/`. The intermediate metadata is not
distributed with the final artifact.
The native build and downloaded LLVM SDK are cached under
`target/windows-clang-0.101.0/`.

## Run

Requires a stable Rust toolchain, Visual Studio C++ build tools with the
CMake/Ninja component, a Windows 10 or 11 SDK, PowerShell 7 (`pwsh`), and
`just` for repository recipes:

```pwsh
just generate
```

For direct generator troubleshooting:

```pwsh
pwsh -File rust-metadata/run.ps1
```

The script discovers Visual Studio and x64 `midl.exe`, enters the developer
environment, and runs the locked release build.
The first native build downloads the pinned LLVM development archive.
To use a prebuilt runtime, set `LIBCLANG_PATH` to the directory containing
both `libclang.dll` and `windows_clang.dll` matching `windows-clang-sys`;
a stock libclang installation is not sufficient.

## Validate

From the repository root:

```pwsh
just validate
```

For test-only iteration:

```pwsh
cargo test --workspace --locked
```

The focused integration tests validate the committed metadata namespaces,
aliases, external Win32 references, type uniqueness, and interface agility.
They also inspect raw TypeRef resolution scopes through
`System.Reflection.Metadata` and exercise downstream `windows-bindgen
--package --full` generation with the default metadata inputs, checking enum
wrappers, string aliases, and interface thread agility.
The `just validate` recipe additionally regenerates metadata and rejects staged
or unstaged differences from the committed binary.

## Upgrading from windows-rs 0.100

The new clang projection requires all three target observations and explicit
DLL ownership for exported functions. It preserves native typedefs and pointer
constness, so downstream binding signatures can change; regenerate consumers
when upgrading. The metadata retains the Service Fabric enum-wrapper and
thread-agility contracts. Its type count is now 1,277 because the unused,
empty `FabricTypes.Apis` container is no longer emitted.

See [the detailed generation guide](../docs/RustWinmdGeneration.md) for design
decisions, transformations, and troubleshooting.
