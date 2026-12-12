# minka-note

Scoped notes for `minka-note/`. The root `AGENTS.md` applies here as well, and says how these files
are organised.

- **Log with `minka_note::note!`** (`minka-note/`, 24/11/2026). It takes what `eprintln!` takes
  and writes the line with one write(2); `eprintln!` makes one per piece, costs about four times
  as much, and lets another writer to the file split its line. `log::` and `tracing::` macros
  print nothing in the AntiWebUI apps, which install no logger. The compositor and its Rust
  config log with `tracing`.
