# Persistent project task notes

When working on the Magit port, read [docs/magit-handoff.md](docs/magit-handoff.md)
(current state and next steps), then [docs/magit-port-notes.md](docs/magit-port-notes.md)
and [docs/magit-parity.md](docs/magit-parity.md). Follow the percentage-based
[completion roadmap](docs/magit-roadmap.md), updating accepted points and the
execution queue in every implementation commit. The user's binding goal is
also specified in [their Magit bindings](docs/magit-user-bindings.md): preserve
the exact normal-state `Space m` suffix layout from their Emacs configuration.
The functional goal is
full parity with https://github.com/magit/magit: menus, options, functionality
and workflow behavior, adapted from Emacs to Fred's Rust component. Global entry
keys live under `Space m`. A Magit-inspired subset or simple Git wrappers do not
satisfy the task. Use the pinned upstream source as the behavioral reference,
track every incomplete feature explicitly, and continue implementation without
repeated permission questions. Preserve the user's uncommitted `notes.md`.

When working on the macOS app, input profiles, or anything that ties the
Emacs-side and Neovim-side features together (commands, leader, menus,
special buffers, help, options), read [docs/fred-roadmap.md](docs/fred-roadmap.md)
first and keep its points, execution queue and log current in every
implementation commit.

When working on the Neovim core port, read
[docs/nvim-core-roadmap.md](docs/nvim-core-roadmap.md) first and keep its
points, execution queue and log, and the `docs/nvim-parity.csv` ledger,
current in every implementation commit. Verify behavior against real Neovim
with `tests/nvim_oracle.rs` (`tools/nvim-oracle.lua`).
