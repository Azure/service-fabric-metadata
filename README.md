# fabric-metadata
![ci](https://github.com/Azure/service-fabric-metadata/actions/workflows/build.yaml/badge.svg)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://raw.githubusercontent.com/Azure/service-fabric-metadata/main/LICENSE)

Metadata of service-fabric copied and selected from: [service-fabric](https://github.com/microsoft/service-fabric) and [sf-c-util](https://github.com/Azure/sf-c-util)

Currently the public idl version used is SF 11.1.

# Dependencies
* service fabric runtime installation. See [get-started](https://learn.microsoft.com/en-us/azure/service-fabric/service-fabric-get-started)

# Code Generation Dependencies
The use of this repo as a dependency does not require these dependencies.
* Rust stable toolchain
* Visual Studio C++ build tools with CMake/Ninja and a Windows 10 or 11 SDK (for `midl.exe`)
* PowerShell 7 (`pwsh`)
* [`just`](https://github.com/casey/just)

Generate and validate the committed metadata:

```pwsh
just generate
just validate
```

See [Development](docs/Development.md) for installation and additional recipes.

# Contents
idl from https://github.com/microsoft/service-fabric/tree/master/src/prod/src/idl into [idl](./idl/) and [internal_idl](./internal_idl/)

`Windows.ServiceFabric.winmd`, used to generate C# or Rust bindings, is
committed inside the [mssf-metadata](./mssf-metadata) crate. Its metadata
namespaces are rooted at `Windows.ServiceFabric`.

# Rust
The [`mssf-metadata`](./mssf-metadata) crate embeds
`Windows.ServiceFabric.winmd` as a byte slice, the same way the
[`windows-default`](https://crates.io/crates/windows-default) crate embeds
Win32 metadata. Downstream tools such as `windows-bindgen` can consume it
directly without locating or distributing the `.winmd` file separately. See
[service-fabric-rs](https://github.com/Azure/service-fabric-rs) for an example
of generating Rust bindings from it.

# License
Microsoft MIT license