# Public source comparison

This public snapshot is based on public `main` at `fecc717de1de6e01a0b6cf2bb8f5da3f1d27f1ed`. It preserves the public history and applies the changes made between build source commits `f8cfba73b845541f2442f284c6bce3ee9490e87f` (0.8.9) and `d23c98002d31363a23c709d363c7e30079dca19c` (0.9.0).

Application source, Cargo and npm version metadata, the Arch recipe version and the four runtime descriptors under `packaging/distribution-0.9.0` come from the build source. The receipt ledger, the distribution workflow and the packaging gate test come from the gate commit `dc866674952893ace73413f1248f0cae0b4b87ad`. Public documentation and packaging notes were updated by hand and are not claimed to match the build source byte for byte.

The public snapshot commit is a separate publication commit, not the build source commit. Private CI workflows, internal notes and test records are not part of the public tree.
