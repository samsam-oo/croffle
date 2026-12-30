import type { Area } from "../messages";

export default {
  "bots.create.title": "새 봇",
  "bots.create.name": "봇 이름",
  "bots.create.name.missing": "이름을 입력해 주세요.",
  "bots.create.name.long": "{max}자 이하로 써 주세요.",
  "bots.create.name.characters": "글자, 숫자, 문장 부호만 쓸 수 있어요.",
  "bots.create.import": "봇 가져오기",
  "bots.create.import.edit": "가져온 내용 편집",
  "bots.create.import.remove": "가져온 내용 빼기",
  "bots.create.import.unfinished":
    "봇을 만들려면 가져오기를 마치거나 빼 주세요.",
  "bots.create.import.selected": "항목 {count}개 선택됨",
  "bots.create.import.use": "선택한 내용 사용",
  "bots.create.back": "봇 설정으로 돌아가기",
  "bots.create.cancel": "취소",
  "bots.create.submit": "봇 만들기",
  "bots.create.creating": "만드는 중…",
  "bots.create.unconfirmed":
    "봇이 만들어졌는지 확인하지 못했어요. 다시 시도하기 전에 봇 목록을 확인해 주세요.",

  "bots.model.account": "AI 계정",
  "bots.model.default": "기본값",
  "bots.model.none": "아직 로그인한 AI 계정이 없어요.",
  "bots.model.signedOut":
    "{account} 계정에서 로그아웃되었어요. 다른 계정이나 기본값을 골라 주세요.",
  "bots.model.model": "모델",
  "bots.model.auto": "자동",
  "bots.model.custom": "직접 입력…",
  "bots.model.customId": "모델 ID 직접 입력",
  "bots.model.customId.invalid":
    "영문자나 숫자로 시작하고 영문자, 숫자, . : - _ 만 써서 96자 이하로 적어 주세요.",
  "bots.model.missing":
    "이 계정에서는 {model} 모델을 쓸 수 없어요. 다른 모델을 골라 주세요.",
  "bots.model.refresh": "모델 새로고침",
  "bots.model.loading": "모델 불러오는 중…",
  "bots.model.unavailable": "모델 목록을 볼 수 없어요.",

  "bots.source.title": "출처",
  "bots.source.choose": "출처 고르기",
  "bots.source.local": "이 기기",
  "bots.source.node": "노드 · {name}",
  "bots.source.refresh": "노드 새로고침",
  "bots.source.finding": "노드 찾는 중…",
  "bots.source.noNodes":
    "파일 권한이 있는 연결된 노드가 없어요. 설정 → 연결 → 노드에서 확인해 주세요.",
  "bots.source.nodesFailed":
    "노드 목록을 불러오지 못했어요. 연결을 확인하고 노드를 새로고침해 주세요.",
  "bots.source.homeFolder": "홈 폴더",
  "bots.source.openManusHidden": "OpenManus (숨김 설치)",

  "bots.detect.title": "찾은 봇",
  "bots.detect.choose": "봇 고르기",
  "bots.detect.finding": "봇 찾는 중…",
  "bots.detect.findingLocal": "이 기기에서 봇 찾는 중…",
  "bots.detect.again": "다시 찾기",
  "bots.detect.noneLocal": "이 기기에서 봇을 찾지 못했어요.",
  "bots.detect.manual": "찾는 봇이 없나요?",
  "bots.detect.some": "검색 한도에 도달해 일부 봇이 빠졌을 수 있어요.",
  "bots.detect.limit": "봇을 찾기 전에 검색 한도에 도달했어요.",
  "bots.detect.none":
    "노드의 홈 폴더에서 봇을 찾지 못했어요. 오래된 노드는 업데이트하고 다시 시작해 주세요.",
  "bots.detect.failed":
    "봇을 찾지 못했어요. 연결을 확인하거나 노드를 업데이트해 주세요.",
  "bots.detect.failedLocal":
    "이 컴퓨터에서 봇을 찾지 못했어요. 데스크톱 앱을 업데이트하거나 파일을 직접 골라 주세요.",

  "bots.load.history": "채팅 기록 포함",
  "bots.load.bot": "봇 불러오기",
  "bots.load.bot.loading": "봇 불러오는 중…",
  "bots.load.node": "노드에서 불러오기",
  "bots.load.node.loading": "노드 파일 불러오는 중…",
  "bots.load.node.cancel": "다운로드 취소",
  "bots.load.empty": "지원하는 파일이 없어요.",
  "bots.load.emptyBot": "이 봇에는 지원하는 파일이 없어요.",
  "bots.load.emptyNoHistory":
    "지원하는 파일이 없어요. ‘채팅 기록 포함’을 켜 보세요.",
  "bots.load.noProfile": "프로필 파일이 없어요. ‘채팅 기록 포함’을 켜 주세요.",
  "bots.load.large":
    "봇이 너무 커요. 채팅 기록을 끄거나 더 작은 내보내기 파일을 골라 주세요.",
  "bots.load.database":
    "Hermes 데이터베이스를 읽지 못했어요. 온전한 SQLite 백업을 사용해 주세요.",
  "bots.load.journal":
    "state.db와 저널을 안전하게 읽지 못했어요. Hermes를 닫고 다시 시도해 주세요.",
  "bots.load.expired":
    "Hermes 미리보기가 만료되었어요. ‘노드에서 불러오기’를 다시 눌러 주세요.",
  "bots.load.forbidden":
    "노드의 파일 권한을 확인하거나 내보낸 파일을 숨겨지지 않은 폴더로 복사해 주세요.",
  "bots.load.unavailable":
    "노드가 이 봇을 불러오지 못했어요. 노드의 연결을 확인하거나 업데이트해 주세요.",
  "bots.load.nodeFailed":
    "노드의 파일을 읽지 못했어요. 연결을 확인하고 다시 시도해 주세요.",
  "bots.load.localFailed":
    "이 기기의 봇을 읽지 못했어요. 데스크톱 앱을 업데이트하거나 파일을 직접 골라 주세요.",

  "bots.pick.drop": "파일이나 폴더를 여기에 놓기",
  "bots.pick.files": "파일 고르기",
  "bots.pick.folder": "폴더 고르기",
  "bots.pick.botFolder": "봇 폴더 고르기",
  "bots.pick.reading": "파일 읽는 중…",
  "bots.pick.failed": "선택한 파일을 읽지 못했어요. 다른 파일을 골라 주세요.",

  "bots.drop.failed": "놓은 항목을 읽지 못했어요. 대신 파일을 골라 주세요.",
  "bots.drop.tooMany":
    "파일과 폴더가 100,000개를 넘어요. 더 적은 파일이나 더 작은 폴더를 놓아 주세요.",
  "bots.drop.unsafeName":
    "놓은 항목 중에 가져오기에 안전하지 않은 이름이 있어요.",
  "bots.drop.unopened": "놓은 항목을 열지 못했어요. 대신 파일을 골라 주세요.",
  "bots.drop.changed": "놓은 파일이 바뀌었어요. 다시 놓아 주세요.",
  "bots.drop.nested": "폴더가 너무 여러 겹이에요. 더 작은 폴더를 놓아 주세요.",
  "bots.drop.sameName": "이름이 같은 폴더는 따로 놓아 주세요.",
  "bots.drop.mixed": "파일과 폴더는 따로 놓아 주세요.",
  "bots.drop.empty":
    "지원하는 파일이 없어요. 에이전트에서 내보낸 폴더를 놓거나 파일을 골라 주세요.",

  "bots.import.selected": "{total}개 중 {selected}개 선택됨",
  "bots.import.none": "항목 없음",
  "bots.import.add": "더 추가",
  "bots.import.added": "추가 완료",
  "bots.import.clear": "선택 지우기",
  "bots.import.warnings": "주의할 점",
  "bots.import.selectAll": "모두 선택",
  "bots.import.deselectAll": "모두 해제",
  "bots.import.selectAllOf": "{items} 모두 선택",
  "bots.import.deselectAllOf": "{items} 모두 해제",
  "bots.import.groupSelected": "{group}: {total}개 중 {selected}개 선택됨",
  "bots.import.trust": "선택한 내용을 확인했고 신뢰해요",
  "bots.import.profile": "프로필",
  "bots.import.chats": "채팅",
  "bots.import.notes": "노트",
  "bots.import.skills": "스킬",

  "bots.items.profile": "프로필 항목",
  "bots.items.chats": "채팅",
  "bots.items.notes": "노트",
  "bots.items.skills": "스킬",
  "bots.items.folders": "봇 폴더",
  "bots.items.warnings": "주의할 점",
  "bots.items.messages": "메시지",
  "bots.items.messageParts": "메시지 부분",
  "bots.items.images": "이미지",

  "bots.pages.previous": "이전 {items}",
  "bots.pages.next": "다음 {items}",
  "bots.pages.range": "{total} {range}",
  "bots.pages.total": "{total}개 중",

  "bots.select.fixProfile":
    "프로필 항목 {number}번을 고치거나 선택을 해제해 주세요.",
  "bots.select.fixChat": "채팅 {number}번을 고치거나 선택을 해제해 주세요.",
  "bots.select.fixNote": "노트 {number}번을 고치거나 선택을 해제해 주세요.",
  "bots.select.fixSkill": "스킬 {number}번을 고치거나 선택을 해제해 주세요.",
  "bots.select.duplicateSkills":
    "제목이 겹치는 스킬은 제목을 바꾸거나 선택을 해제해 주세요.",
  "bots.select.oneSoul": "성격은 하나만 골라 주세요.",
  "bots.select.oneMemory": "기억은 하나만 골라 주세요.",
  "bots.select.skills": "스킬은 64개까지 고를 수 있어요.",
  "bots.select.notes": "노트는 512개까지 고를 수 있어요.",
  "bots.select.chats": "채팅은 512개까지 고를 수 있어요.",
  "bots.select.messages":
    "메시지가 모두 합쳐 50,000개를 넘지 않게 채팅을 골라 주세요.",
  "bots.select.none": "가져올 항목을 하나 이상 골라 주세요.",

  "bots.review.open": "확인",
  "bots.review.hide": "접기",
  "bots.review.includeSoul": "성격 포함",
  "bots.review.includeMemory": "기억 포함",
  "bots.review.includeChat": "채팅 포함: {title}",
  "bots.review.includeNote": "노트 포함: {title}",
  "bots.review.includeSkill": "스킬 포함: {title}",
  "bots.review.soul": "성격",
  "bots.review.memory": "기억",
  "bots.review.chatTitle": "채팅 제목",
  "bots.review.noteTitle": "노트 제목",
  "bots.review.note": "노트 내용",
  "bots.review.skillTitle": "스킬 제목",
  "bots.review.skillSummary": "스킬 요약",
  "bots.review.skill": "스킬 내용",
  "bots.review.messageCount": "메시지 {count}개",
  "bots.review.messages": "메시지",
  "bots.review.user": "사용자",
  "bots.review.assistant": "어시스턴트",
  "bots.review.undated": "날짜 알 수 없음",
  "bots.review.image": "이미지 {total}개 중 {number}번째",
  "bots.review.skillOff":
    "이 스킬은 꺼진 채로 추가돼요. 켜려면 {size}바이트 이하로 줄여 주세요.",
  "bots.review.problem.chatTitle": "채팅 제목은 한 줄로 1~80자까지 써 주세요.",
  "bots.review.problem.chatLong":
    "이 채팅은 메시지가 50,000개를 넘어요. 계속하려면 선택을 해제해 주세요.",
  "bots.review.problem.noteTitle": "노트 제목은 한 줄로 1~180자까지 써 주세요.",
  "bots.review.problem.skillTitle":
    "스킬 제목은 한 줄로 1~180자까지 써 주세요.",
  "bots.review.problem.noSummary": "스킬 요약을 입력해 주세요.",
  "bots.review.problem.summaryLong":
    "스킬 요약을 512바이트 이하로 줄여 주세요.",
  "bots.review.problem.empty":
    "내용을 입력하거나 이 항목의 선택을 해제해 주세요.",
  "bots.review.problem.long":
    "내용을 {size}바이트 이하로 줄이거나 이 항목의 선택을 해제해 주세요.",

  "bots.warning.tooMany":
    "파일이 100,000개를 넘어요. 파일을 하나씩 고르거나 더 작은 폴더를 골라 주세요.",
  "bots.warning.documentLimit":
    "문서 512개 / 8 MiB 미리보기 한도를 넘는 파일을 건너뛰었어요. 파일을 더 적게 골라 주세요.",
  "bots.warning.noteLimit":
    "일일 노트 512개 / 32 MiB 미리보기 한도를 넘는 파일을 건너뛰었어요. 파일을 더 적게 골라 주세요.",
  "bots.warning.historyLimit":
    "기록 파일 512개 / 64 MiB 미리보기 한도를 넘는 파일을 건너뛰었어요. 파일을 더 적게 골라 주세요.",
  "bots.warning.databaseLimit":
    "state.db 1개 / 64 MiB 미리보기 한도를 넘는 파일을 건너뛰었어요. 더 큰 데이터베이스는 노드나 데스크톱 앱에서 불러와 주세요.",
  "bots.warning.largeHistories":
    "10 MiB를 넘는 기록 파일 {count}개를 건너뛰었어요.",
  "bots.warning.largeDocuments":
    "128 KiB를 넘는 문서 {count}개를 건너뛰었어요.",
  "bots.warning.noMatch":
    "맞는 파일이 없어요. 에이전트 폴더, SOUL.md, MEMORY.md, SKILL.md, state.db 또는 JSON 채팅 파일을 골라 주세요.",
  "bots.warning.otherFiles": "다른 파일 {count}개를 건너뛰었어요.",
  "bots.warning.chatLimit":
    "채팅 1,024개 또는 메시지 100,000개 한도를 넘는 채팅을 건너뛰었어요. 파일을 더 적게 골라 주세요.",
  "bots.warning.emptySoul": "성격이 비어 있어 건너뛰었어요.",
  "bots.warning.emptyIdentity": "정체성 문서가 비어 있어 건너뛰었어요.",
  "bots.warning.emptyMemory": "기억이 비어 있어 건너뛰었어요.",
  "bots.warning.emptyNote": "노트가 비어 있어 건너뛰었어요.",
  "bots.warning.emptySkill": "스킬이 비어 있어 건너뛰었어요.",
  "bots.warning.journal":
    "{file} 파일이 함께 있어 건너뛰었어요. 온전한 SQLite 백업을 사용해 주세요.",
  "bots.warning.noJournal":
    "최근 메시지가 빠졌을 수 있어요. 온전한 SQLite 백업을 사용해 주세요.",
  "bots.warning.notText": "UTF-8 텍스트로 읽지 못했어요.",
  "bots.warning.binary": "바이너리 데이터라 건너뛰었어요.",
  "bots.warning.frontMatter":
    "스킬 앞부분의 정보(front matter)가 잘못되었거나 지원하지 않는 형식이에요.",
  "bots.warning.prompts":
    "SYSTEM_PROMPT나 NEXT_STEP_PROMPT에 문자열을 직접 지정한 파일만 읽을 수 있어요.",
  "bots.warning.duplicateSkill":
    "스킬 제목이 겹쳐요. 하나의 제목을 바꾸거나 하나만 골라 주세요.",
  "bots.warning.duplicateSoul": "성격이 둘 이상이에요. 하나만 골라 주세요.",
  "bots.warning.duplicateMemory": "기억이 둘 이상이에요. 하나만 골라 주세요.",
  "bots.warning.otherAgent":
    "채팅마다 출처 경로의 OpenClaw 에이전트를 확인해 주세요.",

  "bots.chat.skipped":
    "숨김, 시스템, 도구 기록과 지원하지 않는 기록을 건너뛰었어요.",
  "bots.chat.media":
    "지원하지 않거나 잘못된 미디어를 건너뛰었어요. 파일 안에 담긴 PNG, JPEG 이미지만 가져올 수 있어요.",
  "bots.chat.imageLimit":
    "메시지당 6개, 하나에 4 MiB, 합쳐서 8 MiB 한도를 넘는 이미지를 건너뛰었어요.",
  "bots.chat.blocks":
    "텍스트가 아닌 지원하지 않는 부분과 도구, 추론 내용을 건너뛰었어요.",
  "bots.chat.content": "잘못된 메시지 내용을 건너뛰었어요.",
  "bots.chat.emptyMessages": "비어 있거나 잘못된 메시지를 건너뛰었어요.",
  "bots.chat.longMessages": "텍스트가 1 MiB를 넘는 메시지를 건너뛰었어요.",
  "bots.chat.dates": "잘못된 날짜를 건너뛰었어요.",
  "bots.chat.shortened": "내보낼 때 이미 줄어든 메시지가 있어요.",
  "bots.chat.tooLarge": "10 MiB를 넘는 기록이라 건너뛰었어요.",
  "bots.chat.messageRecords": "잘못된 메시지 기록을 건너뛰었어요.",
  "bots.chat.replaced": "새 버전으로 바뀐 이전 메시지를 건너뛰었어요.",
  "bots.chat.historyRecords": "잘못된 기록 항목을 건너뛰었어요.",
  "bots.chat.sessionIds": "세션 ID가 잘못된 기록을 건너뛰었어요.",
  "bots.chat.json": "형식이 잘못된 JSON 기록을 건너뛰었어요.",
  "bots.chat.recordLimit":
    "항목이 100,000개를 넘는 기록이라 건너뛰었어요. 더 작은 내보내기 파일을 골라 주세요.",
  "bots.chat.emptySessions": "읽을 수 있는 메시지가 없는 세션을 건너뛰었어요.",
  "bots.chat.none": "지원하는 채팅 메시지가 없어요.",

  "bots.hermes.large":
    "64 MiB를 넘는 데이터베이스를 건너뛰었어요. 더 큰 데이터베이스는 노드나 데스크톱 앱에서 불러와 주세요.",
  "bots.hermes.slow":
    "데이터베이스를 읽는 데 너무 오래 걸렸어요. 채팅을 더 적게 내보내 주세요.",
  "bots.hermes.reader": "Hermes 기록을 읽는 기능을 열지 못했어요.",
  "bots.hermes.partial":
    "이 미리보기에 Hermes 채팅이 모두 들어 있지는 않아요. 빠진 채팅은 따로 내보내 주세요.",
  "bots.hermes.largeMessages":
    "미디어를 포함해 12 MiB를 넘는 메시지 데이터를 건너뛰었어요. 그 채팅은 따로 내보내 주세요.",
  "bots.hermes.hiddenMessages":
    "숨김, 대체됨, 시스템, 도구 메시지와 텍스트가 아닌 메시지를 건너뛰었어요.",
  "bots.hermes.position":
    "세션이나 위치가 올바르지 않은 메시지를 건너뛰었어요.",
  "bots.hermes.chatLimit": "최근에 쓴 채팅 512개만 보여요.",
  "bots.hermes.malformed": "형식이 잘못된 Hermes 메시지 데이터를 건너뛰었어요.",
  "bots.hermes.undated": "날짜가 없거나 잘못된 메시지는 날짜 없이 가져와요.",
  "bots.hermes.messageLimit":
    "메시지가 50,000개를 넘어요. 채팅을 더 적게 내보내 주세요.",
  "bots.hermes.sessions": "숨김, 도구 세션과 없는 세션을 건너뛰었어요.",
  "bots.hermes.none": "읽을 수 있는 Hermes 채팅이 없어요.",
  "bots.hermes.checkpoint":
    "체크포인트까지의 데이터만 보여요. 최근 메시지가 없으면 온전한 SQLite 백업을 사용해 주세요.",
  "bots.hermes.unreadable":
    "이 Hermes 데이터베이스를 읽지 못했어요. 온전한 SQLite 백업을 사용해 주세요.",

  "bots.look.crescent": "크루아상",
  "bots.look.waffle": "와플",
  "bots.look.triangle": "삼각형",
  "bots.look.twist": "꽈배기",
  "bots.look.round": "동그라미",
  "bots.look.heart": "하트",
  "bots.look.bite": "베어 문 와플",
  "bots.look.caramel": "캐러멜",
  "bots.look.berry": "베리",
  "bots.look.sky": "하늘",
  "bots.look.mint": "민트",
  "bots.look.lemon": "레몬",
  "bots.look.violet": "보라",
  "bots.look.coral": "코럴",
  "bots.look.graphite": "흑연",
  "bots.look.round-glasses": "둥근 안경",
  "bots.look.square-glasses": "네모 안경",
  "bots.look.sunglasses": "선글라스",
  "bots.look.heart-glasses": "하트 안경",
  "bots.look.eyepatch": "안대",
  "bots.look.chef-hat": "요리사 모자",
  "bots.look.beret": "베레모",
  "bots.look.beanie": "비니",
  "bots.look.cap": "야구 모자",
  "bots.look.crown": "왕관",
  "bots.look.headphones": "헤드폰",
  "bots.look.graduation-cap": "학사모",
  "bots.look.party-hat": "고깔모자",
  "bots.look.ribbon": "리본",
  "bots.look.flower": "꽃",
  "bots.look.bow-tie": "나비넥타이",
  "bots.look.necktie": "넥타이",
  "bots.look.scarf": "목도리",
  "bots.look.relaxed": "느긋함",
  "bots.look.lively": "활발함",
  "bots.look.meticulous": "꼼꼼함",
  "bots.look.shy": "수줍음",
  "bots.look.cool": "시크함",
  "bots.look.quirky": "엉뚱함",
  "bots.hidden.description":
    "목록 밖에서 이어지는 앱과 봇의 대화를 살펴보세요.",
  "bots.hidden.search": "제목, 봇, 메시지 검색",
  "bots.hidden.count": "숨긴 채팅 {count}",
  "bots.hidden.noMatches": "검색과 일치하는 숨긴 채팅이 없어요.",
  "bots.hidden.explanation":
    "숨겨도 대화와 검색은 계속돼요. 승인·질문·실패·리마인더는 받은 알림에 표시돼요. 직접 메시지를 보내면 목록에 돌아와요.",
  "bots.settings.description": "이 봇의 대화 방식과 연결, 권한을 관리해요.",
  "bots.settings.workspace": "나의 봇 · 개인 작업 공간",
} satisfies Area<"bots">;
