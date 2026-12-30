import { RefreshCw } from "lucide-react";
import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";

import { t, type PlainKey } from "../../i18n";
import {
  Button,
  Checkbox,
  SettingsSelect,
  type SettingsSelectProps,
} from "../../ui";
import type { NodeInfo } from "../connection";
import { listNodes } from "../connection/http";
import { displayLabels } from "../labels";
import { nodeLabel } from "../screen/nodeLabel";
import { FILES } from "../screen/scopes";
import { Problem } from "../settings/Problem";
import {
  discoverNodeBots,
  loadNodeFiles,
  nodeBotLabels,
  nodeImportProblem,
  type NodeBot,
} from "./nodeImport";
import { isMausBot } from "./openMausBot";

interface Props {
  readonly engineKey: string;
  readonly onLocalChange: (local: boolean) => void;
  readonly onFiles: (files: readonly File[]) => void;
  readonly onPendingChange?: (pending: boolean) => void;
  readonly onSourceChange?: () => void;
}

type Options = SettingsSelectProps["options"];

/** The nodes whose files can be read, under their names among all of them. */
function nodeOptions(nodes: readonly NodeInfo[]): Options {
  const labels = displayLabels(nodes, nodeLabel);
  return nodes
    .filter(
      ({ online, effective }) => online && ((effective ?? 0) & FILES) !== 0,
    )
    .map((node) => ({
      value: node.id,
      label: t("bots.source.node", {
        name: labels.get(node.id) ?? nodeLabel(node),
      }),
    }));
}

/** By position, as the home folder's own ID is empty. */
function botOptions(
  bots: readonly NodeBot[],
  labels: ReadonlyMap<string, string>,
): Options {
  return [
    { value: "", label: t("bots.detect.choose"), disabled: true },
    ...bots.map(({ id }, index) => ({
      value: String(index),
      label: labels.get(id) ?? id,
    })),
  ];
}

/** Always offer Local, even while waiting on the engine. */
function SourceSelect({
  engineKey,
  value,
  onChange,
}: {
  readonly engineKey: string;
  readonly value: string;
  readonly onChange: (source: string) => void;
}) {
  const field = useId();
  const [revision, setRevision] = useState(0);
  /** Null while they are listed. */
  const [nodes, setNodes] = useState<readonly NodeInfo[] | "failed" | null>(
    null,
  );

  useEffect(() => {
    const controller = new AbortController();
    void listNodes(
      engineKey,
      AbortSignal.any([controller.signal, AbortSignal.timeout(30_000)]),
    ).then(
      (listed) => {
        if (!controller.signal.aborted) setNodes(listed.nodes);
      },
      () => {
        if (!controller.signal.aborted) setNodes("failed");
      },
    );
    return () => {
      controller.abort();
    };
  }, [engineKey, revision]);

  const found = nodes === null || nodes === "failed" ? [] : nodeOptions(nodes);
  let hint: PlainKey | null = null;
  if (nodes === null) hint = "bots.source.finding";
  else if (nodes === "failed") hint = "bots.source.nodesFailed";
  else if (!found.length) hint = "bots.source.noNodes";
  return (
    <>
      <div className="flex items-center justify-between gap-2">
        <label
          className="
            text-sm font-medium text-foreground
            max-lg:text-base
          "
          htmlFor={field}
        >
          {t("bots.source.title")}
        </label>
        <Button
          variant="ghost"
          size="sm"
          className="px-2"
          disabled={nodes === null}
          onClick={() => {
            if (value !== "" && value !== "local") onChange("");
            setNodes(null);
            setRevision((previous) => previous + 1);
          }}
        >
          <RefreshCw aria-hidden="true" className="size-4" />
          {t("bots.source.refresh")}
        </Button>
      </div>
      <div
        className="
          flex min-w-0 flex-col
          *:*:w-full *:*:justify-between *:*:py-2
        "
      >
        <SettingsSelect
          id={field}
          aria-label={t("bots.source.title")}
          mobileField
          value={value}
          options={[
            { value: "", label: t("bots.source.choose"), disabled: true },
            { value: "local", label: t("bots.source.local") },
            ...found,
          ]}
          onValueChange={onChange}
        />
      </div>
      {value === "" && hint !== null ? (
        <p role="status" className="text-muted-foreground">
          {t(hint)}
        </p>
      ) : null}
    </>
  );
}

