import type { Area } from "../messages";

export default {
  "connect.apps": "연결된 앱",
  "connect.apps.loading": "연결된 앱 불러오는 중…",
  "connect.apps.failed": "연결된 앱을 불러오지 못했어요.",
  "connect.apps.retry": "연결된 앱 다시 불러오기",
  "connect.apps.unsupported": "이 엔진에서는 앱을 연결할 수 없어요.",
  "connect.apps.none": "이 봇에 연결된 앱이 없어요.",
  "connect.apps.count": "앱 {count}개 연결됨",
  "connect.apps.refresh": "연결된 앱 새로고침",
  "connect.apps.refreshFailed": "새로고침하지 못했어요.",
  "connect.apps.refreshed": "새로고침했어요.",
  "connect.retry": "다시 시도",
  "connect.refresh": "새로고침",
  "connect.cancel": "취소",

  "connect.url": "MCP 서버 URL",
  "connect.url.insecure":
    "앱을 연결하려면 https:// 주소로 Croffle을 열어 주세요.",
  "connect.url.copy": "URL 복사",
  "connect.url.copied": "복사했어요",
  "connect.url.copied.note": "URL을 복사했어요.",
  "connect.url.refused":
    "복사가 허용되지 않았어요. URL을 직접 선택해 복사해 주세요.",

  "connect.app.unnamed": "이름 없는 앱",
  "connect.app.gone": "연결을 끊은 앱",
  "connect.app.unused": "아직 사용 안 함",
  "connect.app.used": "마지막 사용 {time}",
  "connect.app.chat.never": "채팅 허용 안 함",
  "connect.app.chat.on": "채팅 켜짐, 전체 권한",
  "connect.app.chat.off": "채팅 꺼짐",
  "connect.app.knowledge.on": "지식 검색 켜짐",
  "connect.app.knowledge.off": "지식 검색 꺼짐",
  "connect.app.manage": "관리",
  "connect.app.manageOf": "‘{app}’ 관리",
  "connect.app.settings": "‘{app}’ 설정",
  "connect.app.reconnect": "채팅을 허용하려면 앱을 다시 연결해 주세요.",
  "connect.app.permissions": "‘{app}’ 권한",
  "connect.app.permissions.saved": "권한을 저장했어요.",
  "connect.app.permissions.changed":
    "권한이 그사이 바뀌었어요. 확인하고 다시 시도해 주세요.",
  "connect.app.message": "‘{app}’에 보낼 메시지",
  "connect.app.message.send": "메시지 보내기",
  "connect.app.message.sent": "메시지를 보냈어요.",
  "connect.app.disconnect": "앱 연결 끊기",
  "connect.app.disconnect.question":
    "‘{app}’ 연결을 끊을까요? 이 앱에서 받은 항목도 삭제돼요.",
  "connect.app.disconnect.confirm": "연결 끊기",
  "connect.app.disconnect.keep": "유지",
  "connect.app.disconnected": "‘{app}’ 연결을 끊었어요.",

  "connect.scope.messagesWrite": "나에게 메시지 보내기, 내 메시지에 답장하기",
  "connect.scope.messagesRead": "내가 앱에 보낸 메시지 읽기",
  "connect.scope.chat": "전체 권한으로 봇과 채팅하기",
  "connect.scope.chat.detail":
    "봇이 도구를 쓰고, 컴퓨터를 조작하고, 내 데이터를 바꿀 수 있어요.",
  "connect.scope.information": "내가 검토할 정보 보내기",
  "connect.scope.knowledge": "봇의 기억과 지식 문서 검색하기",
  "connect.scope.tasksCreate": "나에게 작업 요청하기",
  "connect.scope.tasksRead": "요청한 작업의 상태와 결과 읽기",

  "connect.inbox": "앱에서 받은 항목",
  "connect.inbox.noApps": "이 봇에 연결된 앱이 없어서 받은 항목도 없어요.",
  "connect.inbox.empty": "아직 받은 항목이 없어요.",
  "connect.item.message": "{app}의 메시지",
  "connect.item.reply": "{app}의 답장",
  "connect.item.question": "{app}의 이전 질문",
  "connect.item.answer": "봇이 {app}에 보낸 이전 답변",
  "connect.item.information": "{app}에서 보낸 정보",
  "connect.item.task": "{app}의 작업 요청",
  "connect.item.outgoing": "내가 {app}에 보낸 메시지",
  "connect.item.inReplyTo": "답장한 메시지: {text}",
  "connect.item.noReply": "이 앱은 답장을 읽을 권한이 없어서 답장할 수 없어요.",
  "connect.item.showAll": "모두 보기",
  "connect.item.showLess": "간단히 보기",
  "connect.status.pending": "확인 필요",
  "connect.status.done": "완료",
  "connect.status.declined": "거절함",
  "connect.status.dismissed": "닫음",
  "connect.dismiss": "닫기",
  "connect.dismiss.done": "항목을 닫았어요.",
  "connect.decline": "거절",
  "connect.decline.done": "작업을 거절했어요.",
  "connect.reply": "답장",
  "connect.reply.to": "‘{app}’에 답장",
  "connect.reply.send": "답장 보내기",
  "connect.reply.sent": "답장을 보냈어요.",
  "connect.result.for": "‘{app}’에 보낼 결과",
  "connect.result.send": "결과 보내기",
  "connect.result.sent": "결과를 보냈어요.",
  "connect.tooLong": "{size}바이트 이하로 줄여 주세요.",

  "connect.problem.refused":
    "엔진이 받아들이지 않았어요. 비밀번호나 키 같은 비밀 정보는 빼 주세요.",
  "connect.problem.changed":
    "그사이 다른 내용이 바뀌었어요. 새로고침하고 다시 시도해 주세요.",
  "connect.problem.limited":
    "한도에 도달했어요. 일부를 제거하거나 나중에 다시 시도해 주세요.",
  "connect.problem.access":
    "이 기기에서는 더 이상 연결된 앱을 변경할 수 없어요.",
  "connect.problem.unconfirmed":
    "엔진에 연결할 수 없어요. 새로고침해서 변경됐는지 확인해 주세요.",

  "connect.accounts": "연결된 계정",
  "connect.accounts.failed": "연결된 계정을 불러오지 못했어요.",
  "connect.accounts.retry": "연결된 계정 다시 불러오기",
  "connect.accounts.none": "이 봇이 쓸 수 있는 계정이 없어요.",
  "connect.accounts.via": "제공자: {profile}",
  "connect.accounts.repair": "Composio에서 복구 필요",
  "connect.accounts.reconnect": "다시 연결 필요",

  "connect.consent.title": "앱이 연결을 요청했어요",
  "connect.consent.question": "‘{app}’ 연결을 허용할까요?",
  "connect.consent.returning": "‘{app}’ 화면으로 돌아가는 중",
  "connect.consent.checking": "요청 확인 중…",
  "connect.consent.open": "Croffle 열기",
  "connect.consent.unverified": "확인되지 않음",
  "connect.consent.returns": "{host} 주소로 돌아가요",
  "connect.consent.returns.local": "이 기기에 있는 앱으로 돌아가요",
  "connect.consent.bot": "연결할 봇",
  "connect.consent.bot.choose": "봇 선택",
  "connect.consent.bot.missing": "먼저 봇을 선택해 주세요.",
  "connect.consent.bot.none":
    "아직 봇이 없어요. 봇을 만든 다음 앱에서 다시 시작해 주세요.",
  "connect.consent.scopes": "앱에 허용할 일",
  "connect.consent.always": "앱은 봇의 이름을 항상 볼 수 있어요.",
  "connect.consent.sending": "답변 보내는 중…",
  "connect.consent.deny": "거부",
  "connect.consent.allow": "접근 허용",
  "connect.consent.problem.unreachable":
    "엔진에 연결할 수 없어요. 연결을 확인하고 다시 시도해 주세요.",
  "connect.consent.problem.elsewhere":
    "돌아갈 주소가 처음과 달라요. 앱에서 다시 시작해 주세요.",
  "connect.consent.problem.unpaired":
    "이 기기는 더 이상 연결되어 있지 않아요. 다시 연결해 주세요.",
  "connect.consent.problem.full":
    "요청이 너무 많거나 이 봇에 연결된 앱이 너무 많아요.",
  "connect.consent.problem.limited":
    "요청이 너무 많아요. 잠시 뒤 다시 시도해 주세요.",
  "connect.consent.problem.ended":
    "더 이상 유효하지 않은 요청이에요. 앱에서 다시 시작해 주세요.",
  "connect.consent.problem.unavailable":
    "엔진이 요청을 처리하지 못했어요. 다시 시도해 주세요.",
} satisfies Area<"connect">;
