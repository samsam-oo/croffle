import {
  useRef,
  useState,
  type Dispatch,
  type ReactNode,
  type SetStateAction,
} from "react";

import { Button, Checkbox, SettingsSelect } from "../../ui";
import { Field as TextField } from "../settings/McpServerForm";
import type { Field, Item, Provider } from "./api";
import { canRetain, kinds, referenceHelp } from "./schema";
import { SecretValueInput } from "./SecretRequestInput";

/** Keep typed values attached to rows, never to editable field IDs. */
export interface Row {
  key: number;
  field: Field;
  value: string;
  reenter?: boolean;
  confirmed?: boolean;
}

export function rowsFor(fields: Field[]): Row[] {
  return fields.map((field, key) => ({ key, field, value: "" }));
}

export function changedValues(rows: Row[]) {
  return Object.fromEntries(
    rows
      .filter((row) => row.value !== "")
      .map((row) => [row.field.id, row.value]),
  );
}

const options = Object.entries(kinds).map(([value, label]) => ({
  value,
  label,
}));

function FieldBar({ children }: { children: ReactNode }) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-2">
      {children}
    </div>
  );
}

export function FieldEditor({
  rows,
  onChange,
  source,
}: {
  rows: Row[];
  onChange: Dispatch<SetStateAction<Row[]>>;
  source?: {
    original: Item | undefined;
    origin: string;
    provider: Provider | undefined;
  };
}) {
  const nextKey = useRef(rows.length);
  const [customize, setCustomize] = useState(
    source === undefined || rows.some((row) => !row.field.label),
  );
  const provider = source?.provider;
  return (
    <>
      <FieldBar>
        <span className="text-sm font-medium">
          {provider ? "Field references" : "Fields"}
        </span>
        {source && (
          <Button
            size="sm"
            variant="outline"
            aria-expanded={customize}
            onClick={() => {
              setCustomize(!customize);
            }}
          >
            {customize ? "Hide field settings" : "Customize fields"}
          </Button>
        )}
      </FieldBar>
      {provider && (
        <p className="text-sm text-muted-foreground">
          Enter references only, never the values.{" "}
          {referenceHelp(provider.kind)} The provider is contacted only at use.
          Nothing is imported, synced or cached.
        </p>
      )}
      {customize && (
        <p className="text-sm text-muted-foreground">
          Use unique field IDs starting with a letter, then letters, digits,
          underscores or hyphens. Labels and IDs are visible to allowed bots.
          Keep secrets out of both.
        </p>
      )}
      {rows.map((row, index) => {
        const { field, value, key } = row;
        const replace = (patch: Partial<Row>) => {
          onChange((current) =>
            current.map((other) =>
              other.key === key ? { ...other, ...patch } : other,
            ),
          );
        };
        const required =
          source !== undefined &&
          (row.reenter === true ||
            !canRetain(
              source.original,
              source.origin,
              provider?.id ?? null,
              field,
            ));
        const label = field.label || `Field ${String(index + 1)}`;
        const passwordEdit =
          source?.original?.provider === null &&
          !provider &&
          field.kind === "password";
        const placeholder = required ? "" : "Leave blank to keep saved entry";
        return (
          <div key={key} className="flex min-w-0 flex-col gap-2">
            {customize && (
              <div className="flex flex-col gap-2 rounded-xl bg-muted p-3">
                <div className="grid min-w-0 grid-cols-2 gap-2">
                  <TextField
                    label="Label"
                    required
                    maxLength={120}
                    problem={null}
                    value={field.label}
                    onChange={(event) => {
                      replace({
                        field: { ...field, label: event.target.value },
                        value: "",
                      });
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
                    value={field.id}
                    onChange={(event) => {
                      replace({
                        field: { ...field, id: event.target.value },
                        value: "",
                      });
                    }}
                  />
                </div>
                <FieldBar>
                  <SettingsSelect
                    aria-label={`Type of ${label}`}
                    value={field.kind}
                    options={options}
                    onValueChange={(kind) => {
                      replace({
                        field: { ...field, kind: kind as Field["kind"] },
                        value: "",
                      });
                    }}
                  />
                  {rows.length > 1 && (
                    <Button
                      variant="ghost"
                      size="sm"
                      aria-label={`Remove ${label}`}
                      onClick={() => {
                        onChange(rows.filter((other) => other !== row));
                      }}
                    >
                      Remove
                    </Button>
                  )}
                </FieldBar>
              </div>
            )}
            {source && (
              <SecretValueInput
                key={`${field.kind}:${field.id}:${field.label}`}
                field={
                  provider
                    ? {
                        ...field,
                        label: `${label} reference`,
                        kind: "concealed",
                      }
                    : { ...field, label }
                }
                required={required}
                maxLength={provider ? 2048 : 128 * 1024}
                value={value}
                placeholder={placeholder}
                onChange={(next) => {
                  replace({ value: next, confirmed: false });
                }}
              />
            )}
            {passwordEdit && (
              <>
                <p className="text-xs text-muted-foreground">
                  Enter or generate a new password. Change it on the website
                  separately before saving here. Vault never shows the saved
                  password.
                </p>
                {value !== "" && (
                  <Checkbox
                    label={`Replace ${label} in Vault only`}
                    checked={row.confirmed === true}
                    onCheckedChange={(confirmed) => {
                      replace({ confirmed });
                    }}
                  />
                )}
              </>
            )}
            {source && !provider && field.kind === "otp" && (
              <p className="text-xs text-muted-foreground">
                Enter the Base32 setup secret, not a code. Uses SHA-1, six
                digits and a 30-second period.
              </p>
            )}
          </div>
        );
      })}
      {customize && rows.length < 16 && (
        <Button
          size="sm"
          variant="outline"
          onClick={() => {
            let number = rows.length + 1;
            while (
              rows.some((row) => row.field.id === `field${String(number)}`)
            )
              number++;
            onChange([
              ...rows,
              {
                key: nextKey.current++,
                field: {
                  id: `field${String(number)}`,
                  label: "",
                  kind: "custom",
                },
                value: "",
              },
            ]);
          }}
        >
          Add field
        </Button>
      )}
    </>
  );
}
