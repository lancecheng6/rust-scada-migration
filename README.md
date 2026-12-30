# Rust SCADA - Windows Runtime Showcase

> **AI collaboration disclosure**
>
> This is an AI-assisted portfolio project. The original application was an
> older personal C# WinForms SCADA project. The project owner supplied the
> legacy source, defined the migration requirements, reviewed decisions,
> identified UI problems, and tested the running application. Codex/AI inspected
> the legacy source, proposed the architecture, generated and refactored Rust
> code, and helped create automated tests. The result is a human-AI
> collaboration, not entirely hand-written Rust.

This repository contains a runtime preview of a standalone Rust rewrite of a
personal C# Siemens S7-200 SMART SCADA application. It intentionally includes
only the files needed to run the reviewed Windows build. Source code, build
tooling, the original C# archive, database files, and credentials are not
included.

## Latest update: UI and MSSQL

This revision moves the Rust desktop UI closer to the original C# WinForms
application. The latest interface fixes include:

- The frameless login and main windows can now be dragged.
- The Login Prompt `OK` button now responds when clicked directly on its visible
  area.
- The selected username is now readable in the dark login drop-down, including
  `FixtureAdmin`.

Automated regression tests cover these interactions. The UI now follows the
original window sizes and dialog layout more closely, although exact pixel
parity with WinForms remains partial.

The application can now connect to Microsoft SQL Server. The MSSQL adapter was
tested against an isolated SQL Server 2022 Express database. Verification
covered the compatible `SysAdmin` and `ActualData` schema, parameterized CRUD,
history queries, `varchar(10)` numeric storage, case-insensitive collation,
disconnect errors, and C#/Rust result parity. This has not been validated
against a production database.

The program is still under continuous optimization. Remaining work includes UI
refinement, additional robustness checks, and broader parity validation.

**Physical PLC connectivity testing has not yet been performed.** Current S7
evidence is limited to a deterministic loopback simulator and byte-for-byte
request comparisons with the C# implementation. No physical Siemens S7-200
SMART PLC/HIL test has been completed.

## Current status

This is a work-in-progress portfolio demonstration, not a production SCADA
system.

| Area | Status |
|---|---|
| Loopback demo | Working - login, process mimic, parameters, history, users, PLC controls, polling, and graceful shutdown |
| UI | Recent adjustments bring it closer to the C# WinForms layout; functional workflows are tested, and optimization continues |
| MSSQL | Can connect to a compatible instance; tested on isolated SQL Server 2022 Express, not in production |
| Siemens S7-200 SMART | Request bytes match C# on loopback; physical PLC connectivity test has not been performed |
| Production readiness | No - this build must not be used to control production equipment |

## Run the loopback demo

This is the simplest way to review the application. It uses an in-memory
user/history store and an S7Comm simulator bound only to `127.0.0.1`.

1. Double-click `run-simulator.cmd`.
2. Enter any non-empty temporary local password when prompted.
3. Log in as `FixtureAdmin` with the same password.
4. Select **System Start** to begin simulated polling.

Equivalent PowerShell command:

```powershell
$env:SCADA_SIM_PASSWORD = '<temporary local password>'
.\rust_scada.exe --simulate
```

The password exists only for that process. No login credential is embedded in
the executable or this repository. The simulator cannot reach a physical PLC.

## Run with SQL Server and PLC transport

Provide a compatible SQL Server database and your own connection string:

```powershell
$env:SCADA_DB_CONNECTION = 'Server=<host>,<port>;Database=HeatingControlDB_VERIFY;User ID=<user>;Password=<password>;TrustServerCertificate=True'
.\rust_scada.exe --config .\PLCinfo.ini
```

`PLCinfo.ini` is the loopback-safe default configuration. Change it only for an
authorized isolated PLC.

Real-PLC mode is read-only by default. State-changing output writes require the
explicit `--enable-plc-writes` switch. Use that switch only on an authorized
isolated system.

## Package contents

- `rust_scada.exe` - prebuilt native Windows executable; no .NET, Visual Studio,
  Python, or MinGW runtime is required
- `run-simulator.cmd` - double-click loopback launcher
- `PLCinfo.ini` - loopback-safe S7-200 SMART configuration
- `SHA256SUMS.txt` - SHA-256 hashes for the delivered files
- `README.md` - this document

To verify the executable:

```powershell
Get-FileHash .\rust_scada.exe -Algorithm SHA256
```

Compare the result with the `rust_scada.exe` entry in `SHA256SUMS.txt`.

## Known limitations and safety

- Do not connect this preview to production equipment.
- Physical S7-200 SMART connectivity and HIL testing are still pending.
- Exact pixel-level parity with the WinForms UI remains partial.
- Some original panel artwork came from learning materials used with the older
  personal project. Confirm redistribution rights before commercial or broader
  public product use.
- System Stop disables polling and closes the S7 session without sending PLC
  output writes. Closing the window stops the worker cleanly.
