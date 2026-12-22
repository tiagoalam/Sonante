# Public source comparison

This public snapshot is based on public `main` at `4085d6ca1161273e3d83510f2f6aebaa55f8abd5`. It preserves the public history and applies the changes made between build source commits `104eb015a8744a25024c3f9f425a8c0b79e5890b` (0.8.7) and `0d175e973bd01e8697608a98b26b74d41c3374d2` (0.8.8).

Application source, Remote web source, SQLite catalog, Cargo and npm version metadata, the Arch recipe version and the four runtime descriptors under `packaging/distribution-0.8.8` come from the build source. The receipt ledger, the distribution workflow and the packaging tests come from the gate commit `f6f2ef5d2e632a24ef61ffb714555b3b3edaaae7`. Public documentation and packaging notes were updated by hand and are not claimed to match the build source byte for byte.

The public snapshot commit is a separate publication commit, not the build source commit. Windows distribution experiments, private CI workflows, internal notes and test records are not part of the public tree.
