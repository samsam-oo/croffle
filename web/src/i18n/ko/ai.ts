import type { Area } from "../messages";

export default {
  "ai.images.about":
    "그림은 Codex 계정으로만 만들 수 있어요. 요청 내용과 참고 그림을 OpenAI로 보내고, 그 계정의 이미지 한도를 써요.",
  "ai.images.accounts": "그림에 쓸 계정",
  "ai.images.add": "계정 추가",
  "ai.images.allAdded": "모든 Codex 계정이 목록에 있어요.",
  "ai.images.auto": "자동",
  "ai.images.auto.hint":
    "이 봇이 쓰는 Codex 계정을 먼저, 그다음 나머지 Codex 계정을 써요.",
  "ai.images.chosen": "계정 고르기",
  "ai.images.full": "계정은 {count}개까지 고를 수 있어요.",
  "ai.images.missing": "이 봇의 이미지 생성 설정을 아직 쓸 수 없어요.",
  "ai.images.name": "이미지 생성 설정",
  "ai.images.noAccounts": "Codex 계정이 아직 없어요.",
  "ai.images.noAccounts.failed": "지금은 계정을 불러올 수 없어요.",
  "ai.images.noAccounts.hint": "그림을 만들려면 AI 계정에서 추가해 주세요.",
  "ai.images.noneLeft": "고른 계정이 없어요.",
  "ai.images.noneLeft.hint":
    "계정을 추가하거나 자동으로 바꿔야 이 봇이 그림을 만들 수 있어요.",
  "ai.images.off": "끔",
  "ai.images.signedOut":
    "로그아웃되어 건너뛰어요. AI 계정에서 다시 로그인해 주세요.",
  "ai.images.stale": "이미지 생성 설정을 새로 불러오지 못했어요.",
  "ai.images.unavailable": "지금은 이미지 생성 설정을 쓸 수 없어요.",
  "ai.images.unsaved": "계정을 고르면 저장돼요.",
  "ai.order.account": "계정 {number}",
  "ai.order.drag": "끌어서 순서 바꾸기",
  "ai.order.fallback": "예비",
  "ai.order.moveDown": "아래로",
  "ai.order.moveDown.label": "{number}번 아래로",
  "ai.order.moveUp": "위로",
  "ai.order.moveUp.label": "{number}번 위로",
  "ai.order.primary": "기본",
  "ai.order.remove": "제거",
  "ai.order.remove.label": "{number}번 제거",
  "ai.order.unchosen": "계정 고르기",
  "ai.policy.limited":
    "저장하지 못했어요. 변경이 너무 많아요. 잠시 뒤 다시 시도해 주세요.",
  "ai.policy.refused": "저장하지 못했어요. 엔진이 이 선택을 받지 않았어요.",
  "ai.policy.replaced": "다른 기기에서 바꿨어요.",
  "ai.policy.retry": "다시 시도",
  "ai.policy.retryLoading": "{name} 다시 불러오기",
  "ai.policy.retrySaving": "{name} 다시 저장",
  "ai.policy.saved": "저장했어요.",
  "ai.policy.saving": "저장 중…",
  "ai.policy.unreachable": "저장하지 못했어요. 엔진에 연결할 수 없어요.",
} satisfies Area<"ai">;
