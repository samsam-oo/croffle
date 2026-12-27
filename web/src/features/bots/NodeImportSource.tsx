import { Monitor } from "lucide-react";
import { useId, useLayoutEffect, useRef, useState } from "react";

import { Button, Checkbox, Input, SettingsSelect } from "../../ui";
import { listNodes } from "../connection/http";
import { displayLabels } from "../labels";
import { nodeLabel } from "../screen/nodeLabel";
import { FILES } from "../screen/scopes";
import { Problem } from "../settings/Problem";
import { loadNodeFiles, nodeImportProblem, validFolder } from "./nodeImport";

interface Props {
  readonly engineKey: string;
  readonly onFiles: (files: readonly File[]) => void;
  readonly onPendingChange?: (pending: boolean) => void;
  readonly onSourceChange?: () => void;
}

/** Only a deliberate press lists computers; choosing one never reads a file. */
export function NodeImportSource({
  engineKey,
  onFiles,
  onPendingChange,
  onSourceChange,
}: Props) {
  const field = useId();
  const [options, setOptions] = useState<
    { value: number; label: string }[] | null
  >(null);
  const [node, setNode] = useState("");
  const [folder, setFolder] = useState("");
  const [history, setHistory] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState<"list" | "files" | null>(null);
  const active = useRef<AbortController | null>(null);
  useLayoutEffect(() => () => active.current?.abort(), [engineKey]);

  function refresh() {
    onSourceChange?.();
    const controller = new AbortController();
    active.current = controller;
    setBusy("list");
    setProblem(null);
    setNode("");
    setHistory(false);
    setOptions(null);
    void listNodes(
      engineKey,
      AbortSignal.any([controller.signal, AbortSignal.timeout(30_000)]),
    ).then(
      ({ nodes }) => {
        if (controller.signal.aborted) return;
        setBusy(null);
        const labels = displayLabels(nodes, nodeLabel);
        setOptions(
          nodes
            .filter(
              ({ online, effective }) =>
                online && ((effective ?? 0) & FILES) !== 0,
            )
            .map((entry) => ({
              value: entry.id,
              label: labels.get(entry.id) ?? nodeLabel(entry),
            })),
        );
      },
      () => {
        if (controller.signal.aborted) return;
        setBusy(null);
        setProblem(
          "Could not list nodes. Check your connection and try again.",
        );
      },
    );
  }

  function load() {
    const controller = new AbortController();
    active.current = controller;
    setBusy("files");
    setProblem(null);
    onPendingChange?.(true);
    void loadNodeFiles(
      engineKey,
      Number(node),
      folder,
      history,
      controller.signal,
    ).then(
      (files) => {
        if (controller.signal.aborted) return;
        setBusy(null);
        onPendingChange?.(false);
        if (files.length === 0) {
          setProblem(
            "No supported files found. Check the folder or include chat history.",
          );
        } else {
          onFiles(files);
        }
      },
      (error: unknown) => {
        if (controller.signal.aborted) return;
        setBusy(null);
        onPendingChange?.(false);
        setProblem(nodeImportProblem(error));
      },
    );
  }

  const invalid = !validFolder(folder);
  return (
    <div className="flex min-w-0 flex-col gap-2 text-sm">
      <div className="flex flex-wrap items-center gap-2">
        <Button
          size="sm"
          variant="secondary"
          disabled={busy !== null}
          onClick={refresh}
        >
          <Monitor aria-hidden="true" className="size-4" />
          {busy === "list"
            ? "Finding nodes…"
            : options === null
              ? "From node"
              : "Refresh nodes"}
        </Button>
        {options?.length ? (
          <SettingsSelect
            aria-label="Node"
            mobileField
            disabled={busy !== null}
            value={node}
            options={[
              { value: "", label: "Choose a node", disabled: true },
              ...options,
            ]}
            onValueChange={(value) => {
              onSourceChange?.();
              setNode(value);
              setFolder("");
              setHistory(false);
              setProblem(null);
            }}
          />
        ) : null}
      </div>
      {options?.length === 0 ? (
        <p role="status" className="text-muted-foreground">
          No connected node has Files access. Check Settings → Connections →
          Nodes.
        </p>
      ) : null}
      {node !== "" ? (
        <>
          <label htmlFor={field}>Folder on node</label>
          <Input
            id={field}
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
            placeholder="Exports/OpenClaw"
            value={folder}
            disabled={busy !== null}
            aria-invalid={invalid}
            onChange={(event) => {
              onSourceChange?.();
              setFolder(event.target.value);
              setHistory(false);
              setProblem(null);
            }}
          />
          <p className="text-xs text-muted-foreground">
            Enter a path inside the shared folder or leave blank for its root.
            If hidden folders like .openclaw or .hermes are blocked, export to a
            visible folder first.
          </p>
          <Checkbox
            label="Include chat history"
            checked={history}
            disabled={busy !== null}
            onCheckedChange={(checked) => {
              onSourceChange?.();
              setHistory(checked);
              setProblem(null);
            }}
          />
          <p className="text-xs text-muted-foreground">
            Files pass through the engine to this device for review. Including
            history transfers full chat files and any Hermes state.db, which may
            contain secrets.
          </p>
          <div className="flex flex-wrap items-center gap-2">
            {busy === "files" ? (
              <>
                <span role="status">Loading node files…</span>
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={() => {
                    active.current?.abort();
                    setBusy(null);
                    onPendingChange?.(false);
                  }}
                >
                  Cancel download
                </Button>
              </>
            ) : (
              <Button
                size="sm"
                variant="secondary"
                disabled={invalid}
                onClick={load}
              >
                Load from node
              </Button>
            )}
          </div>
        </>
      ) : null}
      <Problem>
        {node !== "" && invalid
          ? "Use a relative folder path without . or .. segments."
          : problem}
      </Problem>
    </div>
  );
}
