# Public source comparison

This public snapshot is based on public `main` at `8381473` and preserves the public history. It applies the changes made between build source commits `671b9f77676e4d979a880ebd331f6fe03e21c52e` (0.9.1) and `c59b49f3a53ae9a0910ba4a3b1d5e8974c242d7f` (0.9.2).

Application source, Cargo and npm version metadata, the Arch recipe version and the four runtime descriptors under `packaging/distribution-0.9.2` come from the build source. The receipt ledger, the distribution workflow and the packaging gate test come from the gate commit `cf659bdf95ef57916e3e85e8912aeddd9847e097`. Public documentation and packaging notes were updated by hand and are not claimed to match the build source byte for byte.

The public snapshot commit is a separate publication commit, not the build source commit. Private CI workflows, internal notes and test records are not part of the public tree.
