# SAMP BitStream Crash Fix — Rust core (Fase 8)

> **Rust core equivalent** for [samp-server-rust](https://github.com/NathanKanaeru/samp-rust),
> clean-room from the public README (original source not read). The
> original plugin patches BitStream read overruns
> (`ReadBits`/`Read`/`ReadBool`) in the Windows SA-MP server; in the
> Rust server that bug class is closed in the core BitStream itself —
> bounds-checked reads, checked offset arithmetic, DynStr lengths
> validated before allocation. Source:
> [`rust/crates/samp-server-protocol`](rust/crates/samp-server-protocol)
> (`src/bitstream.rs`), QA: 4 malformed-packet tests; see
> [`rust/crates/samp-server-protocol/QA-LEDGER-bscrashfix.md`](rust/crates/samp-server-protocol/QA-LEDGER-bscrashfix.md).
> 0 natives, 0 forwards, nothing for scripts to install.
>
> Credits: original plugin by **AmyrAhmady / open.mp team**. No licence
> file in the original repo; none claimed here. Fork of
> [AmyrAhmady/samp-bscrashfix](https://github.com/AmyrAhmady/samp-bscrashfix);
> original docs below.

---

## SAMP BitStream Crash Fix
This plugin fixes the issue with BitStream read overruns for functions `BitStream::ReadBits`, `BitStream::Read`, and `BitStream::ReadBool` (only on windows)

Please go to https://github.com/AmyrAhmady/samp-bscrashfix/releases and download latest version

All you need to do is to copy the plugin file and paste it into your `plugins\` folder and add it to your `server.cfg`

**Note:** open.mp is not affected by this exploit.


**We still strongly advise and recommend you all to migrate your servers to open.mp. open.mp servers are fully backward compatible with samp clients so you do not have to worry about your players, all you have to worry is your safety and server security since open.mp contains numerous security, game behavior, and scripting fixes!**

- ### open.mp team
