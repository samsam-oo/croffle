import type { Area } from "../messages";

export default {
  "skills.skill": "스킬",
  "skills.readOnly": "스킬 · 읽기 전용",
  "skills.allBots": "모든 봇",
  "skills.selectedBots": "선택한 봇",
  "skills.ownerRemoved": "만든 봇이 삭제됐어요",
  "skills.search": "스킬 이름, 내용, 봇 검색",
  "skills.search.empty": "조건에 맞는 스킬이 없어요.",
  "skills.empty": "아직 스킬이 없어요.",
  "skills.enabled": "켜짐",
  "skills.disabled": "꺼짐",
  "skills.switch": "사용",
  "skills.edit.action": "편집",
  "skills.switch.hint": "꺼 두면 봇이 이 스킬을 쓰지 않아요.",
  "skills.usedBy.one": "다른 봇과 공유할 수 있어요.",
  "skills.usedBy.selected": "공유한 봇도 함께 써요.",
  "skills.usedBy.all": "나중에 만드는 봇도 포함돼요.",
  "skills.share": "공유",
  "skills.share.question": "어떤 봇이 쓸까요?",
  "skills.share.question.many": "스킬 {count}개를 어떤 봇이 쓸까요?",
  "skills.share.owner": "만든 봇은 항상 쓸 수 있어요.",
  "skills.share.orphan": "만든 봇이 삭제돼서 봇을 하나 이상 골라야 해요.",
  "skills.share.many":
    "지금 공유 설정을 고른 봇으로 바꿔요. 만든 봇은 항상 쓸 수 있어요.",
  "skills.share.links":
    "공유하면 메모리 연결이 지워지고, 해제해도 안 돌아와요.",
  "skills.share.ownerOnly": "만든 봇만",
  "skills.share.ownerOnly.hint": "공유를 해제해요.",
  "skills.share.maker": "만든 봇",
  "skills.share.all": "모든 봇과 공유",
  "skills.share.bots": "봇 {count}개와 공유",
  "skills.share.stop": "공유 해제",
  "skills.unsaved": "바꾼 내용이 있어요",
  "skills.revert": "되돌리기",
  "skills.saved": "스킬을 저장했어요.",
  "skills.versions": "이전 버전",
  "skills.versions.changed": "{day}에 고쳤어요.",
  "skills.versions.count": "{count}개",
  "skills.enable": "‘{title}’ 켜기",
  "skills.overridden": "이름이 같은 이 봇의 스킬을 대신 사용해요.",
  "skills.tooLong":
    "너무 길어서 켜거나 공유할 수 없어요. 절차는 {size}바이트, 사용할 때는 512바이트 이하로 줄여 주세요.",
  "skills.incomplete": "켜거나 공유하려면 사용할 때와 절차를 모두 적어야 해요.",
  "skills.offline": "스킬을 바꾸려면 엔진에 연결해 주세요.",

  "skills.new": "새 스킬",
  "skills.title": "제목",
  "skills.title.missing": "제목을 입력해 주세요.",
  "skills.title.long": "제목을 {max}자 이하로 줄여 주세요.",
  "skills.summary": "사용할 때",
  "skills.summary.hint": "봇은 스킬이 필요해질 때까지 제목과 이 설명만 봐요.",
  "skills.summary.missing": "언제 사용할지 적어 주세요.",
  "skills.content": "절차",
  "skills.content.missing": "절차를 적어 주세요.",
  "skills.shorten": "{size}바이트 이하로 줄여 주세요.",
  "skills.enableOnSave": "저장하면서 켜기",
  "skills.create": "스킬 만들기",
  "skills.creating": "만드는 중…",
  "skills.save": "저장",
  "skills.saving": "저장 중…",
  "skills.form.taken":
    "제목이 같은 스킬이 이미 있어요. 다른 제목을 써 주세요. 입력한 내용은 그대로 있어요.",
  "skills.form.changed":
    "다른 곳에서 스킬이 바뀌었어요. 입력한 내용은 그대로 있으니 확인하고 다시 저장해 주세요.",

  "skills.bot": "봇",
  "skills.delete": "삭제",
  "skills.delete.question": "이 스킬을 삭제할까요?",
  "skills.delete.one": "이 스킬을 쓰던 봇이 더 이상 사용할 수 없어요.",
  "skills.delete.all": "모든 봇에서 삭제돼요.",
  "skills.delete.confirm": "스킬 삭제",

  "skills.problem.changed":
    "다른 곳에서 스킬이 바뀌었어요. 확인하고 다시 시도해 주세요.",
  "skills.problem.name":
    "제목이 같은 공유 스킬이 이미 있어요. 둘 중 하나의 제목을 먼저 바꿔 주세요.",
  "skills.problem.botName":
    "만든 봇에 제목이 같은 스킬이 이미 있어요. 둘 중 하나의 제목을 먼저 바꿔 주세요.",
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

  "skills.page.empty": "아직 스킬이 없어요.",
  "skills.page.empty.hint":
    "여기서 직접 만들거나 봇이 스킬을 배우게 해 주세요.",
  "skills.loading": "스킬 불러오는 중…",
  "skills.created": "스킬을 만들었어요.",
  "skills.deleted": "스킬을 삭제했어요.",

  "skills.bots.count": "{count}개",
  "skills.column.bots": "쓰는 봇",
  "skills.column.updated": "수정",
  "skills.select": "‘{title}’ 선택",
  "skills.select.page": "이 페이지의 스킬 모두 선택",
  "skills.filter.state": "상태",
  "skills.filter.all": "전체",
  "skills.filter.bot.any": "봇: 모두",
  "skills.sort": "정렬",
  "skills.sort.updated": "최근 수정순",
  "skills.sort.title": "이름순",
  "skills.bulk": "선택한 스킬 관리",
  "skills.bulk.count": "{count}개 선택",
  "skills.bulk.enable": "켜기",
  "skills.bulk.disable": "끄기",
  "skills.bulk.delete.question": "스킬 {count}개를 삭제할까요?",
  "skills.bulk.delete.detail": "쓰던 봇이 더 이상 사용할 수 없어요.",
  "skills.bulk.clear": "선택 해제",
  "skills.bulk.changed": "{count}개를 바꿨어요.",
  "skills.bulk.deleted": "{count}개를 삭제했어요.",
  "skills.bulk.failed.unfit": "{count}개는 너무 길거나 덜 채워져서 그대로예요.",
  "skills.bulk.failed.conflict":
    "{count}개는 다른 곳에서 바뀌었거나 이름이 겹쳐서 그대로예요.",
  "skills.bulk.failed.gone":
    "{count}개는 스킬이나 만든 봇이 삭제돼서 그대로예요.",

  "skills.approvals": "스킬 켜기, 모든 봇에서 사용하기",
} satisfies Area<"skills">;
