import type { Area } from "../messages";

export default {
  "skills.skill": "스킬",
  "skills.readOnly": "스킬 · 읽기 전용",
  "skills.allBots": "모든 봇",
  "skills.allBots.hint": "나중에 만드는 봇도 사용해요.",
  "skills.thisBot": "이 봇만",
  "skills.selectedBots": "선택한 봇",
  "skills.selectedBots.hint": "직접 고르기",
  "skills.selectedBots.detail":
    "선택한 봇은 같은 내용과 활성화 상태를 함께 사용해요. 만든 봇은 계속 사용할 수 있어요.",
  "skills.activation.selected": "선택한 봇 {count}개가 이 버전을 사용해요.",
  "skills.selectedBots.count": "선택한 봇 {count}",
  "skills.sharing.question": "어떤 봇이 사용할까요?",
  "skills.ownerRemoved": "만든 봇이 삭제됐어요",
  "skills.owner": "{bot} 봇이 만든 스킬",
  "skills.security": "스킬은 작업 방법이에요. 봇의 도구 권한은 바뀌지 않아요.",
  "skills.search": "스킬 이름, 내용, 봇 검색",
  "skills.search.empty": "검색 결과가 없어요.",
  "skills.list.count": "모든 스킬 {count}",
  "skills.list.columns": "적용 범위 · 상태",
  "skills.list.hint": "직접 만든 스킬과 봇이 배운 스킬을 함께 보여요.",
  "skills.status.enabled": "• 활성",
  "skills.status.disabled": "• 꺼짐",
  "skills.back": "모든 스킬",
  "skills.empty": "아직 스킬이 없어요.",
  "skills.enabled": "켜짐",
  "skills.disabled": "꺼짐",
  "skills.switch": "사용",
  "skills.enable": "‘{title}’ 켜기",
  "skills.overridden": "이름이 같은 이 봇의 스킬을 대신 사용해요.",
  "skills.scope.all": "모든 봇이 사용해요. 나중에 만드는 봇도 포함돼요.",
  "skills.scope.one": "봇 하나만 사용해요.",
  "skills.scope.bot": "{bot} 봇만 사용해요.",
  "skills.tooLong":
    "너무 길어서 켜거나 모든 봇에서 쓸 수 없어요. 절차는 {size}바이트, 사용할 때는 512바이트 이하로 줄여 주세요.",
  "skills.incomplete":
    "켜거나 모든 봇에서 쓰려면 사용할 때와 절차를 모두 적어야 해요.",
  "skills.views": "스킬 보기",
  "skills.offline": "스킬을 바꾸려면 엔진에 연결해 주세요.",
  "skills.cancel": "취소",

  "skills.new": "새 스킬",
  "skills.edit": "스킬 편집",
  "skills.edit.action": "편집",
  "skills.title": "제목",
  "skills.title.missing": "제목을 입력해 주세요.",
  "skills.title.long": "제목을 {max}자 이하로 줄여 주세요.",
  "skills.summary": "사용할 때",
  "skills.summary.hint": "봇은 스킬이 필요해질 때까지 제목과 이 설명만 봐요.",
  "skills.summary.missing": "언제 사용할지 적어 주세요.",
  "skills.content": "절차",
  "skills.content.hint": "마크다운, 최대 {size}바이트",
  "skills.content.missing": "절차를 적어 주세요.",
  "skills.shorten": "{size}바이트 이하로 줄여 주세요.",
  "skills.usedBy": "사용할 봇",
  "skills.enableOnSave": "저장하면서 켜기",
  "skills.enableOnSave.hint": "내용을 바꾸면 다시 켤 때까지 꺼져 있어요.",
  "skills.create": "스킬 만들기",
  "skills.creating": "만드는 중…",
  "skills.save": "저장",
  "skills.saving": "저장 중…",
  "skills.form.taken":
    "제목이 같은 공용 스킬이 이미 있어요. 다른 제목을 써 주세요. 입력한 내용은 그대로 있어요.",
  "skills.form.changed":
    "다른 곳에서 스킬이 바뀌었어요. 입력한 내용은 그대로 있으니 확인하고 다시 저장해 주세요.",

  "skills.promote": "모든 봇에서 사용",
  "skills.promote.question": "이 스킬을 모든 봇에서 사용할까요?",
  "skills.promote.detail":
    "나중에 만드는 봇까지 모든 봇이 사용해요. 이름이 같은 자기 스킬이 있는 봇은 그 스킬을 계속 사용해요.",
  "skills.demote": "한 봇에서만 사용…",
  "skills.demote.question": "이 스킬을 한 봇에서만 사용할까요?",
  "skills.demote.detail": "다른 봇은 더 이상 사용하지 않아요.",
  "skills.demote.confirm": "한 봇에서만 사용",
  "skills.bot": "봇",
  "skills.delete": "삭제",
  "skills.delete.question": "이 스킬을 삭제할까요?",
  "skills.delete.one": "이 스킬을 쓰던 봇이 더 이상 사용할 수 없어요.",
  "skills.delete.all": "모든 봇에서 삭제돼요.",
  "skills.delete.confirm": "스킬 삭제",

  "skills.problem.changed":
    "다른 곳에서 스킬이 바뀌었어요. 확인하고 다시 시도해 주세요.",
  "skills.problem.name":
    "제목이 같은 공용 스킬이 이미 있어요. 둘 중 하나의 제목을 먼저 바꿔 주세요.",
  "skills.problem.botName":
    "그 봇에 제목이 같은 스킬이 이미 있어요. 다른 봇을 고르거나 둘 중 하나의 제목을 바꿔 주세요.",
  "skills.problem.access":
    "이 기기에 더 이상 접근 권한이 없어요. 엔진 연결을 확인해 주세요.",
  "skills.problem.refused":
    "엔진이 받아들이지 않았어요. 스킬이 없어졌거나 쓸 수 없는 내용일 수 있어요.",
  "skills.problem.unsupported":
    "이 엔진에서는 아직 할 수 없어요. 엔진을 업데이트해 주세요.",
  "skills.problem.limited":
    "엔진이 거절했어요. 스킬이 너무 길거나 요청이 너무 많았어요.",
  "skills.problem.unconfirmed":
    "엔진의 확인을 받지 못했어요. 스킬을 확인하고 다시 시도해 주세요.",

  "skills.page.description": "스킬마다 사용할 봇을 선택하세요.",
  "skills.page.empty": "아직 스킬이 없어요.",
  "skills.page.empty.hint":
    "여기서 직접 만들거나 봇이 스킬을 배우게 해 주세요.",
  "skills.loading": "스킬 불러오는 중…",
  "skills.created": "스킬을 만들었어요.",
  "skills.demoted": "이제 한 봇의 스킬이에요. 그 봇의 프로필에서 볼 수 있어요.",
  "skills.deleted": "스킬을 삭제했어요.",

  "skills.approvals": "스킬 켜기, 모든 봇에서 사용하기",
} satisfies Area<"skills">;