/** List computers when import opens, search only the one the user picks. */
export function NodeImportSource({
  engineKey,
  onLocalChange,
  onFiles,
  onPendingChange,
  onSourceChange,
}: Props) {
  const field = useId();
  const [source, setSource] = useState("");
  const [bots, setBots] = useState<readonly NodeBot[]>([]);
  const [choice, setChoice] = useState("");
  const [hint, setHint] = useState<PlainKey | null>(null);
  const [history, setHistory] = useState(false);
  const [problem, setProblem] = useState<PlainKey | null>(null);
  const [busy, setBusy] = useState<"search" | "files" | null>(null);
  const active = useRef<AbortController | null>(null);
  useLayoutEffect(() => () => active.current?.abort(), [engineKey]);

  function resetConsent() {
    onSourceChange?.();
    setHistory(false);
    setProblem(null);
  }

  function cancel() {
    active.current?.abort();
    if (busy === "files") onPendingChange?.(false);
    setBusy(null);
  }

  function chooseSource(next: string) {
    cancel();
    resetConsent();
    setSource(next);
    setChoice("");
    setBots([]);
    setHint(null);
    if (next === "") return;
    onLocalChange(next === "local");
    if (next === "local") return;

    const controller = new AbortController();
    active.current = controller;
    setBusy("search");
    void discoverNodeBots(engineKey, Number(next), controller.signal).then(
      ({ bots: found, truncated }) => {
        if (controller.signal.aborted) return;
        setBusy(null);
        setBots(found);
        setChoice(found.length === 1 ? "0" : "");
        setHint(
          truncated
            ? found.length
              ? "bots.detect.some"
              : "bots.detect.limit"
            : found.length
              ? null
              : "bots.detect.none",
        );
      },
      () => {
        if (controller.signal.aborted) return;
        setBusy(null);
        setHint("bots.detect.failed");
      },
    );
  }

  const nodeSelected = source !== "" && source !== "local";
  const selected = choice === "" ? undefined : bots[Number(choice)];
  const labels = nodeBotLabels(bots);
  const maus = selected !== undefined && isMausBot(selected.id);
  const loading = busy === "files";

  function load() {
    if (selected === undefined) return;
    const controller = new AbortController();
    active.current = controller;
    setBusy("files");
    setProblem(null);
    onPendingChange?.(true);
    void loadNodeFiles(
      engineKey,
      Number(source),
      selected.id,
      history,
      controller.signal,
    ).then(
      (files) => {
        if (controller.signal.aborted) return;
        setBusy(null);
        onPendingChange?.(false);
        if (files.length === 0) {
          setProblem(
            history || maus ? "bots.load.emptyBot" : "bots.load.emptyNoHistory",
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

  return (
    <div className="flex min-w-0 flex-col gap-4 text-sm">
      <div className="flex min-w-0 flex-col gap-2">
        <SourceSelect
          engineKey={engineKey}
          value={source}
          onChange={chooseSource}
        />
      </div>
      {busy === "search" ? (
        <p role="status" className="text-muted-foreground">
          {t("bots.detect.finding")}
        </p>
      ) : nodeSelected ? (
        <>
          {bots.length > 1 ? (
            <div
              className="
                flex min-w-0 flex-col gap-2
                *:*:w-full *:*:justify-between *:*:py-2
              "
            >
              <label
                className="
                  text-sm font-medium text-foreground
                  max-lg:text-base
                "
                htmlFor={`${field}-detected`}
              >
                {t("bots.detect.title")}
              </label>
              <SettingsSelect
                id={`${field}-detected`}
                mobileField
                disabled={loading}
                value={choice}
                options={botOptions(bots, labels)}
                onValueChange={(value) => {
                  resetConsent();
                  setChoice(value);
                }}
              />
            </div>
          ) : selected !== undefined ? (
            <p className="truncate font-medium">{labels.get(selected.id)}</p>
          ) : null}
          {hint === null ? null : (
            <p role="status" className="text-muted-foreground">
              {t(hint)}
            </p>
          )}
          {bots.length === 0 ? (
            <Button
              size="sm"
              variant="secondary"
              onClick={() => {
                chooseSource(source);
              }}
            >
              {t("bots.detect.again")}
            </Button>
          ) : (
            <>
              {maus ? null : (
                <Checkbox
                  className="font-medium"
                  label={t("bots.load.history")}
                  checked={history}
                  disabled={loading || selected === undefined}
                  onCheckedChange={(checked) => {
                    onSourceChange?.();
                    setHistory(checked);
                    setProblem(null);
                  }}
                />
              )}
              {loading ? (
                <>
                  <Button size="sm" variant="secondary" onClick={cancel}>
                    {t("bots.load.node.cancel")}
                  </Button>
                  <span role="status" className="text-muted-foreground">
                    {t("bots.load.node.loading")}
                  </span>
                </>
              ) : (
                <Button
                  className="self-start"
                  disabled={selected === undefined}
                  onClick={load}
                >
                  {t("bots.load.node")}
                </Button>
              )}
              <Problem>{problem && t(problem)}</Problem>
            </>
          )}
        </>
      ) : null}
    </div>
  );
}
