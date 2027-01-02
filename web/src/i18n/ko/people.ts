import type { Area } from "../messages";

export default {
  "people.message": "메시지 보내기",
  "people.accept": "수락",
  "people.decline": "거절",
  "people.cancelRequest": "요청 취소",
  "people.removeFriend": "친구 삭제",
  "people.block": "차단",
  "people.unblock": "차단 해제",
  "people.blockTitle": "{name} 사용자를 차단할까요?",
  "people.removeTitle": "{name} 친구를 삭제할까요?",
  "people.endingNote": "봇 공유가 끝나고 함께 쓰던 채팅이 닫혀요.",
  "people.cancel": "취소",

  "people.friends": "친구",
  "people.friends.back": "친구 목록으로 돌아가기",
  "people.friends.clearSearch": "검색어 지우기",
  "people.friends.loading": "친구를 불러오는 중…",
  "people.friends.noMatch": "맞는 친구가 없어요",
  "people.friends.none": "아직 친구가 없어요",
  "people.friends.offline":
    "오프라인이에요. 다시 연결하면 친구 목록이 업데이트돼요.",
  "people.friends.pending": "대기 중 {count}개",
  "people.friends.pendingLabel": "친구, 대기 중 {count}개",
  "people.friends.search": "친구 검색",
  "people.friends.stale":
    "친구 목록을 새로고침하지 못했어요. 최신 내용이 아닐 수 있어요.",
  "people.members.offline":
    "오프라인이에요. 다시 연결하면 멤버 목록이 업데이트돼요.",
  "people.members.stale":
    "멤버 목록을 새로고침하지 못했어요. 최신 내용이 아닐 수 있어요.",
  "people.refresh": "새로고침",

  "people.contact": "연락처",
  "people.contact.gone": "더 이상 볼 수 없는 연락처예요.",
  "people.contact.more": "더 보기",
  "people.blocked": "차단한 사용자",
  "people.blocked.none": "차단한 사용자가 없어요.",
  "people.requests": "친구 요청",
  "people.requests.from": "{person} 님의 친구 요청",
  "people.requests.queued": "{address} 님에게 친구 요청을 보내고 있어요",
  "people.requests.sent": "보낸 요청",
  "people.requests.sentNone": "대기 중인 요청이 없어요.",

  "people.add": "친구 추가",
  "people.add.hint":
    "사용자 이름, name@example.com 형식의 주소, 또는 친구 링크 전체를 입력해 주세요.",
  "people.add.offline": "다시 연결한 뒤 친구 요청을 보내 주세요.",
  "people.add.placeholder": "사용자 이름 또는 name@example.com",
  "people.add.send": "요청 보내기",

  "people.address.copy": "주소 복사",
  "people.address.copyFailed":
    "자동으로 복사하지 못했어요. 선택된 글을 직접 복사해 주세요.",
  "people.address.copyFriendLink": "친구 링크 복사",
  "people.address.copyLink": "링크 복사",
  "people.address.copyManually": "직접 복사하기",
  "people.address.failed": "내 친구 추가 주소를 불러오지 못했어요.",
  "people.address.linkOf": "{address} 친구 링크",
  "people.address.qr": "내 QR 코드",
  "people.address.share": "링크 공유",
  "people.address.shareFailed":
    "공유하지 못했어요. 대신 친구 링크를 복사해 주세요.",
  "people.address.shareTitle": "Croffle에서 친구 추가",

  "people.profile": "내 프로필",
  "people.profile.edit": "프로필 편집",
  "people.profile.changed":
    "다른 곳에서 프로필이 바뀌었어요. 수정한 내용을 복사해 둔 뒤 다시 불러와 주세요.",
  "people.profile.name": "표시 이름",
  "people.profile.nameTooLong": "표시 이름은 80바이트까지 쓸 수 있어요.",
  "people.profile.photo": "프로필 사진",
  "people.profile.photo.add": "사진 추가",
  "people.profile.photo.change": "사진 바꾸기",
  "people.profile.photo.invalid":
    "16MB 이하의 JPEG, PNG, WebP 파일을 골라 주세요.",
  "people.profile.photo.remove": "사진 삭제",
  "people.profile.reload": "프로필 다시 불러오기",
  "people.profile.save": "프로필 저장",
  "people.profile.status": "상태 메시지",
  "people.profile.statusTooLong": "상태 메시지는 280바이트까지 쓸 수 있어요.",
  "people.profile.username": "사용자 이름",
  "people.profile.username.hint": "영문자(a~z), 숫자, 밑줄로 3~32자",
  "people.profile.username.placeholder": "@username",

  "people.pair": "다른 기기 연결",
  "people.pair.private": "나만 쓰는 QR 코드와 링크",
  "people.pair.hint": "다른 기기에서 내 계정으로 로그인하세요.",
  "people.pair.copy": "링크 복사",
  "people.pair.copyFailed":
    "자동으로 복사하지 못했어요. 선택된 링크를 직접 복사해 주세요.",
  "people.pair.done": "완료",
  "people.pair.expired": "링크가 만료됐어요.",
  "people.pair.for": "@{username} 계정에 다른 기기 연결",
  "people.pair.invitation": "초대 링크",
  "people.pair.link": "연결 링크",
  "people.pair.qr": "기기 연결 QR 코드",
  "people.pair.scan": "다른 기기의 Croffle에서 {button} 버튼을 눌러 주세요.",
  "people.pair.scan.button": "QR 코드 스캔",
  "people.invite": "멤버 초대",
  "people.invite.hint": "이 서버에 참여할 수 있는 링크를 공유하세요.",
  "people.link.expiry": "만료",
  "people.link.expiry.5m": "5분",
  "people.link.expiry.1h": "1시간",
  "people.link.expiry.1d": "1일",
  "people.link.expiry.7d": "7일",
  "people.link.expiry.never": "만료 없음",
  "people.link.expiry.date": "직접 지정",
  "people.link.date": "만료일",
  "people.link.date.invalid": "오늘부터 1년 안의 날짜를 골라 주세요.",
  "people.link.once": "한 번만 사용",
  "people.link.reusable": "재사용 가능",
  "people.link.expires.minutes": "5분 뒤 만료",
  "people.link.expires.at": "{time}에 만료",
  "people.link.once.minutes": "만들고 5분 동안 한 번 쓸 수 있어요.",
  "people.link.many.minutes": "만들고 5분 동안 여러 번 쓸 수 있어요.",
  "people.link.once.until": "{time}까지 한 번 쓸 수 있어요.",
  "people.link.many.until": "{time}까지 여러 번 쓸 수 있어요.",
  "people.link.once.never.device":
    "누가 쓸 때까지 계속 열려 있어요. 링크를 가진 사람은 내 계정으로 로그인할 수 있어요.",
  "people.link.once.never.invite":
    "누가 쓸 때까지 계속 열려 있어요. 링크를 가진 사람은 이 서버에 계정을 만들 수 있어요.",
  "people.link.many.never": "취소할 때까지 여러 번 쓸 수 있어요.",
  "people.link.create": "링크 만들기",
  "people.link.creating": "링크 만드는 중…",
  "people.link.failed": "링크를 만들지 못했어요. 다시 시도해 주세요.",
  "people.link.tooMany":
    "쓸 수 있는 링크가 너무 많아요. 필요 없는 링크를 취소해 주세요.",
  "people.link.tooManyPermanent":
    "만료 없는 기기 연결 링크는 5개까지예요. 필요 없는 링크를 취소해 주세요.",
  "people.switch": "계정 바꾸기",
  "people.switch.consent":
    "이 기기의 @{username} 연결을 다른 계정으로 바꾸는 데 동의해요",
  "people.switch.link": "다른 계정의 연결 링크 또는 토큰",

  "people.role.admin": "관리자",
  "people.role.member": "멤버",
  "people.role.owner": "소유자",
  "people.access.makeAdmin": "관리자로 바꾸기",
  "people.access.makeMember": "멤버로 바꾸기",
  "people.access.restore": "접근 권한 복원",
  "people.access.suspend": "계정 정지",
  "people.access.suspended": "정지됨",
  "people.access.transfer": "소유권 넘기기",
  "people.access.transferNote": "새 소유자만 소유권을 다시 넘겨줄 수 있어요.",

  "people.share": "봇 공유",
  "people.share.bots": "공유할 봇",
  "people.share.by": "{person} 님이 공유한 봇",
  "people.share.changed": "고른 봇이 바뀌었어요. 취소하고 다시 골라 주세요.",
  "people.share.confirm": "공유",
  "people.share.count": "{count}/{limit}개 선택",
  "people.share.mine": "내 봇",
  "people.share.noMatch": "맞는 봇이 없어요",
  "people.share.none": "공유할 수 있는 봇이 없어요",
  "people.share.search": "봇 검색",
  "people.share.selected": "선택한 봇",
  "people.share.title": "{person} 님과 봇 공유",
  "people.share.with": "{person} 님과 공유하는 봇",
  "people.unshare": "공유 중지",
  "people.unshare.note": "이 봇을 쓰는 채팅이 닫혀요.",
  "people.unshare.of": "{bot} 봇 공유 중지",
  "people.unshare.title": "{person} 님과 {bot} 봇 공유를 중지할까요?",

  "people.ask.as": "질문자",
  "people.ask.as.gone": "사용할 수 없음",
  "people.ask.as.goneNote":
    "고른 봇을 더 이상 쓸 수 없어요. 질문자를 다시 골라 주세요.",
  "people.ask.as.myself": "나",
  "people.ask.bot": "{name} 봇에게 질문하기",
  "people.ask.changed":
    "쓸 수 있는 봇이 바뀌었어요. 취소하고 다시 골라 주세요.",
  "people.ask.private": "비공개 · {person} 님의 AI",
  "people.ask.several": "여러 봇에게 질문하기",
  "people.ask.shared": "공유 채팅",
  "people.ask.start": "채팅 시작",
  "people.ask.startWith": "봇 {count}개와 채팅 시작",

  "people.brief": "비공개 지시",
  "people.brief.asking": "질문을 보내는 중…",
  "people.brief.cancel": "비공개 지시 취소",
  "people.brief.confirm": "확인하고 질문하기",
  "people.brief.edit": "지시 수정",
  "people.brief.hint": "Enter로 검토하고, Shift+Enter로 줄을 바꿔요.",
  "people.brief.review": "검토",
  "people.brief.reviewing": "비공개 지시 검토",
  "people.brief.route": "비공개 · {from} → {to}",
  "people.brief.willAsk": "{to}에게 보내는 {from}의 질문이에요.",
  "people.tooLong": "4,096바이트 이하로 줄여 주세요.",

  "people.you": "나",
  "people.speaker.bot": "{bot} {tag} · {owner}",
  "people.speaker.ownBot": "{bot} {tag} · {owner} (내 봇)",
  "people.speaker.tag": "봇",
  "people.speaker.unknownBot": "알 수 없는 봇",
  "people.speaker.you": "{name} (나)",
  "people.audience.everyone": "모두에게 공개:",
  "people.audience.only": "답장은 {name} 님만 볼 수 있어요.",
  "people.audience.replyTo": "{name} 님에게 답장해요.",
  "people.audience.withBot": "+ {bot} 봇",

  "people.post.asked": "{who}의 질문:",
  "people.post.mention": "{name} 봇 멘션",
  "people.post.to": "{names}에게",
  "people.offer.cancel": "아니요, 취소",
  "people.offer.confirm": "네, 질문하기",
  "people.offer.direct":
    "{who} 님에게 질문할까요? 내 이름과 이 질문이 공유돼요.",
  "people.offer.room":
    "{who} 님에게 비공개로 질문할까요? 답장은 모두가 볼 수 있어요.",
  "people.waiting.decision": "결정을 기다리는 중: {who}",
  "people.waiting.reply": "답장을 기다리는 중: {who}",

  "people.field.allBots": "모든 봇 (@all)",
  "people.field.askThrough": "{name} 봇을 통해 질문하기",
  "people.field.askWho": "@{name} 봇에게 질문하기",
  "people.field.asking": "질문 대상: {bots}",
  "people.field.askingVisible": "질문 대상: {bots} · 모두에게 공개",
  "people.field.chooseBot": "봇을 골라 주세요.",
  "people.field.chooseBotOrAll": "봇을 고르거나 @all을 써 주세요.",
  "people.field.hint": "Enter로 보내고, Shift+Enter로 줄을 바꿔요.",
  "people.field.oneBot": "이 채팅에서는 봇을 하나만 멘션할 수 있어요.",
  "people.field.toAllBots": "봇 {count}개 모두에게 메시지 보내기",
  "people.field.toEveryone": "모두에게 메시지 보내기",
  "people.field.toOne": "{name}에게 메시지 보내기",

  "people.field.friendsBot": "친구 봇이 작업하면 친구가 내용을 알 수 있어요",

  "people.answering": "{bot} 답장 중…",
  "people.typing": "{names} 님이 입력하고 있어요…",
  "people.typing.several": "여러 명이 입력하고 있어요…",
  "people.withheld": "비밀번호나 키가 들어 있는 것 같아 숨겼어요.",

  "people.line.joined": "{names} 님이 들어왔어요",
  "people.line.joined.you": "채팅에 들어왔어요",
  "people.line.left": "{names} 님이 나갔어요",
  "people.line.left.you": "채팅에서 나갔어요",
  "people.line.renamed": "{who} 님이 채팅 이름을 바꿨어요: {name}",
  "people.line.renamed.you": "채팅 이름을 바꿨어요: {name}",

  "people.read.open": "읽은 사람",
  "people.read.read": "읽음",
  "people.read.title": "읽은 사람",
  "people.read.unread": "아직 안 읽음",
  "people.read.untold":
    "{names} 님은 알 수 없어요. 서버의 Croffle 버전이 오래됐어요.",
  "people.read.waiting": "{count}명이 아직 안 읽었어요",

  "people.notSent.why":
    "보내는 동안 누가 들어오거나 나갔어요. 지금 있는 사람들에게 다시 보내 주세요.",

  "people.older":
    "아직 쓸 수 없는 기능이 있어요. {names} 님의 Croffle 서버를 업데이트해야 해요.",
  "people.rename.older":
    "아직 이 채팅의 이름을 바꿀 수 없어요. 먼저 {names} 님의 Croffle 서버를 업데이트해야 해요.",
  "people.rename.unavailable": "지금은 이 채팅의 이름을 바꿀 수 없어요.",
  "people.files.older":
    "아직 여기에 이미지와 파일을 보낼 수 없어요. 먼저 {names} 님의 Croffle 서버를 업데이트해야 해요.",
  "people.edit": "수정",
  "people.edit.hint": "Enter로 저장, Shift+Enter로 줄바꿈, Esc로 취소해요.",
  "people.edit.hint.return":
    "Enter로 줄을 바꿔요. 저장하려면 저장 버튼을 누르세요.",
  "people.edit.older":
    "아직 여기서는 메시지를 수정하거나 삭제하거나 반응을 남길 수 없어요. 먼저 {names} 님의 Croffle 서버를 업데이트해야 해요.",
  "people.edit.save": "저장",
  "people.edit.unavailable":
    "지금은 이 채팅에서 메시지를 수정하거나 삭제하거나 반응을 남길 수 없어요.",
  "people.edited": "수정됨",
  "people.delete": "삭제",
  "people.delete.confirm": "삭제",
  "people.delete.copies": "다른 서버와 백업에는 사본이 남아 있을 수 있어요.",
  "people.delete.everyone": "이 채팅의 모두에게서 삭제돼요.",
  "people.delete.title": "이 메시지를 삭제할까요?",
  "people.react.older":
    "다른 이모지는 상대방의 Croffle 서버를 업데이트해야 쓸 수 있어요.",
  "people.react.who": "반응한 사람",
  "people.change.deleting": "삭제하고 있어요…",
  "people.change.discard": "그대로 두기",
  "people.change.notDeleted": "누가 들어오거나 나가서 아직 삭제하지 못했어요.",
  "people.change.notEdited":
    "누가 들어오거나 나가서 수정한 내용을 보내지 못했어요.",
  "people.change.saving": "수정한 내용을 보내고 있어요…",
  "people.files.unavailable":
    "지금은 이 채팅에 이미지와 파일을 보낼 수 없어요.",

  "people.review": "비공개 요청",
  "people.review.allow": "한 번 허용",
  "people.review.askedIn": "{room} 채팅에서 온 {who}의 질문",
  "people.review.botReply": "봇 답장",
  "people.review.botReplyAll": "모두에게 보낼 봇 답장",
  "people.review.count": "비공개 요청 ({count})",
  "people.review.direct": "직접 답장하기",
  "people.review.none": "기다리는 비공개 질문이 없어요.",
  "people.review.of": "비공개 요청 · {title}",
  "people.review.question": "{bot} · 어떻게 답할까요?",
  "people.review.saved": "결정을 저장했어요.",
  "people.review.sendMine": "내 이름으로 보내기",
  "people.review.shared": "{who}의 질문이에요. 검토해 주세요.",
  "people.review.toBotReply": "봇 답장으로 돌아가기",
  "people.review.yourReply": "내 답장",
  "people.review.yourReplyAll": "모두에게 보낼 내 답장",

  "people.chat": "채팅",
  "people.chat.bots": "봇 {count}개",
  "people.chat.close": "채팅 닫기",
  "people.chat.closed": "닫힌 채팅이에요.",
  "people.chat.details": "채팅 정보",
  "people.chat.empty": "아직 메시지가 없어요",
  "people.chat.inviting": "초대 중",
  "people.chat.leave": "채팅 나가기",
  "people.chat.loading": "채팅을 불러오는 중…",
  "people.chat.log": "1:1 메시지",
  "people.chat.offline": "오프라인이에요. 다시 연결하면 채팅이 업데이트돼요.",
  "people.chat.people": "{count}명",
  "people.chat.previewBot": "{name} (봇)",
  "people.chat.stale":
    "채팅을 새로고침하지 못했어요. 최신 내용이 아닐 수 있어요.",
  "people.chat.unavailable": "볼 수 없는 채팅이에요.",

  "people.roster.botOf": "봇 · {owner}",
  "people.roster.botOwner": "봇 소유자: {name}",
  "people.roster.bots": "이 채팅의 봇",
  "people.roster.host": "호스트",
  "people.roster.left": "나간 사람: {names}",
  "people.roster.members": "멤버",
  "people.roster.membersCount": "멤버 ({count})",
  "people.roster.seats": "{limit}명 중 {count}명",
  "people.roster.youHost": "나 · 호스트",

  "people.expand": "사람이나 봇 추가",
  "people.expand.add": "추가",
  "people.expand.addBots": "봇 추가",
  "people.expand.bots": "봇 {limit}개 중 {count}개",
  "people.expand.changed":
    "멤버나 봇 접근 권한이 바뀌었어요. 목록을 다시 불러와 주세요.",
  "people.expand.failed": "멤버와 봇을 불러오지 못했어요.",
  "people.expand.history": "새 멤버도 지난 채팅 기록을 모두 볼 수 있어요.",
  "people.expand.loading": "멤버와 봇을 불러오는 중…",
  "people.expand.left": "이 채팅에서 나간 적 있음",
  "people.expand.none": "추가할 수 있는 친구나 봇이 없어요.",
  "people.expand.older":
    "아직 추가할 수 없어요. 먼저 {names} 님의 Croffle 서버를 업데이트해야 해요.",
  "people.expand.private": "비공개 채팅",
  "people.expand.reload": "목록 다시 불러오기",
  "people.expand.separate": "{bots} 봇과 함께하는 새 그룹 채팅",
  "people.expand.start": "새 채팅 시작",

  "people.room.alone":
    "이 채팅방에는 이제 아무도 참여할 수 없어요. 닫고 친구와 새 채팅을 시작해 주세요.",
  "people.room.closeAll": "모두 내보내고 닫기",
  "people.room.closed": "닫힌 채팅방이에요.",
  "people.room.leave": "채팅방 나가기",
  "people.room.log": "채팅방 메시지",
  "people.room.start": "채팅방 시작",
  "people.room.waiting": "호스트가 시작하기를 기다리고 있어요.",

  "people.problem.changedOften":
    "이 메시지를 너무 여러 번 바꿨어요. 새 메시지로 써 주세요.",
  "people.problem.addressUnreachable":
    "요청을 보내지 못했어요. 주소나 내 서버의 페더레이션 설정을 확인해 주세요.",
  "people.problem.alreadyConnected":
    "이미 연결된 사용자이거나 대기 중인 요청이 있어요.",
  "people.problem.changed":
    "다른 기기에서 바뀌었어요. 새로고침하고 다시 시도해 주세요.",
  "people.problem.chatChanged":
    "채팅이 바뀌었거나 이미 있어요. 새로고침하고 채팅을 확인해 주세요.",
  "people.problem.chatLimit":
    "채팅 한도에 도달했어요. 둘 중 한 명이 먼저 채팅을 닫아야 해요.",
  "people.problem.directDenied":
    "이 1:1 채팅에 접근할 수 없어요. 새로고침하고 다시 시도해 주세요.",
  "people.problem.directUnsupported":
    "엔진이 이 1:1 채팅을 받아들이지 않았어요. 운영자에게 업데이트를 요청해 주세요.",
  "people.problem.directUnverified":
    "이 1:1 채팅을 확인하지 못했어요. 새로고침한 뒤 다시 시도해 주세요.",
  "people.problem.limited": "한도에 도달했어요. 잠시 뒤 다시 시도해 주세요.",
  "people.problem.memberSetup":
    "멤버의 작업 공간을 만들 수 없어요. 서버 운영자에게 데이터베이스 권한을 확인해 달라고 요청해 주세요.",
  "people.problem.notShared":
    "모두가 서로 친구이고, 각 봇이 모두에게 공유되어 있어야 해요.",
  "people.problem.filesOldServer":
    "보내지 못했어요. 상대방의 Croffle 서버를 업데이트해야 이미지와 파일을 받을 수 있어요.",
  "people.problem.oldServer":
    "상대방의 Croffle 서버를 업데이트해야 쓸 수 있어요.",
  "people.problem.privateDenied":
    "이 비공개 채팅에 접근할 수 없어요. 새로고침하고 다시 시도해 주세요.",
  "people.problem.privateUnsupported":
    "엔진이 이 비공개 채팅을 받아들이지 않았어요. 운영자에게 업데이트를 요청해 주세요.",
  "people.problem.privateUnverified":
    "이 비공개 채팅을 확인하지 못했어요. 새로고침한 뒤 다시 시도해 주세요.",
  "people.problem.refused":
    "엔진이 변경을 거부했어요. 내용과 권한을 확인해 주세요.",
  "people.problem.roomChanged":
    "다른 기기에서 바뀌었어요. 최신 내용을 확인하고 다시 시도해 주세요.",
  "people.problem.roomFull":
    "채팅 한도에 도달했어요. 새 채팅을 시작해 이어 가 주세요.",
  "people.problem.roomLimited":
    "한도에 도달했어요. 채팅방을 확인하고 다시 시도해 주세요.",
  "people.problem.roomRefused":
    "엔진이 거부했어요. 글에서 키나 비밀 정보를 지워 주세요.",
  "people.problem.roomUnconfirmed":
    "변경됐는지 확인하지 못했어요. 채팅방을 확인한 뒤 다시 시도해 주세요.",
  "people.problem.unconfirmed":
    "변경됐는지 확인하지 못했어요. 새로고침한 뒤 다시 시도해 주세요.",
  "people.problem.usernameTaken":
    "쓸 수 없는 사용자 이름이에요. 다른 이름을 입력해 주세요.",
  "people.problem.usernameUnknown":
    "요청을 보내지 못했어요. 사용자 이름을 확인해 주세요.",
} satisfies Area<"people">;
