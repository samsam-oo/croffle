import type { Area } from "../messages";

export default {
  "channels.title": "채널",
  "channels.description": "Discord, Slack과 웹훅에서 봇을 만나세요.",
  "channels.connected": "연결된 채널",
  "channels.access.note":
    "허용한 사람은 이 봇의 권한으로 작업을 요청할 수 있어요. 채널 범위와 사용할 기억·도구를 함께 확인해 주세요.",
  "channels.name": "이름",
  "channels.name.taken": "이름이 같은 채널이 이미 있어요.",
  "channels.copy": "복사",
  "channels.copyOf": "{label} 복사",
  "channels.copied": "복사했어요.",
  "channels.copyFailed":
    "복사하지 못했어요. 텍스트를 선택해 두었으니 직접 복사해 주세요.",
  "channels.saving": "저장 중…",
  "channels.checking": "확인 중…",
  "channels.cancel": "취소",
  "channels.keep": "유지",
  "channels.noBots": "아직 봇이 없어요.",
  "channels.answeringBot": "답변하는 봇",
  "channels.belongsTo": "담당 봇",
  "channels.http":
    "HTTP에서는 인증 정보가 암호화되지 않아요. 신뢰할 수 있는 네트워크나 HTTPS를 사용해 주세요.",

  "channels.provider.discord": "Discord",
  "channels.provider.slack": "Slack",
  "channels.provider.incoming": "수신 웹훅",
  "channels.provider.outgoing": "발신 웹훅",

  "channels.list.empty": "아직 채널이 없어요.",
  "channels.list.loading": "채널 불러오는 중…",
  "channels.list.failed": "채널을 불러오지 못했어요.",
  "channels.list.failed.hint": "엔진 연결을 확인해 주세요.",
  "channels.list.stale": "채널을 새로 불러오지 못했어요.",
  "channels.list.open": "{name} 열기, {provider}",
  "channels.list.removedBot": "삭제된 봇",
  "channels.list.removed": "제거했어요: {name}",
  "channels.list.locked":
    "지금은 엔진에 인증 정보를 보관할 수 없어요. 엔진의 암호화 키를 확인해 주세요.",
  "channels.list.full":
    "채널은 {max}개까지 쓸 수 있어요. 추가하려면 하나를 제거해 주세요.",
  "channels.list.needsBot": "먼저 봇을 만들어 주세요.",

  "channels.status.starting": "시작 중",
  "channels.status.off": "끔",
  "channels.status.on": "켬",
  "channels.status.connected": "연결됨",
  "channels.status.connecting": "연결 중",
  "channels.status.reconnecting": "다시 연결 중",
  "channels.status.error": "확인 필요",
  "channels.status.error.discord":
    "Message Content Intent를 켜거나 토큰을 교체해 주세요.",
  "channels.status.error.other":
    "앱 설정을 확인하거나 인증 정보를 교체해 주세요.",
  "channels.status.stopped": "실행 안 됨",
  "channels.status.stopped.help":
    "계속 이 상태라면 이 채널을 추가한 기기의 연결이 해제된 거예요. 인증 정보를 교체해 주세요.",

  "channels.reach.none": "아직 채널 없음",
  "channels.reach.all": "모든 채널",
  "channels.reach.rooms": "채널 {count}개",
  "channels.reach.dm": "1:1 메시지",
  "channels.reach.everyone": "{where}, 모든 사람",
  "channels.reach.blocked": "{reach}, 차단 {number}개",
  "channels.summary.events": "이벤트를 처리하는 봇: {bot}",
  "channels.summary.noSender": "아직 게시할 수 있는 봇 없음",
  "channels.summary.senders": "게시할 수 있는 봇 {count}개",
  "channels.summary.closed": "아직 사용할 수 있는 사람 없음",
  "channels.summary.some": "일부 메시지에 답변",
  "channels.summary.silent": "답변 안 함",
  "channels.summary.everything": "모든 메시지에 답변",
  "channels.summary.mentions": "멘션에 답변",
  "channels.summary.keywords": "키워드에 답변",
  "channels.summary.nothing": "답변할 메시지 없음",
  "channels.summary.dm": "1:1 메시지에 답변",

  "channels.tab.answers": "답변",
  "channels.tab.access": "접근 권한",
  "channels.tab.bots": "봇",
  "channels.tab.events": "이벤트",
  "channels.tab.setup": "설정",
  "channels.tab.unsaved": ", 저장 안 됨",

  "channels.step.noSender": "아직 여기에 게시할 수 있는 봇이 없어요.",
  "channels.step.chooseBots": "봇 고르기",
  "channels.step.noPeople": "아직 이 채널을 사용할 수 있는 사람이 없어요.",
  "channels.step.addPeople": "사람 추가",
  "channels.step.noRooms":
    "봇이 읽을 채널을 추가하거나 1:1 메시지를 켜 주세요.",
  "channels.step.addRoom": "채널 추가",
  "channels.step.silent": "봇이 메시지를 읽지만 아직 답변하지 않아요.",
  "channels.step.noTrigger": "아직 봇이 답변할 메시지가 정해지지 않았어요.",
  "channels.step.setAnswers": "답변 설정",

  "channels.detail.back": "모든 채널",
  "channels.detail.on": "{name} 켜기",
  "channels.detail.settingsOf": "{name} 설정",
  "channels.detail.removedBot": "삭제된 봇",
  "channels.detail.replaced": "인증 정보를 교체했어요.",
  "channels.detail.setup": "기본 정보",
  "channels.detail.limit": "한도",
  "channels.detail.credentials": "인증 정보",
  "channels.detail.tokens": "봇 토큰",
  "channels.instructions": "지침",
  "channels.instructions.long": "저장하지 못했어요. 8KB 이하로 줄여 주세요.",
  "channels.instructions.hook":
    "새 이슈를 요약하고 누가 맡으면 좋을지 제안해 주세요.",
  "channels.instructions.chat":
    "제품에 관한 질문에 답해 주세요. 답변은 짧게 해 주세요.",
  "channels.bots.permissions": "봇 권한",
  "channels.bots.bot": "봇",
  "channels.bots.access": "봇 접근 권한",
  "channels.bots.own": "봇이 스스로 할 수 있는 일",
  "channels.bots.answers": "여기서 답변하는 봇이에요",
  "channels.bots.otherAnswers": "여기서는 다른 봇이 답변해요",
  "channels.events.address": "이벤트를 보낼 주소",
  "channels.events.how": "이벤트를 보내는 방법",
  "channels.events.how.post":
    "JSON 객체를 POST로 보내고, GitHub처럼 X-Hub-Signature-256에 서명을 넣어 주세요.",
  "channels.events.how.id":
    "이벤트마다 새로운 X-GitHub-Delivery 또는 X-Delivery-Id를 붙여 주세요.",
  "channels.events.how.network":
    "기본적으로 사설 네트워크에서만 보낼 수 있어요.",
  "channels.switch.chat":
    "{from} 대신 {to} 봇으로 바꿀까요? 이전 대화와 대기 중인 메시지는 사라져요.",
  "channels.switch.hook":
    "{from} 대신 {to} 봇으로 바꿀까요? 아직 대기 중인 이벤트는 사라져요.",
  "channels.switch.confirm": "봇 바꾸기",
  "channels.remove": "채널 제거",
  "channels.remove.chat": "‘{name}’ 채널을 제거할까요? 토큰과 규칙도 삭제돼요.",
  "channels.remove.incoming":
    "‘{name}’ 채널을 제거할까요? 주소와 서명 비밀값도 삭제돼요.",
  "channels.remove.outgoing": "‘{name}’ 채널을 제거할까요? 주소도 삭제돼요.",
  "channels.remove.confirm": "제거",
  "channels.remove.conflict": "그사이 바뀐 내용이 있어요. 다시 시도해 주세요.",
  "channels.remove.failed": "채널을 제거하지 못했어요. 다시 시도해 주세요.",

  "channels.unsaved.refused":
    "저장하지 못했어요. 엔진이 이 변경을 받지 않았어요. 고치거나 되돌려 주세요.",
  "channels.unsaved.limited":
    "저장하지 못했어요. 변경이 너무 많아요. 잠시 뒤 다시 시도해 주세요.",
  "channels.unsaved.access":
    "저장하지 못했어요. 이 기기에서는 더 이상 채널을 바꿀 수 없어요.",
  "channels.unsaved.unreachable": "저장하지 못했어요. 엔진에 연결할 수 없어요.",
  "channels.unsaved.outdated":
    "저장하지 못했어요. 다른 기기에서 채널이 바뀌었어요.",

  "channels.add": "채널 추가",
  "channels.add.kind": "종류",
  "channels.add.name.example": "팀 서버",
  "channels.add.chooseBot": "봇 고르기",
  "channels.add.appTools": "앱 도구 사용",
  "channels.add.memory": "기억 사용",
  "channels.add.profile": "내 프로필 사용",
  "channels.add.history": "플랫폼 기록 읽기",
  "channels.add.openTo": "사용 범위",
  "channels.add.allRooms": "모든 채널",
  "channels.add.everyone": "모든 사람",
  "channels.add.answers": "답변할 메시지",
  "channels.add.mentions": "멘션과 답장",
  "channels.add.dm": "1:1 메시지",
  "channels.add.own": "스스로 할 수 있는 일",
  "channels.add.own.none": "없음",
  "channels.add.ownOf": "{bot} 봇이 스스로 할 수 있는 일",
  "channels.add.ownOf.unchosen": "봇이 스스로 할 수 있는 일",
  "channels.grant.send": "보내기",
  "channels.grant.react": "반응 달기",
  "channels.grant.history": "기록 읽기",

  "channels.secret.token": "봇 토큰",
  "channels.secret.appToken": "앱 수준 토큰",
  "channels.secret.signing": "서명 비밀값",
  "channels.secret.signing.hint": "지금 복사해 두세요. 다시 표시되지 않아요.",
  "channels.secret.signing.copy": "서명 비밀값 복사",
  "channels.secret.address": "웹훅 주소",
  "channels.secret.replace": "교체",
  "channels.secret.replace.form": "인증 정보 교체",
  "channels.secret.token.missing": "봇 토큰을 붙여 넣어 주세요.",
  "channels.secret.token.wrong":
    "봇 토큰이 아닌 것 같아요. 다시 복사해 주세요.",
  "channels.secret.token.slack": "xoxb-로 시작하는 봇 토큰을 붙여 넣어 주세요.",
  "channels.secret.appToken.wrong":
    "xapp-으로 시작하는 앱 수준 토큰을 붙여 넣어 주세요.",
  "channels.secret.signing.wrong": "공백 없이 32~256자로 입력해 주세요.",
  "channels.secret.address.long": "1024자 이하로 입력해 주세요.",
  "channels.secret.address.missing":
    "https://로 시작하는 전체 주소를 붙여 넣어 주세요.",
  "channels.secret.address.insecure": "https:// 주소를 사용해 주세요.",
  "channels.secret.address.extra":
    "사용자 이름, 비밀번호, # 뒷부분은 빼 주세요.",

  "channels.refused.address":
    "엔진이 받아들이지 않았어요. 공개된 https:// 주소를 사용해 주세요.",
  "channels.refused.signing": "엔진이 이 서명 비밀값을 받지 않았어요.",
  "channels.refused.discord":
    "Discord에서 거부했어요. 토큰을 다시 복사해 주세요.",
  "channels.refused.slack":
    "Slack에서 거부했어요. 두 토큰을 모두 다시 복사해 주세요.",
  "channels.refused.otherBot":
    "다른 봇의 토큰이거나 그사이 바뀐 내용이 있어요.",
  "channels.refused.conflict": "그사이 바뀐 내용이 있어요. 다시 시도해 주세요.",
  "channels.refused.connected":
    "이미 연결된 봇이거나 이름이 같은 채널이 있어요.",
  "channels.refused.webhookName": "이름이 같은 웹훅이 있어요.",
  "channels.refused.slackScope":
    "Slack에서 앱 수준 토큰을 거부했어요. connections:write 범위가 필요해요.",
  "channels.refused.request": "엔진이 이 요청을 거부했어요.",
  "channels.refused.limited":
    "요청이 너무 많거나 채널 {max}개를 모두 쓰고 있어요.",
  "channels.refused.access": "이 기기에서는 더 이상 채널을 바꿀 수 없어요.",
  "channels.refused.platformUnreachable":
    "{provider} 또는 엔진에 연결할 수 없어요. 다시 시도해 주세요.",
  "channels.refused.unreachable":
    "엔진에 연결할 수 없어요. 다시 시도해 주세요.",

  "channels.guide": "연결 방법",
  "channels.guide.of": "{provider} 연결 방법",
  "channels.guide.discord.link": "Discord Developer Portal",
  "channels.guide.discord.create":
    "애플리케이션을 만들고 Bot 페이지를 열어 주세요.",
  "channels.guide.discord.token":
    "Message Content Intent를 켠 다음, 토큰을 재설정하고 복사해 주세요.",
  "channels.guide.discord.invite":
    "View Channels, Send Messages, Read Message History, Add Reactions 권한으로 봇을 초대해 주세요.",
  "channels.guide.discord.threads":
    "스레드를 쓰려면 Create Public Threads와 Send Messages in Threads를, 파일을 올리려면 Attach Files를 추가해 주세요.",
  "channels.guide.discord.private":
    "다른 사람이 봇을 추가하지 못하게 하려면 Install Link를 None으로 바꾼 다음 Public Bot을 꺼 주세요.",
  "channels.guide.slack.link": "Slack 앱 설정",
  "channels.guide.slack.create":
    "앱을 만들고 Socket Mode를 켜 주세요. 앱 수준 토큰(App-Level Token)에는 connections:write가 필요해요.",
  "channels.guide.slack.scopes":
    "Bot Token Scopes에 chat:write, reactions:write, app_mentions:read, channels:history, groups:history(비공개 채널), im:history(1:1 메시지)를 추가해 주세요. 파일을 쓰려면 files:write와 files:read도 추가해 주세요.",
  "channels.guide.slack.events":
    "봇 이벤트 app_mention, message.channels, message.groups, message.im을 구독해 주세요.",
  "channels.guide.slack.dm":
    "1:1 메시지를 쓰려면 App Home에서 Messages Tab을 켜고, 사람들이 그 탭에서 메시지를 보낼 수 있게 허용해 주세요.",
  "channels.guide.slack.install":
    "앱을 설치하고 봇 토큰을 복사한 다음, 채널마다 봇을 초대해 주세요.",
  "channels.guide.incoming.secret":
    "이벤트를 보내는 서비스에 서명 비밀값을 복사해 넣어 주세요.",
  "channels.guide.incoming.add":
    "웹훅을 추가한 다음, 웹훅 페이지에 나오는 주소로 이벤트를 보내 주세요.",
  "channels.guide.outgoing.create":
    "메시지를 받을 서비스에서 웹훅을 만들고 https:// 주소를 복사해 주세요.",

  "channels.limit.none": "제한 없음",
  "channels.limit.limited": "제한",
  "channels.limit.range": "1부터 {max}까지의 정수를 입력해 주세요.",
  "channels.limit.messages": "{label}: 메시지 수",
  "channels.limit.minutes": "{label}: 시간(분)",
  "channels.limit.every": "개 /",
  "channels.limit.unit": "분",

  "channels.ids.add": "추가",
  "channels.ids.addOne": "{one} 추가",
  "channels.ids.block": "차단",
  "channels.ids.blockOne": "{one} 차단",
  "channels.ids.removeOne": "{one} {id} 제거",
  "channels.ids.unblockOne": "{one} {id} 차단 해제",
  "channels.ids.wrong": "‘{id}’: {provider} {one} ID가 아니에요.",
  "channels.ids.missing": "{one} ID를 붙여 넣어 주세요.",
  "channels.ids.known": "이미 목록에 있어요.",
  "channels.ids.full": "{max}개까지 넣을 수 있어요.",
  "channels.ids.channel": "채널",
  "channels.ids.channel.title": "채널 ID",
  "channels.ids.channel.example": "채널 ID",
  "channels.ids.user": "사용자",
  "channels.ids.user.title": "사용자 ID",
  "channels.ids.user.example": "사용자 ID",
  "channels.ids.role": "역할",
  "channels.ids.role.title": "역할 ID",
  "channels.ids.role.example": "역할 ID",
  "channels.ids.member": "멤버",
  "channels.ids.member.title": "멤버 ID",

  "channels.preset.replies": "멘션과 답장",
  "channels.preset.mention": "멘션할 때만",
  "channels.preset.thread": "멘션하면 스레드에서",
  "channels.preset.keywords": "키워드만",
  "channels.preset.every": "모든 메시지",
  "channels.keyword.tooMany": "키워드는 {max}개까지 쓸 수 있어요.",
  "channels.keyword.blank":
    "키워드는 비워 두거나 공백으로 시작하거나 끝낼 수 없어요.",
  "channels.keyword.control": "키워드에 줄바꿈이나 제어 문자를 넣을 수 없어요.",
  "channels.keyword.long": "키워드는 {max}바이트까지 쓸 수 있어요.",
  "channels.keyword.twice": "‘{keyword}’ 키워드가 두 번 들어 있어요.",
  "channels.keyword.lookaround":
    "‘{keyword}’: 전방 탐색과 후방 탐색은 쓸 수 없어요.",
  "channels.keyword.backreference": "‘{keyword}’: 역참조는 쓸 수 없어요.",
  "channels.keyword.everything":
    "‘{keyword}’: 모든 메시지와 일치해요. 글자가 있어야 일치하도록 바꿔 주세요.",
  "channels.keyword.invalid": "‘{keyword}’: 올바른 정규식이 아니에요.",
  "channels.emoji.slack":
    "eyes처럼 Slack에서 쓰는 이모지 이름을 입력해 주세요.",
  "channels.emoji.discord":
    "이모지 하나를 입력해 주세요. 사용자 지정 이모지는 이름:ID로 입력해요.",
  "channels.picks.all": "채널의 모든 메시지",
  "channels.picks.mentions": "멘션",
  "channels.picks.replies": "봇에게 보낸 답장",
  "channels.picks.keywords": "키워드 {count}개",
  "channels.picks.threads": "스레드의 모든 메시지",
  "channels.picks.dm": "1:1 메시지",
  "channels.duration.days": "{count}일",
  "channels.duration.hours": "{count}시간",
  "channels.duration.minutes": "{count}분",
  "channels.duration.seconds": "{count}초",
} satisfies Area<"channels">;
