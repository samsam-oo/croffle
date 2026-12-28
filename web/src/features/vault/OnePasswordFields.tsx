import { useState } from "react";

import { Button, CheckboxRow, SettingsSelect } from "../../ui";
import { Field as TextField } from "../settings/McpServerForm";
import { Problem } from "../settings/Problem";
import type { CatalogField, Field } from "./api";
import type { Row } from "./FieldEditor";
import { kinds, validOrigin } from "./schema";

interface Selection {
  entry: CatalogField;
  target: number | null;
  field: Field;
}

/** The public field defaults don't copy private titles, section or field IDs. */
function newField(entry: CatalogField, occupied: Set<string>): Field {
  const { kind } = entry;
  const username = kind === "text" && entry.id.toLowerCase() === "username";
  const base = username ? "username" : kind;
  const label = username ? "Username" : kinds[kind];
  let index = 1;
  while (occupied.has(index === 1 ? base : `${base}${String(index)}`)) index++;
  return index === 1
    ? { id: base, label, kind }
    : {
        id: `${base}${String(index)}`,
        label: `${label} ${String(index)}`,
        kind,
      };
}

export interface Destination {
  rows: Row[];
  origin: string;
  onUse: (rows: Row[], origin: string) => void;
}

export function OnePasswordFields({
  entries,
  rows,
  origin,
  onUse,
}: Destination & { entries: CatalogField[] }) {
  const [chosen, setChosen] = useState<Selection[]>([]);
  const [website, setWebsite] = useState(origin);
  const additions = chosen.filter((selection) => selection.target === null);
  const ids = new Set(rows.map(({ field }) => field.id));
  for (const { field } of additions) ids.add(field.id);
  const total = rows.length + additions.length;
  const problem = !validOrigin(website)
    ? "Use an exact HTTPS origin, without a path or trailing slash."
    : total > 16
      ? "An item can have up to 16 fields. Select fewer fields or replace an existing reference."
      : ids.size !== total
        ? "Each field needs a unique ID."
        : null;

  const apply = () => {
    const linked = rows.map((row, key) => {
      const selection = chosen.find(({ target }) => target === row.key);
      return selection
        ? { key, field: row.field, value: selection.entry.reference }
        : { ...row, key };
    });
    for (const { field, entry } of additions) {
      linked.push({ key: linked.length, field, value: entry.reference });
    }
    onUse(linked, website);
  };

  return (
    <form
      autoComplete="off"
      className="flex min-w-0 flex-col gap-3"
      onSubmit={(event) => {
        event.preventDefault();
        if (!problem && chosen.length) apply();
      }}
    >
      <p className="text-sm text-muted-foreground">
        Only references go to the editor. Vault encrypts them when you save.
        Allowed bots see Vault labels and IDs, not values.
      </p>
      {!origin && rows.length === 0 ? (
        <TextField
          label="Website origin"
          type="url"
          placeholder="https://example.com"
          help="For bot access, set the exact HTTPS origin now. Changing it later clears the references."
          autoCapitalize="none"
          spellCheck={false}
          maxLength={512}
          problem={null}
          value={website}
          onChange={(event) => {
            setWebsite(event.target.value);
          }}
        />
      ) : (
        <p className="text-sm wrap-anywhere">
          Destination: <bdi dir="ltr">{origin || "Storage only"}</bdi>
        </p>
      )}
      <div className="flex min-w-0 flex-col gap-1">
        {entries.map((entry) => {
          const selection = chosen.find((choice) => choice.entry === entry);
          const targets = rows.filter(
            ({ field, key }) =>
              (field.kind === "otp") === (entry.kind === "otp") &&
              !chosen.some(
                (choice) => choice !== selection && choice.target === key,
              ),
          );
          const assign = (row?: Row) => {
            const next = {
              entry,
              target: row?.key ?? null,
              field: row?.field ?? newField(entry, ids),
            };
            setChosen(
              selection
                ? chosen.map((choice) => (choice === selection ? next : choice))
                : [...chosen, next],
            );
          };
          const rename = (change: Partial<Field>) => {
            setChosen(
              chosen.map((choice) =>
                choice === selection
                  ? { ...choice, field: { ...choice.field, ...change } }
                  : choice,
              ),
            );
          };
          return (
            <div key={entry.id} className="flex min-w-0 flex-col gap-1">
              <CheckboxRow
                label={entry.label}
                detail={kinds[entry.kind]}
                checked={selection !== undefined}
                disabled={!selection && chosen.length >= 16}
                onCheckedChange={(checked) => {
                  if (checked) {
                    assign(
                      targets.find(
                        ({ field }) =>
                          field.kind === entry.kind && field.id === entry.id,
                      ),
                    );
                  } else {
                    setChosen(chosen.filter((choice) => choice !== selection));
                  }
                }}
              />
              {selection && (
                <div className="flex min-w-0 flex-col gap-2 px-2 pb-2">
                  {targets.length > 0 && (
                    <SettingsSelect
                      aria-label={`Link ${entry.label} to`}
                      value={selection.target ?? "new"}
                      options={[
                        { value: "new", label: "Add a new field" },
                        ...targets.map(({ field, key }) => ({
                          value: key,
                          label: `Replace ${field.label} (${field.id})`,
                        })),
                      ]}
                      onValueChange={(value) => {
                        assign(
                          targets.find(({ key }) => String(key) === value),
                        );
                      }}
                    />
                  )}
                  {selection.target === null && (
                    <div className="grid min-w-0 grid-cols-2 gap-2">
                      <TextField
                        label="Vault label"
                        required
                        maxLength={120}
                        problem={null}
                        value={selection.field.label}
                        onChange={(event) => {
                          rename({ label: event.target.value });
                        }}
                      />
                      <TextField
                        label="Field ID"
                        required
                        maxLength={48}
                        pattern="[A-Za-z][A-Za-z0-9_\-]{0,47}"
                        autoCapitalize="none"
                        spellCheck={false}
                        problem={null}
                        value={selection.field.id}
                        onChange={(event) => {
                          rename({ id: event.target.value });
                        }}
                      />
                    </div>
                  )}
                </div>
              )}
            </div>
          );
        })}
      </div>
      <div
        className="
          sticky bottom-0 z-sticky flex flex-col gap-2 bg-surface-raised py-2
        "
      >
        <Problem>{problem}</Problem>
        <Button type="submit" disabled={chosen.length === 0 || !!problem}>
          Use selected fields
        </Button>
      </div>
    </form>
  );
}
