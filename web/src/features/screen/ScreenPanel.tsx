import { Check, Eye, MonitorOff, Pencil, Square, Undo2 } from "lucide-react";
import { type ReactNode, useId, useState } from "react";

import type { Engine, NodeInfo } from "../connection";
import {
  Badge,
  Button,
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
  Checkbox,
} from "../../ui";
import { AddNode } from "./AddNode";
import { ALL_SCOPES, SCOPES, SCREEN, scopeNames } from "./scopes";
import { ScreenViewer } from "./ScreenViewer";

function ScopeChoices({
  value,
  onChange,
  disabled,
}: {
  readonly value: number;
  readonly onChange: (value: number) => void;
  readonly disabled: boolean;
}) {
  return (
    <div className="flex flex-wrap gap-x-4">
      {SCOPES.map(({ bit, label }) => (
        <Checkbox
          key={bit}
          label={label}
          checked={(value & bit) !== 0}
          disabled={disabled}
          onCheckedChange={(checked) => {
            onChange(checked ? value | bit : value & ~bit);
          }}
        />
      ))}
    </div>
  );
}

/**
 * One node with its grant controls. The parent keys it by id and scopes, so
 * a changed grant resets the choices; nothing changes before the engine
 * reports it.
 */
function NodeRow({
  node,
  grant,
  disabled,
}: {
  readonly node: NodeInfo;
  readonly grant: Engine["grant"];
  readonly disabled: boolean;
}) {
  const headingId = useId();
  const pending = node.scopes === 0;
  const [draft, setDraft] = useState(pending ? ALL_SCOPES : node.scopes);
  const [mode, setMode] = useState<"view" | "edit" | "withdraw">("view");
  const name = `Node ${String(node.id)}`;

  let body: ReactNode;
  if (pending) {
    body = (
      <>
        <p className="text-xs text-muted-foreground">
          It can connect but does nothing until you approve it. Clear what it
          should not do.
        </p>
        <ScopeChoices value={draft} onChange={setDraft} disabled={disabled} />
        <Button
          disabled={disabled || draft === 0}
          onClick={() => {
            grant(node.id, draft);
          }}
        >
          <Check aria-hidden="true" className="size-4" />
          Approve node
        </Button>
      </>
    );
  } else if (mode === "edit") {
    body = (
      <>
        <ScopeChoices value={draft} onChange={setDraft} disabled={disabled} />
        <div className="flex flex-wrap gap-2">
          <Button
            disabled={disabled || draft === 0 || draft === node.scopes}
            onClick={() => {
              grant(node.id, draft);
              setMode("view");
            }}
          >
            Save scopes
          </Button>
          <Button
            variant="ghost"
            onClick={() => {
              setDraft(node.scopes);
              setMode("view");
            }}
          >
            Cancel
          </Button>
        </div>
      </>
    );
  } else if (mode === "withdraw") {
    body = (
      <>
        <p className="text-sm text-foreground">
          Withdraw every scope? {name} stays paired and waits for approval
          again.
        </p>
        <div className="flex flex-wrap gap-2">
          <Button
            variant="destructive"
            disabled={disabled}
            onClick={() => {
              grant(node.id, 0);
              setMode("view");
            }}
          >
            Withdraw scopes
          </Button>
          <Button
            variant="ghost"
            onClick={() => {
              setMode("view");
            }}
          >
            Cancel
          </Button>
        </div>
      </>
    );
  } else {
    body = (
      <>
        <p className="text-sm text-muted-foreground">
          Allowed: {scopeNames(node.scopes)}
        </p>
        <div className="flex flex-wrap gap-2">
          <Button
            variant="outline"
            size="sm"
            disabled={disabled}
            onClick={() => {
              setMode("edit");
            }}
          >
            <Pencil aria-hidden="true" className="size-4" />
            Edit scopes
          </Button>
          <Button
            variant="ghost"
            size="sm"
            disabled={disabled}
            onClick={() => {
              setMode("withdraw");
            }}
          >
            <Undo2 aria-hidden="true" className="size-4" />
            Withdraw
          </Button>
        </div>
      </>
    );
  }

  return (
    <div
      role="group"
      aria-labelledby={headingId}
      className="
        flex flex-col items-start gap-2 rounded-xl bg-surface-raised p-3
      "
    >
      <div className="flex flex-wrap items-center gap-2">
        <h3 id={headingId} className="text-sm font-medium text-foreground">
          {name}
        </h3>
        <Badge variant={node.online ? "success" : "outline"} dot>
          {node.online ? "Online" : "Offline"}
        </Badge>
        <Badge variant={pending ? "warning" : "secondary"}>
          {pending ? "Pending approval" : "Approved"}
        </Badge>
      </div>
      {body}
    </div>
  );
}

