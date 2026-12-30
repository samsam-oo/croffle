import { t, type PlainKey } from "../../i18n";

interface NodeState {
  /** What it is called, in the language of the app now. */
  readonly text: string;
  /** The color of its dot. */
  readonly dot: string;
}

function state(name: PlainKey, dot: string): NodeState {
  return {
    get text() {
      return t(name);
    },
    dot,
  };
}

/**
 * The states of the node on this computer that the app reports, named as in
 * `native/src/managed.rs`.
 */
export const NODE_STATES: Readonly<Record<string, NodeState>> = {
  off: state("shell.node.off", "bg-idle"),
  stopped: state("shell.node.stopped", "bg-idle"),
  connecting: state("shell.node.connecting", "bg-muted-foreground"),
  ready: state("shell.node.ready", "bg-success"),
  busy: state("shell.node.busy", "bg-success"),
  waiting: state("shell.node.waiting", "bg-warning"),
  denied: state("shell.node.denied", "bg-warning"),
  error: state("shell.node.error", "bg-destructive"),
  removed: state("shell.node.removed", "bg-warning"),
  orphan: state("shell.node.orphan", "bg-warning"),
  unsupported: state("shell.node.unsupported", "bg-idle"),
};
