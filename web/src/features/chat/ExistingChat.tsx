import { History } from "lucide-react";

import { Button } from "../../ui";
import { PlainText } from "./PlainText";

export function ExistingChat({
  title,
  disabled,
  onOpen,
}: {
  readonly title: string;
  readonly disabled: boolean;
  readonly onOpen: () => void;
}) {
  return (
    <Button
      variant="ghost"
      size="sm"
      className="w-full min-w-0 justify-start gap-2 px-2 text-sm"
      disabled={disabled}
      title={title}
      onClick={onOpen}
    >
      <History aria-hidden="true" className="size-4 shrink-0" />
      <span className="shrink-0">Open existing chat</span>
      <bdi className="ml-auto truncate font-normal text-foreground">
        <PlainText text={title} strict />
      </bdi>
    </Button>
  );
}