function NodesCard({ engine }: { readonly engine: Engine }) {
  const disabled = engine.status !== "online";
  return (
    <Card className="bg-transparent">
      <CardHeader className="flex-row items-start gap-2 px-3 pt-0">
        <div className="flex flex-col gap-1">
          <CardTitle>Status</CardTitle>
          <CardDescription>
            Nodes paired with this engine and what they may do.
          </CardDescription>
        </div>
        <AddNode engine={engine} />
      </CardHeader>
      <CardContent className="px-0 pb-0">
        {engine.nodes.length === 0 ? (
          <p className="px-3 text-sm text-muted-foreground">
            No nodes yet. Choose Add node to pair a computer.
          </p>
        ) : (
          <ul className="flex flex-col gap-2">
            {engine.nodes.map((node) => (
              <li key={`${String(node.id)}:${String(node.scopes)}`}>
                <NodeRow node={node} grant={engine.grant} disabled={disabled} />
              </li>
            ))}
          </ul>
        )}
        {disabled ? (
          <p className="px-3 pt-2 text-xs text-muted-foreground">
            Changes are possible once the engine is connected.
          </p>
        ) : null}
      </CardContent>
    </Card>
  );
}

function Placeholder({ text }: { readonly text: string }) {
  return (
    <div
      className="
        flex aspect-video flex-col items-center justify-center gap-2 rounded-xl
        bg-surface-sunken p-4 text-center
      "
    >
      <MonitorOff aria-hidden="true" className="size-5 text-muted-foreground" />
      <p className="text-xs text-muted-foreground">{text}</p>
    </div>
  );
}

function PreviewCard({ engine }: { readonly engine: Engine }) {
  const enabled = engine.status === "online" && engine.key !== "";
  const viewable = engine.nodes.filter(
    (node) => node.online && (node.scopes & SCREEN) !== 0,
  );
  const [chosen, setChosen] = useState<number | null>(null);
  const [viewing, setViewing] = useState<{
    nodeId: number;
    attempt: number;
  } | null>(null);
  const selected = viewable.find((node) => node.id === chosen) ?? viewable[0];
  const available =
    viewing !== null &&
    enabled &&
    viewable.some((node) => node.id === viewing.nodeId);

  let content: ReactNode;
  if (viewing !== null && available) {
    content = (
      <ScreenViewer
        key={`${String(viewing.nodeId)}:${String(viewing.attempt)}`}
        nodeId={viewing.nodeId}
        deviceKey={engine.key}
        onStop={() => {
          setViewing(null);
        }}
        onRetry={() => {
          setViewing({ ...viewing, attempt: viewing.attempt + 1 });
        }}
      />
    );
  } else if (viewing !== null) {
    content = (
      <>
        <Placeholder
          text={`Waiting for node ${String(viewing.nodeId)} to share its screen again.`}
        />
        <Button
          variant="ghost"
          onClick={() => {
            setViewing(null);
          }}
        >
          <Square aria-hidden="true" className="size-4" />
          Stop preview
        </Button>
      </>
    );
  } else if (selected === undefined || !enabled) {
    content = (
      <Placeholder
        text={
          enabled
            ? "No screen to show. Allow Screen on an online node that offers it."
            : "No screen while the engine is offline."
        }
      />
    );
  } else {
    content = (
      <>
        {viewable.length > 1 ? (
          <div
            role="group"
            aria-label="Node to view"
            className="flex flex-wrap gap-2"
          >
            {viewable.map((node) => (
              <Button
                key={node.id}
                variant={node.id === selected.id ? "secondary" : "ghost"}
                size="sm"
                aria-pressed={node.id === selected.id}
                onClick={() => {
                  setChosen(node.id);
                }}
              >
                Node {node.id}
              </Button>
            ))}
          </div>
        ) : null}
        <Placeholder
          text={`Node ${String(selected.id)} can share its screen.`}
        />
        <Button
          onClick={() => {
            setViewing({ nodeId: selected.id, attempt: 0 });
          }}
        >
          <Eye aria-hidden="true" className="size-4" />
          Preview
        </Button>
      </>
    );
  }

  return (
    <Card className="bg-transparent">
      <CardHeader className="px-3 pt-0">
        <CardTitle>Preview</CardTitle>
        <CardDescription>
          Watch a node’s screen. Take over to use it yourself.
        </CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-3 px-0 pb-0">
        {content}
      </CardContent>
    </Card>
  );
}

/** Right panel: node status and grants, then the live screen. */
export function ScreenPanel({ engine }: { readonly engine: Engine }) {
  const headingId = useId();
  return (
    <aside
      aria-labelledby={headingId}
      className="
        flex min-h-0 min-w-0 flex-1 flex-col gap-6 p-3
        lg:overflow-y-auto
      "
    >
      <h2 id={headingId} className="px-3 text-sm font-semibold text-foreground">
        Screen
      </h2>
      <NodesCard engine={engine} />
      <PreviewCard engine={engine} />
    </aside>
  );
}
