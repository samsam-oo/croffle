import { t } from "../../i18n";
import type { NodeInfo } from "../connection";

/**
 * The name a node is shown by: the user's, else the computer's host name.
 * Names may repeat, so a list of nodes goes through `displayLabels`, and
 * anything that selects a node uses its ID. Like `t`, not for `useMemo`.
 */
export function nodeLabel({
  name,
  hostname,
}: Pick<NodeInfo, "name" | "hostname">): string {
  return name ?? hostname ?? t("screen.unnamedNode");
}
