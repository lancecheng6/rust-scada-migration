# Rust SCADA - Windows Runtime Showcase

> **AI collaboration disclosure**
>
> This is an AI-assisted portfolio project. The original application was an
> older personal C# WinForms SCADA project. The human project owner supplied the
> legacy source, defined the migration requirements, made safety and product
> decisions, performed manual GUI checks, reviewed changes, and approved the
> merged work. Codex/AI and other AI coding tools assisted with source analysis,
> architecture, implementation, tests, review, and documentation. The result is
> a human-directed, human-AI collaboration, not entirely hand-written Rust.

This repository contains a runtime-only preview of a standalone Rust rewrite of
a personal C# Siemens S7-200 SMART SCADA application. It intentionally includes
only the files needed to run the reviewed Windows build. Source code, build
tooling, the original C# archive, database files, and credentials are not
included.

## Latest release

- Executable source commit: `c05ff1d173849e6c35a1d61bf8891324a9046e8d`
- Executable SHA-256: `91c2932a617fef7a03601a66f4a01d80f1584cbc87d773a7c2c6eef1962e8169`
- Platform: Windows 10 or Windows 11 x64
- Runtime: self-contained native executable; no .NET runtime, Visual Studio,
  Python, or C# assembly is required

## UI and interaction updates

The Rust desktop UI has been moved closer to the original C# WinForms
application. Recent work includes:

- Correcting the native frameless-window boundary that caused visible `OK`
  buttons and their pointer hit regions to disagree. Message and confirmation
  dialogs now share one modal implementation with a reliable visible button.
- Treating an explicit `OK` click as the confirmation action. Cancelling an
  informational dialog with `Esc`, the backdrop, or the close action does not
  send a pending PLC command.
- Fixing the Login window at `430 x 330` logical pixels and the Main window at
  `1422 x 1000` logical pixels. The larger Main window is placed inside the
  active monitor's usable work area instead of retaining the Login position.
- Preserving frameless dragging, minimize/restore handling, a readable selected
  username in the dark login drop-down, and safe behavior around resize and
  window-style transitions.

Automated tests cover modal pointer behavior, fixed sizes, work-area placement,
window style handling, and the supported UI workflows. Structural UI parity
with the original C# layout is tested and historically measured at about 89.59%
aligned screenshot similarity. Exact WinForms glyph and custom-control pixel
parity remains partial.

## MSSQL connectivity

The application can connect to a compatible Microsoft SQL Server database.
Supply the connection string only through `SCADA_DB_CONNECTION`; the repository
contains no database server, database files, connection string, or credentials.

The database must contain the legacy-compatible schema:

- `dbo.SysAdmin`: `LoginId int IDENTITY PRIMARY KEY`, `LoginName varchar(100)`,
  `LoginPwd varchar(20)`, and `RoleName varchar(20)`.
- `dbo.ActualData`: `Id int IDENTITY PRIMARY KEY`, `InsertTime datetime`, and
  `varchar(10)` measurement columns `PressureIn`, `PressureOut`, `TempIn`,
  `TempOut`, `PressureBoiler`, `LevelBoiler`, `TempBoiler`, and `LevelTank`.
- Administrator authorization expects the role text `Administrator`.

MSSQL behavior was verified on a manually controlled, isolated SQL Server 2022
Express test instance in the private project. That verification covered schema
compatibility, authentication, parameterized CRUD, history queries,
`varchar(10)` numeric storage, case-insensitive collation, disconnect errors,
and C#/Rust query-result parity. The scripts, live test, connection data, and
evidence remain private and are not included in this runtime package. This has
not been validated against a production database.

The legacy schema stores passwords as plaintext `varchar(20)`. Use only
disposable test accounts and synthetic data.

## PLC migration status

The PLC connection path and physical validation are still under active
development. A physical Siemens S7-200 SMART PLC/HIL test has not been
performed, and no production PLC has been connected or modified.

Historical loopback captures from the private project compared C# S7.Net
0.17.0 with the patched Rust client: 23 of 23 requests matched byte-for-byte,
including COTP setup, one DB1 read, and all 20 bit-write requests for the five
start/stop control points. This verifies the recorded protocol bytes, not a
physical PLC connection.

The captured traces, C# oracle, and private evidence are not included in this
runtime package. The bundled `PLCinfo.ini` is loopback-safe: `127.0.0.1`, CPU
type `S7200Smart`, rack `0`, and slot `0`.

## Current status

The program remains under continuous optimization. UI refinement, broader
robustness checks, remaining migration work, and physical PLC validation are
not complete.

