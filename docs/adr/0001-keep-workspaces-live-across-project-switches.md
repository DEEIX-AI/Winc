# Keep workspaces live across project switches

In single-window mode, a native window displays one workspace at a time while each open workspace retains its own live state and receives its own background replies. The existing folder switch closes editors and terminals, which would interrupt running commands and discard in-memory state. Keeping one hidden native window per workspace would preserve that state at the cost of coupling each workspace to its own window and platform callbacks.
