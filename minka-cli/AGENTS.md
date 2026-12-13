# minka-cli

Scoped notes for `minka-cli/`. The root `AGENTS.md` applies here as well, and says how these files
are organised.

- **The pieces of a command line that the windowed apps read the same way are in `minka-cli`**
  (`minka-cli/`, 13/12/2026; std only): the word after a flag (`value`), a flag given twice
  (`once`), an argument that has to be text (`text`), a file's name (`file`) and a picture's
  scale (`scale`, within `SCALES`). MinkaConf's and the ledger window's `cli.rs` read with them,
  and the ledger's core reads `--db` with `file` (`book_named`), so the three say the same
  words for the same mistake.
- **A file's name spelt as a flag is refused** (`file`): `--settings --no-apply` is a file left
  out, and taking `--no-apply` for the file would lose safe mode. A dash alone is a name.
- **What stays in each app:** which flags there are, the usage, and the run itself (`run_as`:
  parse, then a picture, the help or the window with its claim). The two `run_as` are alike in
  shape only: the ledger's takes a `World` and a picture of its can fail as a usage error.
  MinkaSyu's window and `tools/md3e-trial` read their few arguments by hand.
