# Security

## Reporting a vulnerability

Report security issues privately through GitHub: on this repository's
Security tab, choose "Report a vulnerability". Or email support@locust.lol
with "Security" in the subject. Please do not open a public issue for a
security report.

## Code signing

The Windows installer is not signed yet. The policy for signing it, and how
to report a binary that fails its signature check, is in
[docs/CODE-SIGNING.md](docs/CODE-SIGNING.md).

## What this software is

Locust is a local-first desktop application. It sends no telemetry and
creates no account. Runtimes and models run through the tools and accounts
already on your machine.

Claude Code's permission host and the browser tools use local transports.
Electron uses loopback HTTP. Native uses private Unix sockets and, for
Claude Code's permission bridge on Windows, a private named pipe. Native's
local engine and window callbacks also use private local sockets where
supported. They are for Locust's own processes and their registered runs.

The Buddy receives local agent reports. Its Unix socket and its legacy
loopback listener are local to this computer. The separate listener for
other AI apps is on loopback and is off unless enabled in Settings. Locust
may briefly reserve a loopback port for a cloud computer's local tunnel;
that reservation is not a public service.

The phone's optional Only on this Wi-Fi setting listens on the computer's
network interfaces, rather than just loopback. Requests require the paired
phone's key. Use that setting only on a trusted network and keep your local
firewall enabled. The From anywhere setting instead opens an outgoing
connection to the relay; it opens no phone listener on your computer.

The full service and connection inventory is in [docs/NETWORK.md](docs/NETWORK.md).
