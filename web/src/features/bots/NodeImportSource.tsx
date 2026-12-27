import { RefreshCw } from "lucide-react";
import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";

import {
  Button,
  Checkbox,
  Input,
  SettingsSelect,
  type SettingsSelectProps,
} from "../../ui";
import { listNodes } from "../connection/http";
import { displayLabels } from "../labels";
import { nodeLabel } from "../screen/nodeLabel";
import { FILES } from "../screen/scopes";
import { Problem } from "../settings/Problem";
import {
  discoverNodeFolders,
  loadNodeFiles,
  nodeImportProblem,
  validFolder,
} from "./nodeImport";

interface Props {
  readonly engineKey: string;
  readonly onLocalChange: (local: boolean) => void;
  readonly onFiles: (files: readonly File[]) => void;
  readonly onPendingChange?: (pending: boolean) => void;
  readonly onSourceChange?: () => void;
}

type Options = SettingsSelectProps["options"];
const LOCAL: Options = [
  { value: "", label: "Choose a source", disabled: true },
  { value: "local", label: "Local" },
];
// Neither value can be a relative path. The empty path is the shared root.
const CHOOSE = "/choose";
const OTHER = "/other";
const MENU_LABELS = ["Shared folder", "Other folder…", "Choose a folder"];

function folderOptions(folders: readonly string[]): Options {
  if (!folders.length) return [];
  return [
    { value: CHOOSE, label: "Choose a folder", disabled: true },
    ...folders.map((folder) => ({
      value: folder,
      // Keep real folders distinct from the shared root and menu actions.
      label: MENU_LABELS.includes(folder)
        ? `./${folder}`
        : folder || "Shared folder",
    })),
    { value: OTHER, label: "Other folder…" },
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
  const [sources, setSources] = useState<{
    options: Options;
    hint: string | null;
  } | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    void listNodes(
      engineKey,
      AbortSignal.any([controller.signal, AbortSignal.timeout(30_000)]),
    ).then(
      ({ nodes }) => {
        if (controller.signal.aborted) return;
        const labels = displayLabels(nodes, nodeLabel);
        const options = nodes
          .filter(
            ({ online, effective }) =>
              online && ((effective ?? 0) & FILES) !== 0,
          )
          .map((entry) => ({
            value: entry.id,
            label: `Node · ${labels.get(entry.id) ?? nodeLabel(entry)}`,
          }));
        setSources({
          options: [...LOCAL, ...options],
          hint: options.length
            ? null
            : "No connected node has Files access. Check Settings → Connections → Nodes.",
        });
      },
      () => {
        if (controller.signal.aborted) return;
        setSources({
          options: LOCAL,
          hint: "Could not list nodes. Check your connection and refresh nodes.",
        });
      },
    );
    return () => {
      controller.abort();
    };
  }, [engineKey, revision]);

  const hint = sources === null ? "Finding nodes…" : sources.hint;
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
          Source
        </label>
        <Button
          variant="ghost"
          size="sm"
          className="px-2"
          disabled={sources === null}
          onClick={() => {
            if (value !== "" && value !== "local") onChange("");
            setSources(null);
            setRevision((previous) => previous + 1);
          }}
        >
          <RefreshCw aria-hidden="true" className="size-4" />
          Refresh nodes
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
          aria-label="Source"
          mobileField
          value={value}
          options={sources?.options ?? LOCAL}
          onValueChange={onChange}
        />
      </div>
      {value === "" && hint !== null ? (
        <p role="status" className="text-muted-foreground">
          {hint}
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
  const [folders, setFolders] = useState<Options>([]);
  const [choice, setChoice] = useState(CHOOSE);
  const [manual, setManual] = useState("");
  const [hint, setHint] = useState<string | null>(null);
  const [history, setHistory] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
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
    setManual("");
    setChoice(CHOOSE);
    setFolders([]);
    if (next === "") return;
    onLocalChange(next === "local");
    if (next === "local") return;

    const controller = new AbortController();
    active.current = controller;
    setBusy("search");
    void discoverNodeFolders(engineKey, Number(next), controller.signal).then(
      ({ folders: found, truncated }) => {
        if (controller.signal.aborted) return;
        setBusy(null);
        setFolders(folderOptions(found));
        setChoice(found.length > 1 ? CHOOSE : (found[0] ?? OTHER));
        setHint(
          truncated
            ? "Search limit reached. If your folder is missing, enter its path manually."
            : found.length
              ? null
              : "No bot folders found. Enter a folder to check it directly.",
        );
      },
      () => {
        if (controller.signal.aborted) return;
        setBusy(null);
        setChoice(OTHER);
        setHint(
          "Automatic search unavailable. Enter a folder or update the node.",
        );
      },
    );
  }

  const nodeSelected = source !== "" && source !== "local";
  const folder = choice === OTHER ? manual : choice;
  const invalid = choice === OTHER && !validFolder(manual);
  const loading = busy === "files";

  function load() {
    const controller = new AbortController();
    active.current = controller;
    setBusy("files");
    setProblem(null);
    onPendingChange?.(true);
    void loadNodeFiles(
      engineKey,
      Number(source),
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

  return (
    <div className="flex min-w-0 flex-col gap-2 text-sm">
      <SourceSelect
        engineKey={engineKey}
        value={source}
        onChange={chooseSource}
      />
      {busy === "search" ? (
        <p role="status" className="text-muted-foreground">
          Finding bot folders…
        </p>
      ) : nodeSelected ? (
        <>
          {folders.length ? (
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
                Detected folder
              </label>
              <SettingsSelect
                id={`${field}-detected`}
                mobileField
                disabled={loading}
                value={choice}
                options={folders}
                onValueChange={(value) => {
                  resetConsent();
                  setChoice(value);
                }}
              />
            </div>
          ) : null}
          {hint === null ? null : (
            <p role="status" className="text-muted-foreground">
              {hint}
            </p>
          )}
          {choice === OTHER ? (
            <div className="flex min-w-0 flex-col gap-2">
              <label
                className="
                  text-sm font-medium text-foreground
                  max-lg:text-base
                "
                htmlFor={field}
              >
                Folder on node
              </label>
              <Input
                id={field}
                autoComplete="off"
                autoCapitalize="none"
                spellCheck={false}
                placeholder="Exports/OpenClaw"
                value={manual}
                disabled={loading}
                aria-invalid={invalid}
                aria-describedby={`${field}-hint`}
                onChange={(event) => {
                  resetConsent();
                  setManual(event.target.value);
                }}
              />
              <p id={`${field}-hint`} className="text-xs text-muted-foreground">
                Leave blank for the shared folder. If a folder is protected,
                copy the export to a visible folder first.
              </p>
            </div>
          ) : null}
          <div>
            <Checkbox
              aria-describedby={`${field}-risk`}
              className="gap-2"
              label="Include chat history"
              checked={history}
              disabled={loading || choice === CHOOSE || invalid}
              onCheckedChange={(checked) => {
                onSourceChange?.();
                setHistory(checked);
                setProblem(null);
              }}
            />
            <p id={`${field}-risk`} className="text-xs text-muted-foreground">
              Files pass through the engine before review. History includes full
              chats and any Hermes state.db, which may contain secrets.
            </p>
          </div>
          {loading ? (
            <>
              <Button size="sm" variant="secondary" onClick={cancel}>
                Cancel download
              </Button>
              <span role="status" className="text-muted-foreground">
                Loading node files…
              </span>
            </>
          ) : (
            <Button
              size="sm"
              variant="secondary"
              disabled={choice === CHOOSE || invalid}
              onClick={load}
            >
              Load from node
            </Button>
          )}
          <Problem>
            {invalid
              ? "Use a relative path to an unprotected folder inside the shared root."
              : problem}
          </Problem>
        </>
      ) : null}
    </div>
  );
}
