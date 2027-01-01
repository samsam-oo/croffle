import type { Area } from "../messages";

export default {
  "notifications.title": "알림",
  "notifications.device": "이 기기",
  "notifications.categories": "받을 알림",
  "notifications.categories.hint":
    "친구와의 채팅에 새 메시지가 오면 항상 알려 드려요.",
  "notifications.phone": "휴대폰으로 알리기",
  "notifications.security": "보안 · 키 읽기 알림",
  "notifications.security.hint": "봇이 금고의 키를 읽으면 알려 드려요.",
  "notifications.test": "테스트 알림",
  "notifications.test.hint": "이 기기에 알림이 잘 오는지 확인해요.",
  "notifications.test.action": "테스트 알림 보내기",
  "notifications.test.body":
    "테스트 알림이에요. 이 기기에서 알림을 받을 수 있어요.",
  "notifications.test.sending": "테스트 알림을 보내는 중…",
  "notifications.test.leave":
    "지금 홈 화면으로 나가 주세요. 몇 초 뒤에 보내요. 앱이 열려 있으면 알림이 뜨지 않아요.",
  "notifications.test.sent":
    "테스트 알림을 보냈어요. 잠시 기다려도 뜨지 않으면 이 기기의 알림 설정을 확인해 주세요.",
  "notifications.test.sent.phone":
    "테스트 알림을 보냈어요. Croffle이 열려 있으면 뜨지 않아요. 앱에서 나갔는데도 보지 못했다면 이 기기의 알림 설정을 확인해 주세요.",
  "notifications.test.generic":
    "테스트 알림을 보냈어요. 이 기기에서는 ‘답변 필요’라는 일반 알림으로만 보이고, Croffle이 열려 있으면 뜨지 않아요.",
  "notifications.test.local":
    "이 컴퓨터에 테스트 알림을 보냈어요. 뜨지 않으면 시스템의 알림 설정과 집중 모드를 확인해 주세요.",
  "notifications.test.tab":
    "이 탭에 테스트 알림을 보냈어요. 이 브라우저에서는 탭이 열려 있을 때만 알려 드려요.",
  "notifications.test.tooSoon":
    "보내지 않았어요. {count}초 뒤에 다시 시도해 주세요.",
  "notifications.test.denied":
    "보내지 못했어요. 이 기기에서 Croffle 알림이 허용되지 않았어요.",
  "notifications.test.notConfigured":
    "보내지 못했어요. 이 엔진에는 알림 게이트웨이가 없어요.",
  "notifications.test.notConfigured.web":
    "보내지 못했어요. 이 엔진은 HTTPS에서만 웹 푸시를 보낼 수 있어요.",
  "notifications.test.notEnabled":
    "보내지 못했어요. 먼저 ‘이 기기에 알림’을 켜 주세요.",
  "notifications.test.gone":
    "보내지 못했어요. 이 기기의 알림 등록이 만료돼서 다시 등록하고 있어요. 1분 뒤에 다시 시도해 주세요.",
  "notifications.test.refused":
    "보내지 못했어요. 푸시 서비스가 거부했어요. 엔진의 알림 설정을 확인해 주세요.",
  "notifications.test.unavailable":
    "보내지 못했어요. 푸시 서비스가 바쁘거나 연결되지 않아요. 나중에 다시 시도해 주세요.",
  "notifications.test.unsupported":
    "보내지 못했어요. 여기서는 이 기기로 알림을 받을 수 없어요.",
  "notifications.test.offline": "보내지 못했어요. 먼저 엔진에 연결해 주세요.",
  "notifications.test.old":
    "보내지 못했어요. 테스트 알림을 보내려면 엔진을 업데이트해 주세요.",
  "notifications.test.failed":
    "테스트 알림을 보냈는지 확인하지 못했어요. 오지 않았다면 다시 시도해 주세요.",
  "notifications.notify": "이 기기에 알림",
  "notifications.notify.hint": "앱을 닫아도 이 기기로 알려 드려요.",
  "notifications.notify.hint.windows":
    "창을 닫아도 앱이 켜져 있으면 알려 드려요.",
  "notifications.checking": "확인 중",
  "notifications.unknown": "지금은 알 수 없어요.",
  "notifications.offline": "확인하려면 엔진에 연결해 주세요.",
  "notifications.turnOff": "끄기",
  "notifications.noGateway": "이 엔진에는 알림 게이트웨이가 없어요.",
  "notifications.notSetUp": "설정 안 됨",
  "notifications.tabOnly": "이 탭이 열려 있을 때만 알려 드려요.",
  "notifications.turningOn": "켜는 중…",
  "notifications.turningOff": "끄는 중…",
  "notifications.offlineOn": "켜려면 엔진에 연결해 주세요.",

  "notifications.check.web":
    "웹 푸시를 확인하지 못했어요. HTTPS로 엔진에 접속할 수 있는지 확인해 주세요.",
  "notifications.check.app": "이 기기의 알림 상태를 확인하지 못했어요.",
  "notifications.renew":
    "이 기기를 다시 등록하지 못해서 알림이 오지 않을 수 있어요.",
  "notifications.delivery.windows":
    "Windows에서 알림을 표시하지 못했어요. 설정 → 시스템 → 알림에서 Croffle을 허용해 주세요.",
  "notifications.delivery.mac":
    "이 Mac에서 알림을 표시하지 못했어요. 시스템 설정에서 알림을 확인해 주세요.",
  "notifications.on.android":
    "알림을 켜지 못했어요. 연결 상태와 Google Play 서비스를 확인해 주세요.",
  "notifications.on.web":
    "웹 푸시를 켜지 못했어요. 사이트 권한을 확인해 주세요. Safari에서는 CROFFLE_WEB_PUSH_SUBJECT도 필요해요.",
  "notifications.on.app": "알림을 켜지 못했어요.",
  "notifications.off": "알림을 끄지 못했어요.",
  "notifications.leave":
    "알림은 껐지만 알림 게이트웨이에는 아직 알리지 못했어요.",
  "notifications.denied.windows":
    "Windows 설정 → 시스템 → 알림에서 Croffle을 허용해 주세요.",
  "notifications.denied.web":
    "브라우저 설정에서 이 사이트의 알림을 허용해 주세요.",
  "notifications.denied.android":
    "Android 설정 → 앱 → Croffle → 알림에서 알림을 허용해 주세요.",
  "notifications.denied.mac": "시스템 설정 → 알림에서 Croffle을 허용해 주세요.",
  "notifications.denied.ios": "설정 앱에서 Croffle 알림을 허용해 주세요.",
  "notifications.mismatch":
    "이 앱은 이 엔진의 알림 게이트웨이와 함께 쓸 수 없어요.",
  "notifications.unsupported.web":
    "이 브라우저는 웹 푸시를 지원하지 않아요. iPhone에서는 Croffle을 홈 화면에 추가해 주세요.",
  "notifications.unsupported.app": "이 앱은 알림을 지원하지 않아요.",
  "notifications.unsupported.version":
    "이 버전의 앱은 알림을 받을 수 없어요. 앱을 업데이트해 주세요.",

  "notifications.kind.answer": "답변 필요",
  "notifications.kind.approval": "승인 필요",
  "notifications.kind.scheduled": "예약",
  "notifications.kind.reply": "새 답장",
  "notifications.kind.message": "새 메시지",
  "notifications.kind.inbox": "받은 알림",
  "notifications.openChat": "채팅 열기",
  "notifications.openInbox": "받은 알림 열기",
  "notifications.openChannelApprovals": "채널 승인 열기",
  "notifications.dismiss": "닫기",
  "notifications.quickActions": "빠른 작업",
  "notifications.reply": "답장",
  "notifications.replyTo": "{name}에 답장",
  "notifications.answer": "답변",
  "notifications.yourAnswer": "답변 입력",
  "notifications.yes": "예",
  "notifications.no": "아니요",
  "notifications.choose": "답변 선택",
  "notifications.choices": "선택지",
  "notifications.review": "검토",
  "notifications.openInChat": "채팅에서 열기",
  "notifications.send": "보내기",

  "notifications.failed.reply": "답장을 보내지 못했어요",
  "notifications.failed.answer": "답변을 보내지 못했어요",
  "notifications.problem.notSent":
    "보내지 못했어요. 연결을 확인하고 다시 시도해 주세요.",
  "notifications.problem.oldPairing":
    "이전 연결에서 온 알림이라 아무것도 보내지 않았어요.",
  "notifications.problem.needsChat": "이 질문에는 채팅을 열어 답해 주세요.",
  "notifications.problem.noAnswer": "답변을 입력해 주세요.",
  "notifications.problem.oneLine": "답변을 한 줄로 써 주세요.",
  "notifications.problem.noMessage": "메시지를 입력해 주세요.",
  "notifications.problem.nul": "보내려면 NUL 문자(U+0000)를 지워 주세요.",
  "notifications.problem.tooLong":
    "너무 길어요. 최대 {max}바이트인데 지금 {size}바이트예요.",
  "notifications.problem.command": "명령은 채팅을 열어 보내 주세요.",
  "notifications.problem.choices":
    "선택지를 불러오지 못했어요. 다시 시도해 주세요.",
  "notifications.problem.review": "이 요청은 Croffle을 열어 검토해 주세요.",
  "notifications.problem.unreadable":
    "내용을 읽지 못했어요. 채팅을 열어 다시 보내 주세요.",
  "notifications.problem.openChat": "채팅을 열어 다시 시도해 주세요.",
  "notifications.problem.unknown": "문제가 생겼어요. 다시 시도해 주세요.",
  "notifications.problem.replyLate":
    "보내지 못했어요. 엔진이 제때 응답하지 않았어요.",
  "notifications.problem.answerLate":
    "엔진이 제때 응답하지 않았어요. 다시 시도하기 전에 채팅을 확인해 주세요.",
} satisfies Area<"notifications">;
