import { Eye, EyeOff, RefreshCw } from "lucide-react";
import { useCallback, useId, useLayoutEffect, useRef, useState } from "react";

import { Button, cn, Input, Textarea } from "../../ui";
import type { Field } from "./api";

// 24 independent six-bit draws. Retry the whole candidate rather than
// reserving predictable positions for sites that require all four classes.
function generatePassword(): string {
  const bytes = new Uint8Array(18);
  for (;;) {
    crypto.getRandomValues(bytes);
    const password = btoa(String.fromCharCode(...bytes)).replaceAll("/", "!");
    if (
      /[a-z]/.test(password) &&
      /[A-Z]/.test(password) &&
      /\d/.test(password) &&
      /[!+]/.test(password)
    )
      return password;
  }
}

interface ValueProps {
  readonly field: Field;
  readonly value: string;
  readonly onChange: (value: string) => void;
  readonly required?: boolean;
  readonly placeholder?: string | undefined;
  readonly disabled?: boolean;
  /** A bot asked for it, so it may be sensitive whatever its kind says. */
  readonly requested?: boolean;
  readonly enterKeyHint?: "next" | "go";
  readonly maxLength?: number;
}

function readFile(input: HTMLInputElement, onChange: ValueProps["onChange"]) {
  const file = input.files?.[0];
  onChange("");
  if (!file) {
    input.setCustomValidity("");
    return;
  }
  if (file.size === 0 || file.size > 96 * 1024) {
    input.setCustomValidity("Choose a nonempty file up to 96 KB.");
    input.reportValidity();
    return;
  }
  input.setCustomValidity("Loading file…");
  const reader = new FileReader();
  reader.onloadend = () => {
    if (!input.isConnected || input.files?.[0] !== file) return;
    const result = reader.result;
    if (typeof result !== "string") {
      input.setCustomValidity("Couldn’t read file.");
      input.reportValidity();
      return;
    }
    input.setCustomValidity("");
    onChange(result.slice(result.lastIndexOf(",") + 1));
  };
  reader.readAsDataURL(file);
  return reader;
}

/** No form field name: only the explicit device request can send a value. */
export function SecretValueInput({
  field,
  value,
  onChange,
  required = false,
  disabled = false,
  placeholder,
  requested = false,
  enterKeyHint,
  maxLength = 128 * 1024,
}: ValueProps) {
  const id = useId();
  const [show, setShow] = useState(false);
  const { kind, label } = field;
  const multiline = kind === "ssh_key";
  const textarea = multiline && (show || !value);
  // A requesting bot can choose a text field even for a sensitive value. The
  // form leaves `requested` out for an email or username.
  const masked =
    kind !== "file" && (requested || !["text", "url", "email"].includes(kind));
  const control = useRef<HTMLInputElement | HTMLTextAreaElement | null>(null);
  const reader = useRef<FileReader | undefined>(undefined);
  const attach = useCallback(
    (input: HTMLInputElement | HTMLTextAreaElement | null) => {
      if (!input) return;
      control.current = input;
      return () => {
        input.value = "";
        control.current = null;
        reader.current?.abort();
        reader.current = undefined;
      };
    },
    [],
  );
  // Synchronize only the live property. A controlled input also mirrors its
  // value to a DOM attribute (or a textarea text node) and the reset value.
  useLayoutEffect(() => {
    const input = control.current;
    if (input && input.type !== "file" && input.value !== value) {
      input.value = value;
    }
  }, [value, show]);
  const props = {
    id,
    disabled,
    required,
    placeholder,
    autoComplete: "off",
    autoCorrect: "off",
    autoCapitalize: "none",
    spellCheck: false,
    "data-1p-ignore": true,
    "data-lpignore": "true",
    // The menu never copies from it, also while its value shows.
    "data-secret": masked ? "" : undefined,
    maxLength,
    ref: attach,
  };
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <label htmlFor={id} className="text-sm font-medium wrap-anywhere">
        <bdi>{label}</bdi>
      </label>
      <div className="relative flex min-w-0 items-center">
        {kind === "file" ? (
          <Input
            id={id}
            ref={attach}
            type="file"
            required={required}
            disabled={disabled}
            autoComplete="off"
            onChange={(event) => {
              reader.current?.abort();
              reader.current = readFile(event.currentTarget, onChange);
            }}
          />
        ) : textarea ? (
          <Textarea
            {...props}
            className="
              pe-12
              pointer-coarse:pe-16
            "
            rows={3}
            onFocus={() => {
              setShow(true);
            }}
            onChange={(event) => {
              onChange(event.currentTarget.value);
            }}
          />
        ) : (
          <Input
            {...props}
            className={cn(
              masked &&
                `
                  pe-10
                  pointer-coarse:pe-12
                `,
            )}
            type={masked && !show ? "password" : "text"}
            enterKeyHint={enterKeyHint}
            inputMode={
              kind === "url"
                ? "url"
                : kind === "email" ||
                    (kind === "text" && field.id.toLowerCase() === "email")
                  ? "email"
                  : kind === "otp" && requested
                    ? "numeric"
                    : "text"
            }
            onChange={(event) => {
              onChange(event.currentTarget.value);
            }}
            readOnly={multiline}
          />
        )}
        {masked && (
          <Button
            size="icon"
            variant="ghost"
            className={cn(
              "absolute",
              textarea
                ? "inset-e-4"
                : `
                  inset-e-1
                  pointer-coarse:inset-e-0
                `,
            )}
            disabled={disabled}
            aria-label={`${show ? "Hide" : "Show"} ${label}`}
            onClick={() => {
              setShow(!show);
            }}
          >
            {show ? (
              <EyeOff className="size-4" aria-hidden="true" />
            ) : (
              <Eye className="size-4" aria-hidden="true" />
            )}
          </Button>
        )}
      </div>
      {kind === "password" && !requested && (
        <Button
          size="sm"
          className="max-w-full self-start wrap-anywhere whitespace-normal"
          variant="ghost"
          disabled={disabled}
          onClick={() => {
            onChange(generatePassword());
          }}
        >
          <RefreshCw className="size-4 shrink-0" aria-hidden="true" /> Generate
          password
        </Button>
      )}
      {kind === "file" && placeholder && (
        <p className="text-xs wrap-anywhere text-muted-foreground">
          {placeholder}
        </p>
      )}
    </div>
  );
}
