# Public source comparison

This public snapshot is based on public `main` at `12f15ba5e0baafa56e926659cc4335b1be7fd86a`. It preserves the public history and applies the changes made between build source commits `d23c98002d31363a23c709d363c7e30079dca19c` (0.9.0) and `671b9f77676e4d979a880ebd331f6fe03e21c52e` (0.9.1).

Application source, Cargo and npm version metadata, the Arch recipe version and the four runtime descriptors under `packaging/distribution-0.9.1` come from the build source. The receipt ledger, the distribution workflow and the packaging gate test come from the gate commit `16da11f7d40c7ec9fe4b5d0710a7d515678a0580`. Public documentation and packaging notes were updated by hand and are not claimed to match the build source byte for byte.

The public snapshot commit is a separate publication commit, not the build source commit. Private CI workflows, internal notes and test records are not part of the public tree.
