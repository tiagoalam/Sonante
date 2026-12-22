# Public source comparison

This public snapshot is based on public `main` at `01ea674ee556a79e1019614f948b7adc5bbf75f0`. It preserves the public history and applies the changes made between build source commits `0d175e973bd01e8697608a98b26b74d41c3374d2` (0.8.8) and `f8cfba73b845541f2442f284c6bce3ee9490e87f` (0.8.9).

Application source, Remote web source and bundle, Cargo and npm version metadata, the Arch recipe version and the four runtime descriptors under `packaging/distribution-0.8.9` come from the build source. The receipt ledger, the distribution workflow and the packaging gate test come from the gate commit `84050ca86794a2017c67e391549b7fad33a9b210`. Public documentation and packaging notes, including a correction to the 0.8.8 release notes about virtual machine testing, were updated by hand and are not claimed to match the build source byte for byte.

The public snapshot commit is a separate publication commit, not the build source commit. Windows distribution experiments, private CI workflows, internal notes and test records are not part of the public tree.
