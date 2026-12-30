import {
  useRef,
  useState,
  type Dispatch,
  type ReactNode,
  type SetStateAction,
} from "react";

import { t } from "../../i18n";
import { Button, Checkbox, cn, SettingsSelect } from "../../ui";
import { HttpNote } from "../settings/HttpNote";
import { Field as TextField } from "../settings/McpServerForm";
import type { Field, Item, Provider } from "./api";
import { canRetain, fieldLabel, kindTexts, referenceHelp } from "./schema";
import { SecretValueInput } from "./SecretRequestInput";

/** Keep typed values attached to rows, never to editable field IDs. */
interface Row {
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
  source: {
    original: Item | undefined;
    origin: string;
    provider: Provider | undefined;
  };
}) {
  const nextKey = useRef(rows.length);
  const [customize, setCustomize] = useState(
    rows.some((row) => !row.field.label),
  );
  const { provider } = source;
  const options = Object.entries(kindTexts).map(([value, label]) => ({
    value,
    label: t(label),
  }));
  return (
    <>
      <FieldBar>
        <span className="text-sm font-medium">
          {t(provider ? "vault.fields.references" : "vault.fields")}
        </span>
        <Button
          size="sm"
          variant="outline"
          aria-expanded={customize}
          onClick={() => {
            setCustomize(!customize);
          }}
        >
          {t(
            customize ? "vault.fields.hideSettings" : "vault.fields.customize",
          )}
        </Button>
      </FieldBar>
      {provider && (
        <p className="text-sm text-muted-foreground">
          {referenceHelp(provider.kind)}
        </p>
      )}
      {customize && (
        <p className="text-sm text-muted-foreground">
          {t("vault.fields.idHint")}
        </p>
      )}
      {rows.length > 0 && <HttpNote />}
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
          row.reenter === true ||
          !canRetain(
            source.original,
            source.origin,
            provider?.id ?? null,
            field,
          );
        const label =
          fieldLabel(field) ||
          t("vault.fields.unnamed", { number: String(index + 1) });
        const passwordEdit =
          source.original?.provider === null &&
          !provider &&
          field.kind === "password";
        const placeholder = required ? "" : t("vault.fields.keepsSaved");
        return (
          <div
            key={key}
            className={cn(
              "flex min-w-0 flex-col gap-2",
              customize && "rounded-xl border border-border bg-muted p-3",
            )}
          >
            {customize && (
              <>
                <div className="grid min-w-0 grid-cols-2 gap-2">
                  <TextField
                    label={t("vault.fields.label")}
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
                    label={t("vault.fields.id")}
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
                    aria-label={t("vault.fields.typeOf", { label })}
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
                      aria-label={t("vault.fields.remove.named", { label })}
                      onClick={() => {
                        onChange(rows.filter((other) => other !== row));
                      }}
                    >
                      {t("vault.fields.remove")}
                    </Button>
                  )}
                </FieldBar>
              </>
            )}
            <SecretValueInput
              key={`${field.kind}:${field.id}:${field.label}`}
              field={
                provider
                  ? {
                      ...field,
                      label: t("vault.fields.reference", { label }),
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
            {passwordEdit && value !== "" && (
              <Checkbox
                label={t("vault.fields.replace", { label })}
                checked={row.confirmed === true}
                onCheckedChange={(confirmed) => {
                  replace({ confirmed });
                }}
              />
            )}
            {!provider && field.kind === "otp" && (
              <p className="text-xs text-muted-foreground">
                {t("vault.fields.otpHint")}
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
          {t("vault.fields.add")}
        </Button>
      )}
    </>
  );
}
