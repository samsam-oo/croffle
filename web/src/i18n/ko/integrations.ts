import type { Area } from "../messages";

export default {
  "integrations.cancel": "취소",
  "integrations.back": "뒤로",
  "integrations.edit": "편집",
  "integrations.keep": "유지",
  "integrations.saving": "저장 중…",
  "integrations.saved": "저장했어요.",

  "integrations.title": "앱",
  "integrations.description": "봇이 사용할 앱 계정과 외부 도구를 연결해요.",
  "integrations.connect": "앱 연결",
  "integrations.full":
    "앱 계정 {max}개를 모두 쓰고 있어요. 추가하려면 하나의 연결을 끊어 주세요.",
  "integrations.loading": "연동 불러오는 중…",
  "integrations.loadFailed": "연동을 불러오지 못했어요.",
  "integrations.refreshFailed": "연동을 새로 고치지 못했어요.",
  "integrations.checkConnection": "엔진 연결을 확인해 주세요.",
  "integrations.setup": "아래 ‘앱 제공자’에서 Composio를 설정해 주세요.",
  "integrations.empty": "아직 앱 계정이 없어요.",
  "integrations.accounts": "앱 계정",

  "integrations.account": "계정",
  "integrations.account.named": "계정 {name}",
  "integrations.account.via": "제공자: {provider}",
  "integrations.account.sheet": "봇, 이름, 로그인",
  "integrations.account.held":
    "Composio에는 아직 연결되어 있어요. 봇은 사용할 수 없어요.",
  "integrations.account.broken":
    "작동하지 않아요. Composio에서 복구한 다음 제거하고 다시 추가해 주세요.",
  "integrations.account.broken.short":
    "작동하지 않아요. Composio에서 복구해 주세요.",
  "integrations.account.expired": "로그인이 만료됐어요. 다시 연결해 주세요.",
  "integrations.account.edit": "{name} 편집",
  "integrations.account.signInAgain": "다시 로그인",
  "integrations.reconnect": "다시 연결",
  "integrations.reconnect.named": "{name} 다시 연결",
  "integrations.label": "이름",
  "integrations.label.save": "이름 저장",
  "integrations.label.taken": "이 이름을 쓰는 {app} 계정이 이미 있어요.",
  "integrations.access": "접근 권한",
  "integrations.access.title": "봇 접근 권한",
  "integrations.access.named": "{name} 접근 권한",
  "integrations.bots": "봇",
  "integrations.bots.named": "{name} 계정을 쓸 봇",
  "integrations.bots.all": "모든 봇",

  "integrations.disconnect": "연결 끊기",
  "integrations.disconnect.named": "{name} 연결 끊기",
  "integrations.disconnect.question": "‘{name}’ 계정의 연결을 끊을까요?",
  "integrations.disconnect.revoke": "제거하고 접근 권한 취소",
  "integrations.disconnect.keepSignIn": "Croffle에서 제거",
  "integrations.disconnect.retry": "{name} 접근 권한 취소 다시 시도",
  "integrations.forget": "지우기",
  "integrations.forget.named": "{name} 지우기",
  "integrations.forget.question":
    "‘{name}’ 계정을 지울까요? 로그인은 Composio에서 직접 삭제해 주세요.",
  "integrations.remove": "제거",
  "integrations.remove.named": "{name} 제거",
  "integrations.remove.question": "‘{name}’ 계정을 Croffle에서 제거할까요?",

  "integrations.added": "‘{name}’ 계정을 추가했어요.",
  "integrations.renamed": "이름을 바꿨어요: {name}",
  "integrations.reconnected": "‘{name}’ 계정을 다시 연결했어요.",
  "integrations.removed": "‘{name}’ 계정을 Croffle에서 제거했어요.",
  "integrations.revoked": "‘{name}’ 계정을 제거하고 접근 권한을 취소했어요.",
  "integrations.leftover.app":
    "‘{name}’ 계정을 제거했어요. {app} 보안 설정에서도 Composio를 제거해 주세요.",
  "integrations.leftover.signIn":
    "{done} 이전 로그인이 Composio에 남아 있으니 Composio에서 삭제해 주세요.",

  "integrations.provider": "제공자",
  "integrations.provider.title": "앱 제공자",
  "integrations.provider.list": "제공자",
  "integrations.provider.named": "제공자 {name}",
  "integrations.provider.project": "{provider} 프로젝트",
  "integrations.provider.accounts": "앱 계정 {count}개",
  "integrations.provider.loading": "제공자 불러오는 중…",
  "integrations.provider.loadFailed": "제공자를 불러오지 못했어요.",
  "integrations.provider.off":
    "연동이 꺼져 있어요. 운영자에게 엔진의 암호화 키를 확인해 달라고 요청해 주세요.",
  "integrations.provider.add": "제공자 추가",
  "integrations.provider.added": "‘{name}’ 제공자를 추가했어요.",
  "integrations.provider.connect": "Composio 연결",
  "integrations.provider.name": "제공자 이름",
  "integrations.provider.name.taken": "이 이름을 쓰는 제공자가 이미 있어요.",
  "integrations.provider.connections": "연결 보기",
  "integrations.provider.connections.named": "{name} 연결 보기",
  "integrations.provider.remove": "제공자 제거",
  "integrations.provider.remove.named": "제공자 {name} 제거",
  "integrations.provider.remove.question":
    "‘{name}’ 제공자를 제거할까요? 키도 삭제돼요.",
  "integrations.provider.remove.questionAccounts":
    "‘{name}’ 제공자를 제거할까요? 키가 삭제되고 다음 계정도 제거돼요: {accounts}",
  "integrations.provider.removed": "‘{name}’ 제공자를 제거했어요.",

  "integrations.key": "API 키",
  "integrations.key.placeholder": "uak_… 또는 ak_…",
  "integrations.key.checking": "키 확인 중…",
  "integrations.key.project": "개발자 프로젝트",
  "integrations.key.project.link": "Composio에서 키 받기",
  "integrations.key.personal.hint":
    "‘composio login’ 명령을 실행한 다음 ~/.composio/user_data.json 파일에서 키를 복사해 주세요.",
  "integrations.key.personal.link": "사용자 API 키 받는 방법",
  "integrations.key.missing": "API 키를 붙여 넣어 주세요.",
  "integrations.key.malformed":
    "API 키 형식이 아닌 것 같아요. 다시 복사해 주세요.",
  "integrations.key.needsPersonal":
    "이 제공자는 Composio For You를 사용해요. 사용자 API 키(uak_…)를 붙여 넣어 주세요.",
  "integrations.key.needsProject":
    "이건 사용자 API 키예요. 이 제공자에는 프로젝트 API 키(ak_…)가 필요해요.",
  "integrations.key.replace": "키 변경",
  "integrations.key.replace.named": "{name} 키 변경",
  "integrations.key.replace.title": "{name} 키 변경",
  "integrations.key.replaced": "‘{name}’ 제공자의 키를 변경했어요.",
  "integrations.organization": "조직",
  "integrations.organization.choose": "조직 선택",
  "integrations.organization.missing": "조직을 선택해 주세요.",

  "integrations.app": "앱",
  "integrations.app.search": "검색 (예: Gmail)",
  "integrations.app.list": "앱",
  "integrations.app.loading": "앱 불러오는 중…",
  "integrations.app.none": "찾는 앱이 없어요.",
  "integrations.app.more": "앱 더 보기",
  "integrations.app.moreFailed": "더 불러오지 못했어요. 다시 시도",

  "integrations.existing": "기존 연결",
  "integrations.existing.loading": "기존 연결 찾는 중…",
  "integrations.existing.loadingMore": "연결 더 찾는 중…",
  "integrations.existing.none.personal": "For You에 연결이 없어요.",
  "integrations.existing.none.project": "이 프로젝트에 연결이 없어요.",
  "integrations.existing.unusable":
    "추가할 수 있는 연결이 없어요. ‘새로 연결’을 이용해 주세요.",
  "integrations.existing.incomplete":
    "일부 연결이 빠져 있을 수 있어요. {problem}",
  "integrations.existing.added": "이미 추가됨",
  "integrations.existing.disabled": "꺼짐",
  "integrations.existing.expired": "만료됨",
  "integrations.existing.pending": "대기 중",
  "integrations.existing.failed": "실패",
  "integrations.existing.unavailable": "사용할 수 없음",
  "integrations.source": "연결",
  "integrations.source.existing": "기존 연결 사용",
  "integrations.source.new": "새로 연결",

  "integrations.new": "새 계정",
  "integrations.new.title": "앱 연결",
  "integrations.new.connect": "{app} 연결",
  "integrations.new.add": "{app} 추가",
  "integrations.new.submit": "계정 추가",
  "integrations.new.checking": "확인 중…",
  "integrations.new.provider.choose": "제공자 선택",
  "integrations.new.provider.gone":
    "이 제공자는 제거됐어요. 다른 제공자를 선택해 주세요.",
  "integrations.new.provider.none":
    "이 제공자는 제거됐어요. 이 창을 닫고 제공자를 추가해 주세요.",
  "integrations.new.provider.back":
    "이 제공자는 제거됐어요. 뒤로 가서 다른 제공자를 선택해 주세요.",
  "integrations.new.addPersonal": "Composio For You 추가",
  "integrations.new.userId": "Composio 사용자 ID",
  "integrations.new.userId.hint": "Composio의 연결 세부 정보에서 볼 수 있어요.",
  "integrations.new.userId.missing": "Composio 사용자 ID를 입력해 주세요.",
  "integrations.new.found": "Composio에 연결된 계정: {detail}",
  "integrations.new.found.unknown":
    "Composio 연결 {detail}의 소유자를 알 수 없어요. 아는 연결일 때만 추가해 주세요.",
  "integrations.new.found.twin": "‘{name}’ 계정도 로그인 이름이 같아요.",
  "integrations.signIn": "{app}에 로그인",
  "integrations.signIn.as": "{identity} 계정으로 로그인해 주세요.",
  "integrations.signIn.preparing": "로그인 준비 중…",
  "integrations.signIn.reconnecting": "다시 연결 중…",
  "integrations.signIn.failed":
    "로그인이 완료되지 않았거나 너무 오래 걸렸어요.",
  "integrations.signIn.otherApp": "다른 앱 선택",
  "integrations.signIn.otherAccount": "다른 계정 사용",
  "integrations.signIn.known":
    "{identity} 계정은 이미 ‘{name}’ 이름으로 연결되어 있어요. 중복된 로그인은 Composio에서 삭제해 주세요.",
  "integrations.signIn.done": "연결된 계정: {identity}",
  "integrations.signIn.done.unknown":
    "{app}에 로그인했지만 어떤 계정인지 알 수 없어요. 방금 직접 로그인했을 때만 추가해 주세요.",
  "integrations.signIn.unconfirmed":
    "같은 계정인지 확인하지 못했어요. 봇이 지정되지 않은 새 계정으로 추가돼요.",

  "integrations.link": "링크: {label}",
  "integrations.link.show": "링크 보기",
  "integrations.link.show.named": "링크 보기: {label}",
  "integrations.link.sent":
    "웹 브라우저로 보냈어요. 아무것도 열리지 않으면 링크를 확인해 주세요.",
  "integrations.link.failed":
    "이 앱에서 웹 브라우저를 열지 못했어요. 링크를 확인해 주세요.",

  "integrations.failure.access": "이 기기에서는 더 이상 연동을 바꿀 수 없어요.",
  "integrations.failure.limited":
    "요청이 너무 많아요. 잠시 뒤 다시 시도해 주세요.",
  "integrations.failure.unavailable":
    "Composio나 엔진에 연결할 수 없어요. 다시 시도해 주세요.",
  "integrations.failure.unknown": "문제가 생겼어요. 다시 시도해 주세요.",
  "integrations.failure.changed":
    "그사이 다른 변경이 있었어요. 다시 시도해 주세요.",
  "integrations.failure.refused":
    "엔진이 변경을 거절했어요. 계정이나 봇이 바뀌었을 수 있어요.",
  "integrations.failure.key":
    "Composio에서 이 제공자의 키를 더 이상 받지 않아요. 키를 변경해 주세요.",
  "integrations.failure.notDeleted":
    "Composio에서 로그인을 삭제하지 못했어요. 다시 시도해 주세요.",
  "integrations.failure.notRevoked":
    "Composio에서 접근 권한을 취소하거나 로그인을 삭제하지 못했어요. 다시 시도해 주세요.",
  "integrations.failure.newKey": "Composio에서 이 키를 거절했어요.",
  "integrations.failure.newKey.organization":
    "Composio에서 이 키나 조직을 거절했어요. 키를 확인하고 다시 시도해 주세요.",
  "integrations.failure.newKey.personal":
    "Composio에서 이 키를 거절했어요. 다시 복사하거나 ‘composio login’ 명령을 실행해 주세요.",
  "integrations.failure.newKey.project":
    "Composio에서 이 키를 거절했어요. dashboard.composio.dev에서 프로젝트 API 키를 복사해 주세요.",
  "integrations.failure.otherUser":
    "같은 Composio 사용자와 조직의 키를 사용해 주세요.",
  "integrations.failure.otherProject":
    "같은 Composio 프로젝트의 키를 사용해 주세요.",
  "integrations.failure.providersFull":
    "요청이 너무 많거나 제공자 {max}개를 모두 쓰고 있어요.",
  "integrations.failure.accountsFull":
    "요청이 너무 많거나 앱 계정 {max}개를 모두 쓰고 있어요.",
  "integrations.failure.duplicate":
    "이름이나 로그인이 같은 계정이 이미 있어요. 다른 이름을 써 주세요.",
  "integrations.failure.signInEnded":
    "이 로그인은 끝났거나 바뀌었어요. 이 창을 닫고 앱을 다시 연결해 주세요.",
  "integrations.failure.import.duplicate":
    "이름이 같은 계정이 있거나 그사이 변경이 있었어요. 다른 이름을 써 주세요.",
  "integrations.failure.import.userId":
    "Composio에서 이 사용자 ID를 확인하지 못했어요. 맞는지 확인해 주세요.",
  "integrations.failure.import.refused":
    "Composio에서 이 연결을 확인하지 못했어요. 뒤로 가서 다시 선택해 주세요.",
} satisfies Area<"integrations">;
