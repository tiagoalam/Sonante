# Public source comparison

This public snapshot is based on public `main` at `043a110` and preserves the public history. It applies the changes made between build source commits `c59b49f3a53ae9a0910ba4a3b1d5e8974c242d7f` (0.9.2) and `f8adba66cba18c1a734f801d5ea224d3d60fab2f` (0.9.3).

Application source, Cargo and npm version metadata, the Arch recipe version and the four runtime descriptors under `packaging/distribution-0.9.3` come from the build source. The receipt ledger, the distribution workflow and the packaging gate test come from the gate commit `fa3aadc330df55e6aadb96a624bc2f115d4f0508`. Public documentation and packaging notes were updated by hand and are not claimed to match the build source byte for byte.

The public snapshot commit is a separate publication commit, not the build source commit. Private CI workflows, internal notes and test records are not part of the public tree.
