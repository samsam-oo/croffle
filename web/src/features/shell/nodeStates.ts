interface NodeState {
  readonly text: string;
  /** The color of its dot. */
  readonly dot: string;
}

/**
 * The states of the node on this computer that the app reports, named as in
 * `native/src/managed.rs`.
 */
export const NODE_STATES: Readonly<Record<string, NodeState>> = {
  off: { text: "Off", dot: "bg-idle" },
  stopped: { text: "Stopped", dot: "bg-idle" },
  connecting: { text: "Connecting…", dot: "bg-muted-foreground" },
  ready: { text: "Running", dot: "bg-success" },
  busy: { text: "Running, in use", dot: "bg-success" },
  waiting: { text: "Waiting for approval", dot: "bg-warning" },
  denied: { text: "No shared access", dot: "bg-warning" },
  error: { text: "Needs attention", dot: "bg-destructive" },
  removed: { text: "Removed", dot: "bg-warning" },
  orphan: { text: "Setup not finished", dot: "bg-warning" },
  unsupported: { text: "Needs macOS 14 or later", dot: "bg-idle" },
};
