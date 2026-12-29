# Rust SCADA Showcase

### A personal C# → Rust migration project

> **AI collaboration disclosure**
>
> This is an AI-assisted project, and I do not present it as entirely hand-written work. The original SCADA application was an older personal C# project. I directed the migration requirements, supplied the legacy project, reviewed decisions, identified UI problems, and tested the running application. Codex/AI inspected the legacy source, proposed the architecture, generated and refactored Rust code, and helped build automated tests. This portfolio snapshot is the result of that human–AI collaboration.

## What this is

This is a standalone Rust desktop rewrite of my older C# WinForms SCADA side project for a clean-energy heating trainer. The legacy application used C#, WinForms, ADO.NET/Microsoft SQL Server, and S7.Net 0.17.0 to communicate with a Siemens S7-200 SMART PLC.

The Rust rewrite explores the same domain with a native desktop UI, an owned async worker, S7Comm transport, SQL Server support, configuration, persistence, and deterministic loopback testing.

## Current status

This is a **work-in-progress portfolio demonstration**, not a production-certified SCADA system.

| Area | Current state |
|---|---|
| Loopback demo | **Working** — login, process mimic, configuration, history/user dialogs, controls, polling and graceful shutdown |
| UI | **In progress** — core workflows are implemented and tested; visual polish and continued usability work remain |
| MSSQL / SQL Server | **In progress and not live-verified** — the parameterized `tiberius` repository exists, but the demo uses an in-memory repository; no live SQL Server integration test has passed yet |
| Siemens S7-200 SMART | **In progress and not live-verified** — protocol behavior matches captured S7.Net requests, but only a loopback simulator has been tested; no physical PLC/HIL test has been performed |
| Production readiness | **No** — alarms, production hardening, long-run testing, deployment review and physical PLC validation are outside this showcase snapshot |

The original C# project had no alarm table, trend chart, CSV/PDF export, report scheduler, or PLC program download feature. Those features were not invented for this showcase.

## What is verified in this snapshot

- The original C# reference remains unchanged.
- DB1 decoding matches values generated directly by the legacy `thinger.DataConvertLib` assembly, including float bit patterns.
- A transparent request recorder captured the same 23 S7 requests from C# S7.Net and the Rust client: COTP connect, Setup Communication, one DB1 read, and 20 bit-write requests covering all five control points.
- The 23 captured requests match byte-for-byte.
- Automated tests cover configuration, authentication, user CRUD, history, save cadence, control addresses, timeouts, reconnect behavior, server loss, database-write failure, graceful shutdown, and headless UI workflows.
- The release executable is native and imports only Windows system DLLs. It does not require .NET, C#, Visual Studio, or Python at runtime.

## Run the interactive demo

This package is intended for Windows reviewers. The demo deliberately uses only an in-memory database and an S7Comm server bound to `127.0.0.1`.

1. Double-click `run-simulator.cmd`.
2. Enter any non-empty temporary local password when prompted.
3. Log in as `FixtureAdmin` using the same password.
4. Select **System Start** to begin simulated PLC polling.
5. Explore parameter settings, history, user management, pump controls, and the outlet-valve confirmation flow.

Equivalent PowerShell command:

```powershell
$env:SCADA_SIM_PASSWORD = '<temporary local password>'
.\rust_scada.exe --simulate
```

The simulator password is created only for that running process. No credential is embedded in the executable or README.

## Important limitations

### MSSQL is not live-verified

The Rust source includes a parameterized SQL Server repository compatible with the legacy `HeatingControlDB` schema. It has compiled and the non-database workflows use the same repository contract, but a live SQL Server instance was not available for the final integration run.

Do not describe this snapshot as having passed a real MSSQL integration test.

### Physical S7-200 SMART is not verified

The Rust client reproduces the captured S7.Net request bytes and works against an in-process S7Comm server. No real S7-200 SMART PLC was connected, no PLC output was written during development, and no HIL test was performed.

Do not use this snapshot to control production equipment.

### UI remains in progress

The functional workflows have automated headless UI coverage and the executable has been run interactively in loopback mode. The visual design and responsive polish are still being refined.

## Safety design

- `run-simulator.cmd` starts `--simulate`; traffic is restricted to the loopback simulator.
- Real-PLC transport mode is read-only unless `--enable-plc-writes` is explicitly supplied.
- No production PLC address, production database, or legacy credential is included in this package.
- The real-SQL launch path reads its connection string only from `SCADA_DB_CONNECTION`.
- System Stop and window close shut down polling and the backend worker without sending PLC run/stop commands.

## Technical snapshot

- **UI:** Rust, `eframe` / `egui` 0.38
- **Runtime:** Tokio background worker
- **S7 transport:** `s7comm` 0.1 with a documented local parity patch to match S7.Net 0.17 request bytes
- **MSSQL:** `tiberius` with rustls
- **Configuration:** Big5-compatible `PLCinfo.ini`
- **Tests:** Rust unit/integration tests, C#-generated DB1 fixture, wire recorder comparison, and headless AccessKit UI tests
- **Supported control points:** inlet pump, make-up pump, gas pump, circulation pump, and outlet valve

The source snapshot is under `source/`. It contains no C# archive, no old `App.config`, no SQL credentials, and no production data.

## Source and tests

The prebuilt executable is the quickest way to review the project. To inspect or rebuild the source, install a current Rust toolchain and the native linker prerequisites for your platform, then run:

```powershell
cd source
cargo test
cargo build --release
```

The package omits build output. `PLCinfo.ini` in the package root is the loopback-safe configuration.

## Package contents

- `rust_scada.exe` — prebuilt native Windows showcase executable
- `run-simulator.cmd` — double-click launcher for loopback mode
- `PLCinfo.ini` — loopback-safe S7-200 SMART configuration
- `source/` — Rust source, tests, UI assets, examples and vendored `s7comm` patch
- `SHA256SUMS.txt` — integrity hashes for the delivered files

## Asset and provenance note

This is a technical portfolio snapshot derived from a personal learning project. Some UI images came from the learning materials used with the original C# demonstration and should be replaced or their redistribution rights confirmed before any commercial or broader public product release.

The legacy C# source, external course archive, local work logs, and original database configuration are intentionally not included.
