import type { Area } from "../messages";

export default {
  "composer.attach.drop": "놓으면 첨부돼요",
  "composer.attach.files": "파일 첨부",
  "composer.attach.image": "이미지 {number}",
  "composer.attach.images": "이미지 첨부",
  "composer.attach.list": "보낼 첨부",
  "composer.attach.preview": "이미지 {number} 미리 보기",
  "composer.attach.reading": "첨부를 읽는 중…",
  "composer.attach.readingFile": "읽는 중…",
  "composer.attach.refused":
    "보내지 못했어요. 엔진이 받지 않은 첨부가 있어요. 빼고 다시 시도해 주세요.",
  "composer.attach.remove": "{name} 빼기",
  "composer.attach.removeImage": "이미지 {number} 빼기",
  "composer.attach.sending": "첨부를 보내는 중…",
  "composer.attach.toSend": "이 메시지와 함께 보낼 이미지",
  "composer.attach.toSendMany": "이 메시지와 함께 보낼 이미지",
  "composer.attach.tooMany":
    "메시지 하나에 이미지와 파일을 합쳐 6개까지, 이미지는 모두 8MiB까지 첨부할 수 있어요.",
  "composer.command.compact": "채팅 맥락 압축",
  "composer.command.computer": "컴퓨터 조작",
  "composer.command.context": "맥락 사용량 보기",
  "composer.command.list": "명령",
  "composer.command.read": "파일 읽기",
  "composer.command.run": "셸 명령 실행",
  "composer.command.write": "파일 쓰기",
  "composer.field": "메시지",
  "composer.fieldFor": "{name}에게 메시지 보내기",
  "composer.file.empty": "빈 파일이에요.",
  "composer.file.excelSlow":
    "이 Excel 파일은 읽는 데 너무 오래 걸려요. 일부만 CSV로 저장해 주세요.",
  "composer.file.imageNotOpened":
    "여기서 열 수 없는 이미지예요. JPEG나 PNG로 저장해서 첨부해 주세요.",
  "composer.file.imageTooLarge":
    "이미지가 너무 커서 여기서 열 수 없어요. 더 작은 이미지를 첨부해 주세요.",
  "composer.file.notRead": "파일을 읽지 못했어요. 다시 시도해 주세요.",
  "composer.file.notUtf8":
    "UTF-8 텍스트가 아니에요. UTF-8로 저장하고 다시 시도해 주세요.",
  "composer.file.oldOffice":
    "예전 형식이거나 비밀번호가 걸린 Office 파일은 읽을 수 없어요. 비밀번호 없이 .xlsx나 PDF로 저장해 주세요.",
  "composer.file.onlyImages": "이 엔진에는 이미지만 첨부할 수 있어요.",
  "composer.file.pdfDamaged":
    "PDF를 읽지 못했어요. 대신 스크린샷을 첨부해 주세요.",
  "composer.file.pdfLocked":
    "비밀번호가 걸린 PDF예요. 비밀번호 없는 사본이나 스크린샷을 첨부해 주세요.",
  "composer.file.pdfNoText":
    "스캔한 문서처럼 텍스트가 없는 PDF예요. 대신 페이지 스크린샷을 첨부해 주세요.",
  "composer.file.pdfNotLoaded":
    "PDF를 읽는 기능을 불러오지 못했어요. 연결을 확인하고 다시 시도해 주세요.",
  "composer.file.pdfSlow":
    "이 PDF는 읽는 데 너무 오래 걸려요. 더 작은 파일이나 스크린샷을 첨부해 주세요.",
  "composer.file.tooLarge":
    "텍스트와 CSV 파일은 1MiB까지, Excel과 PDF 파일은 10MiB까지 첨부할 수 있어요.",
  "composer.file.unsupported":
    "이미지, 텍스트, CSV, Excel(.xlsx), PDF 파일만 첨부할 수 있어요. 다른 파일은 PDF로 저장해 주세요.",
  "composer.format": "서식",
  "composer.format.bold": "굵게",
  "composer.format.code": "인라인 코드",
  "composer.format.italic": "기울임",
  "composer.format.quote": "인용",
  "composer.format.strikethrough": "취소선",
  "composer.hint.commandAttached":
    "명령은 첨부와 함께 보낼 수 없어요. 첨부나 명령을 빼 주세요.",
  "composer.hint.commandShared":
    "명령은 한 봇에게만 보낼 수 있어요. 한 봇만 멘션해 주세요.",
  "composer.hint.connecting": "엔진에 연결하는 중…",
  "composer.hint.keys": "Enter로 보내고, Shift+Enter로 줄을 바꿔요.",
  "composer.hint.return":
    "Enter로 줄을 바꿔요. 보내려면 보내기 버튼을 누르세요.",
  "composer.hint.noFiles":
    "이 엔진은 파일을 받지 않아요. 파일을 빼면 보낼 수 있어요.",
  "composer.hint.noImages":
    "이 엔진은 이미지를 받지 않아요. 이미지를 빼면 보낼 수 있어요.",
  "composer.hint.nul": "NUL 문자(U+0000)를 지워야 보낼 수 있어요.",
  "composer.hint.offline":
    "오프라인이에요. 엔진에 다시 연결되면 보낼 수 있어요.",
  "composer.hint.tab":
    "Tab으로 다음 봇을 고르고, Escape 다음 Tab으로 입력창을 벗어나요.",
  "composer.hint.tooLong":
    "너무 길어요. {max}바이트까지 보낼 수 있는데 {bytes}바이트예요.",
  "composer.hint.unknownMention":
    "@와 봇 이름, 또는 @all로 시작해야 보낼 수 있어요.",
  "composer.hint.unpaired": "이 기기를 연결하면 메시지를 보낼 수 있어요.",
  "composer.mention": "참여자 멘션",
  "composer.mention.chats": "채팅",
  "composer.mention.bots": "봇",
  "composer.mention.everyone": "모두 (@all)",
  "composer.mention.guests": "다른 봇 · 이 채팅을 읽을 수 있어요",
  "composer.mention.references": "다른 봇 · 언급만 해요",
  "composer.mention.lead": "{name} (리더)",
  "composer.mention.none": "맞는 참여자가 없어요",
  "composer.mention.participants": "참여자",
  "composer.new": "새 채팅",
  "composer.new.addPeople": "사람 추가",
  "composer.new.log": "새 대화",
  "composer.new.nextBot": "입력 중 Tab: 다음 봇",
  "composer.new.openProfile": "{name} 프로필 열기",
  "composer.new.profile": "프로필",
  "composer.new.refused":
    "보내지 못했어요. 엔진이 이 채팅을 받지 않았어요. 받는 사람을 확인해 주세요.",
  "composer.new.starting": "채팅을 시작하는 중…",
  "composer.new.to": "받는 사람",
  "composer.new.toNames": "받는 사람: {names}",
  "composer.quick.choose": "봇 선택",
  "composer.quick.closePicker": "닫기",
  "composer.quick.closeWindow": "창 닫기",
  "composer.quick.maximize": "창 최대화 또는 복원",
  "composer.quick.minimize": "창 최소화",
  "composer.quick.noMatch": "맞는 봇이 없어요",
  "composer.quick.none": "아직 봇이 없어요",
  "composer.quick.open": "앱에서 열기",
  "composer.quick.search": "봇 검색",
  "composer.quick.who": "누구와 이야기할까요?",
  "composer.quick.window": "빠른 채팅",
  "composer.quick.windowFailed": "창을 바꾸지 못했어요. 다시 시도해 주세요.",
  "composer.recipients": "받는 사람",
  "composer.recipients.botOf": "{owner} 님의 봇",
  "composer.recipients.cancel": "취소",
  "composer.recipients.clearSearch": "검색어 지우기",
  "composer.recipients.count":
    "사람 {people}/{maxPeople}명 · 봇 {bots}/{maxBots}개",
  "composer.recipients.friends": "친구",
  "composer.recipients.gone":
    "더 이상 채팅할 수 없는 상대가 있어요. 빼야 계속할 수 있어요.",
  "composer.recipients.lead": "리더",
  "composer.recipients.myBots": "내 봇",
  "composer.recipients.noMatch": "맞는 친구나 봇이 없어요",
  "composer.recipients.none": "아직 친구나 봇이 없어요",
  "composer.recipients.openExisting": "기존 채팅 열기",
  "composer.recipients.removesBots": "봇도 함께 빠져요",
  "composer.recipients.search": "검색",
  "composer.recipients.searchAll": "전체 검색",
  "composer.recipients.searchLabel": "친구와 봇 검색",
  "composer.recipients.selected": "선택됨",
  "composer.recipients.sharedBots": "공유받은 봇",
  "composer.recipients.tooManyBots":
    "친구와 하는 채팅에는 봇을 {max}개까지 고를 수 있어요.",
  "composer.recipients.unavailable": "채팅할 수 없는 상대",
  "composer.recipients.unavailable.after": "빼기",
  "composer.recipients.unavailable.before": "받는 사람에서",
  "composer.recipients.write": "메시지 쓰기",
  "composer.send": "메시지 보내기",
  "composer.send.failed":
    "보내지 못했어요. 연결을 확인하고 다시 시도해 주세요.",
  "composer.send.limited":
    "보내지 못했어요. 요청이 너무 많아요. 잠시 뒤 다시 시도해 주세요.",
  "composer.shared.botGone":
    "더 이상 쓸 수 없는 봇이 있어요. 빼야 계속할 수 있어요.",
  "composer.shared.failed": "채팅을 시작하지 못했어요.",
  "composer.shared.name": "그룹 이름 (선택)",
  "composer.shared.nameTooLong": "그룹 이름은 120바이트까지 쓸 수 있어요.",
  "composer.shared.start": "새 채팅 시작",
  "composer.stop": "답장 중지",
  "composer.stop.all": "답장 모두 중지",
  "composer.unknownBot": "알 수 없는 봇",
} satisfies Area<"composer">;
