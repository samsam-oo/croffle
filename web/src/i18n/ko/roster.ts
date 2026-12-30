import type { Area } from "../messages";

export default {
  "roster.fork.busy": "아직 답장을 쓰고 있어요. 끝난 뒤에 포크해 주세요.",
  "roster.fork.denied":
    "이 기기에서는 채팅을 포크할 수 없어요. 다시 연결한 뒤 시도해 주세요.",
  "roster.fork.failed":
    "채팅을 포크하지 못했어요. 연결을 확인하고 다시 시도해 주세요.",
  "roster.fork.label": "포크",
  "roster.fork.limited":
    "채팅이나 요청이 너무 많아요. 잠시 후 다시 시도해 주세요.",
  "roster.fork.refused": "여기는 포크할 수 없어요.",
  "roster.hidden": "‘{title}’ 채팅을 숨겼어요.",
  "roster.shown": "‘{title}’ 채팅을 다시 표시해요.",
} satisfies Area<"roster">;
