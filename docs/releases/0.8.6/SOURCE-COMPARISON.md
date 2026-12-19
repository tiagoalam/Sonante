# Public source comparison

This public snapshot is based on public `main` at `1140dfc37db5798768225bc1446acccebc6bea88`. It preserves the public commit and prior release history, then applies the approved Linux application source from build source commit `85be6ab1dc4a417510cb39cfed9635680aea7934`.

The Linux application source, Remote web source and embedded assets, Android source (unchanged from public main), Cargo and npm inputs, Vite and TypeScript configuration, SQLite catalog path dependency, Arch recipe, and the four official Linux runtime descriptors are retained. The package admission ledger and the Debian preinstall script are included under `packaging/distribution-0.8.6/`. The installer script is unchanged from public main.

The public snapshot commit is a separate publication commit. It is not represented as the build source commit. Windows distribution experiments, private CI workflows and internal notes, private logs and preservation directories, worktrees, personal paths, and credentials are excluded. Prior public release documentation remains preserved.
