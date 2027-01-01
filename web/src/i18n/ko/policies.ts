import type { Area } from "../messages";

export default {
  "policies.approvals": "승인",
  "policies.approvals.name": "승인 설정",
  "policies.approvals.unavailable": "승인 설정을 불러오지 못했어요.",
  "policies.approvals.stale": "승인 설정을 새로 불러오지 못했어요.",
  "policies.approvals.missing": "아직 이 봇의 승인 설정이 없어요.",
  "policies.approvals.mode": "승인 방식",
  "policies.approvals.auto": "자동",
  "policies.approvals.manual": "수동",
  "policies.approvals.custom": "사용자 지정",
  "policies.approvals.commands": "명령과 파일",
  "policies.approvals.commands.hint": "노드에서 위험한 명령 실행, 파일 접근",
  "policies.approvals.mcp": "MCP 도구",
  "policies.approvals.mcp.hint": "서버와 앱의 도구 호출",
  "policies.approvals.mcpSetup": "MCP 설정",
  "policies.approvals.mcpSetup.hint": "서버 추가와 봇 지정, 앱 계정 이름 변경",
  "policies.approvals.computer": "컴퓨터 사용",
  "policies.approvals.computer.hint":
    "노드 입력, 로그인된 브라우저 사용, 웹 접근",
  "policies.approvals.channels": "채널 메시지",
  "policies.approvals.channels.hint":
    "위험한 게시, 업로드, 편집, 삭제와 플랫폼 API 호출",
  "policies.approvals.soul": "성격 변경",
  "policies.approvals.soul.hint": "성격 편집과 연결",
  "policies.approvals.skills": "스킬",
  "policies.approvals.schedules": "예약",
  "policies.approvals.schedules.hint": "예약 만들기와 업그레이드",
  "policies.approvals.bots": "다른 봇에 맡기기",
  "policies.approvals.bots.hint": "다른 봇에 메시지 보내기, 작업 맡기기",
  "policies.approvals.manage": "Croffle 설정",
  "policies.approvals.manage.hint": "봇, 모델, 노드, 채널 등 설정 변경",

  "policies.asking.remembered": "기억한 답변",
  "policies.asking": "되묻는 빈도",
  "policies.asking.name": "되묻는 빈도",
  "policies.asking.unavailable": "지금은 되묻는 빈도를 쓸 수 없어요.",
  "policies.asking.stale": "되묻는 빈도를 새로 불러오지 못했어요.",
  "policies.asking.missing": "이 봇의 되묻는 빈도를 아직 쓸 수 없어요.",
  "policies.asking.autonomous": "적게",
  "policies.asking.autonomous.hint":
    "답 없이는 진행하기 어렵거나, 잘못 짐작하면 손해가 크거나 되돌리기 어려울 때만 물어요. 나머지는 되돌릴 수 있는 쪽으로 정하고 무엇을 정했는지 알려 줘요.",
  "policies.asking.balanced": "보통",
  "policies.asking.balanced.hint":
    "직접 알아낼 수 없고 답에 따라 결과가 크게 달라질 때 물어요.",
  "policies.asking.collaborative": "자주",
  "policies.asking.collaborative.hint":
    "취향, 방향, 범위처럼 중요한 결정마다 추천과 함께 먼저 물어요. 사소한 일은 알아서 정해요.",
  "policies.asking.approvals":
    "되묻기는 승인과 달라요. 무엇을 골라도 승인 설정은 그대로예요.",
  "policies.asking.remembered.hint":
    "같은 것을 다시 묻지 않으려고 봇이 기억한 답이에요. 지우면 필요할 때 다시 물어요.",
  "policies.asking.remembered.none": "아직 기억한 답변이 없어요.",
  "policies.asking.remembered.failed": "기억한 답변을 불러오지 못했어요.",
  "policies.asking.remembered.all": "모두 보기",
  "policies.asking.remembered.count": "{count}개",
  "policies.asking.forget.all": "모두 지우기",
  "policies.asking.forget.one": "‘{question}’ 답변 지우기",
  "policies.asking.forgetting": "지우는 중…",
  "policies.asking.forgotten": "지웠어요.",
  "policies.asking.forget.refused":
    "지우지 못했어요. 엔진이 받아들이지 않았어요.",
  "policies.asking.forget.limited":
    "지우지 못했어요. 변경이 너무 많아요. 잠시 뒤 다시 시도해 주세요.",
  "policies.asking.forget.unreachable":
    "지우지 못했어요. 엔진에 연결할 수 없어요.",

  "policies.permissions": "권한",
  "policies.permissions.name": "권한 설정",
  "policies.permissions.unavailable": "지금은 권한 설정을 쓸 수 없어요.",
  "policies.permissions.stale": "권한 설정을 새로 불러오지 못했어요.",
  "policies.permissions.missing": "이 봇의 권한 설정을 아직 쓸 수 없어요.",
  "policies.permissions.manage": "Croffle 관리",
  "policies.permissions.manage.unsaved":
    "권한 끄기를 저장하지 못했어요. 이 봇은 아직 접근할 수 있어요.",

  "policies.learning": "자동 학습",
  "policies.learning.name": "자동 학습 설정",
  "policies.learning.unavailable": "지금은 자동 학습 설정을 쓸 수 없어요.",
  "policies.learning.stale": "자동 학습 설정을 새로 불러오지 못했어요.",
  "policies.learning.missing": "이 봇의 자동 학습 설정을 아직 쓸 수 없어요.",
  "policies.learning.memory": "기억 학습",
  "policies.learning.dream": "Dream",
  "policies.learning.dream.needsMemory": "기억 학습을 먼저 켜 주세요.",
  "policies.learning.dream.hour": "Dream 시각",
  "policies.learning.dream.zone": "Dream 시간대",
  "policies.learning.dream.zone.local": "내 현지 시간 사용",
  "policies.learning.skills": "스킬 학습",
  "policies.learning.steps": "스킬 검토까지 도구 단계 수",
  "policies.learning.steps.range":
    "{min}부터 {max}까지의 정수를 입력해 주세요.",
  "policies.learning.enable": "새 스킬 바로 켜기",

  "policies.ideas": "아이디어",
  "policies.ideas.loading": "아이디어 불러오는 중…",
  "policies.ideas.loadFailed": "아이디어를 불러오지 못했어요.",
  "policies.ideas.empty": "지난 24시간 동안 나온 아이디어가 없어요.",
  "policies.ideas.stale":
    "바뀌었거나 만료된 아이디어예요. 최신 제안을 확인해 주세요.",
  "policies.ideas.snoozed": "한 시간 동안 숨겼어요.",
  "policies.ideas.dismissed": "이 봇이 이 아이디어를 다시 제안하지 않아요.",
  "policies.ideas.scheduled.new":
    "자동화를 만들었어요. 실행할 때마다 새 채팅을 열어요.",
  "policies.ideas.scheduled.existing":
    "이 봇의 기본 1:1 채팅에서 실행할 자동화를 만들었어요.",
  "policies.ideas.skillSaved": "스킬 초안을 꺼진 상태로 저장했어요.",
  "policies.ideas.schedule": "자동화 만들기",
  "policies.ideas.skill": "스킬 초안 저장",
  "policies.ideas.later": "나중에 (1시간 뒤)",
  "policies.ideas.dismiss": "다시 제안하지 않기",
  "policies.ideas.cancel": "취소",
  "policies.ideas.schedule.prompt": "프롬프트",
  "policies.ideas.schedule.cron": "Cron 표현식",
  "policies.ideas.schedule.cron.hint": "분, 시, 일, 월, 요일 순서예요.",
  "policies.ideas.schedule.zone": "자동화 시간대",
  "policies.ideas.schedule.place": "실행할 채팅",
  "policies.ideas.schedule.place.existing": "기존 채팅",
  "policies.ideas.schedule.place.new": "매번 새 채팅",
  "policies.ideas.schedule.confirm": "이대로 만들기",
  "policies.ideas.skill.title": "스킬 제목",
  "policies.ideas.skill.summary": "요약",
  "policies.ideas.skill.content": "지침",
  "policies.ideas.skill.confirm": "꺼진 상태로 저장",
  "policies.ideas.problem.promptLong":
    "프롬프트를 2,048바이트 이하로 줄여 주세요.",
  "policies.ideas.problem.summaryLong": "요약을 512바이트 이하로 줄여 주세요.",
  "policies.ideas.problem.contentLong":
    "지침을 8,192바이트 이하로 줄여 주세요.",
  "policies.ideas.problem.limited": "이 작업의 한도에 도달했어요.",
  "policies.ideas.problem.schedule":
    "프롬프트, 다섯 항목으로 된 Cron 표현식, 시간대를 확인해 주세요.",
  "policies.ideas.problem.skill": "스킬 제목, 요약, 지침을 확인해 주세요.",
  "policies.ideas.problem.unconfirmed":
    "작업이 됐는지 확인하지 못했어요. 최신 아이디어를 확인하고 다시 시도해 주세요.",
} satisfies Area<"policies">;
