# minka-time

Scoped notes for `minka-time/`. The root `AGENTS.md` applies here as well, and says how these files
are organised.

- **Days are counted and dates written with `minka-time`** (`minka-time/`, 12/12/2026; std only,
  no clock). `days_from_civil` and `civil_from_days` are Howard Hinnant's algorithms, with
  `days_in_month`, `is_leap` and `weekday` (0 is Monday); `dmy(day, month, year)` is the
  `d/M/yyyy` form. The shell's calendar (`MinkaShell/src/menus.rs`), MinkaSyu's build dates
  (`check.rs`, `compare.rs`) and MinkaThermal's `Date` (`clock.rs`) count with it: each had a copy
  of the arithmetic. What the time is and which zone it is in stay with each app. The ledger
  counts with chrono, and gpuwatchdog reaches the clock only through its `World`.