| Area | Status |
|---|---|
| Loopback showcase | Working: login, process mimic, controls, polling, history/users, and graceful shutdown |
| UI | Recent native-window and layout fixes are tested; exact WinForms pixel parity remains partial |
| MSSQL | Can connect to a compatible instance; verified on an isolated test database, not in production |
| Siemens S7-200 SMART | Protocol bytes match historical C# captures on loopback; physical PLC connectivity and HIL testing are pending |
| Production readiness | No; this build must not be used to control production equipment |

## Run the loopback demo

Loopback is the primary and safest way to review the runtime build. It uses an
in-memory user/history repository and an S7Comm simulator bound only to
`127.0.0.1`.

1. Keep `run-simulator.cmd`, `rust_scada.exe`, and `PLCinfo.ini` together.
2. Double-click `run-simulator.cmd`.
3. Enter any non-empty temporary local password when prompted. Use a disposable
   value because the console input is not masked.
4. Log in with username `FixtureAdmin` and the same temporary password.
5. Select **System Start** to begin simulated polling.
6. Select **Exit** to shut down the application normally.

The launcher runs:

```text
rust_scada.exe --simulate --config PLCinfo.ini
```

Equivalent PowerShell command from this folder:

```powershell
$env:SCADA_SIM_PASSWORD = 'YOUR_TEMPORARY_PASSWORD'
.\rust_scada.exe --simulate --config .\PLCinfo.ini
Remove-Item Env:SCADA_SIM_PASSWORD
```

The binary contains no default simulator password. The simulator can update
only its in-memory state and cannot reach a physical PLC.

## Run in MSSQL mode

Without `--simulate`, the executable creates the SQL-backed repository. Use an
isolated, disposable database that has the required schema:

```powershell
$env:SCADA_DB_CONNECTION = 'Server=YOUR_SQL_SERVER,1433;Database=YOUR_DATABASE;User ID=YOUR_USER;Password=YOUR_PASSWORD;TrustServerCertificate=True'
.\rust_scada.exe --config .\PLCinfo.ini
Remove-Item Env:SCADA_DB_CONNECTION
```

Do not place the real connection string in source files, screenshots, logs, or
issues. The bundled `PLCinfo.ini` still points to loopback, so MSSQL mode can
authenticate and perform database operations while **System Start** will report
that the PLC endpoint is unavailable. Change the PLC endpoint only for an
authorized isolated system.

## PLC write safety

Real-PLC mode is read-only by default. State-changing control writes require
the explicit `--enable-plc-writes` switch:

```powershell
.\rust_scada.exe --config .\PLCinfo.ini --enable-plc-writes
```

Use that switch only after confirming the PLC address, wiring, stop conditions,
and physical consequences on an owner-authorized isolated system. The guard is
not a production safety system.

## Package contents

| Path | Purpose |
|---|---|
| `rust_scada.exe` | Windows x64 release executable built from the recorded source commit |
| `PLCinfo.ini` | Big5-compatible loopback configuration |
| `run-simulator.cmd` | Double-click launcher for the credential-free loopback workflow |
| `.gitattributes` | Preserves checksummed file bytes and line endings after Git checkout |
| `SHA256SUMS.txt` | SHA-256 manifest for every delivered file except the manifest itself |
| `README.md` | This guide |

The Rust source snapshot, C# archive, private repository history, database
setup files, live-test artifacts, logs, and internal documentation are
intentionally excluded.

## Verify package integrity

From this folder, calculate each file hash and compare it with
`SHA256SUMS.txt`:

```powershell
Get-FileHash .\rust_scada.exe -Algorithm SHA256
```

The hash of the release executable must be:

```text
91c2932a617fef7a03601a66f4a01d80f1584cbc87d773a7c2c6eef1962e8169
```

The executable is not code-signed, so Windows SmartScreen may show an
unsigned-app warning. Continue only when the files came from this intended
repository and their hashes match the manifest.

## Known limitations and safety

- This is a work-in-progress portfolio showcase, not a production SCADA system.
- Do not connect this preview to production equipment.
- PLC migration, physical S7-200 SMART connectivity, and HIL testing are not
  complete.
- Exact pixel-level parity with the C# WinForms UI remains partial.
- Dialogs were tested at native Windows scaling and work-area placement was
  verified at 150% DPI, but every Windows scale and mixed-DPI multi-monitor
  configuration has not been exhaustively validated.
- Database failures depend on correct connection settings, network reachability,
  SQL permissions, and the required schema.
- Some original panel artwork came from learning materials used with the older
  personal project. Confirm redistribution rights before commercial or broader
  public product use.
- System Stop disables polling and closes the S7 session without sending PLC
  output writes. Closing the window stops the worker cleanly.
