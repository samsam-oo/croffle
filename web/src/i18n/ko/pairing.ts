import type { Area } from "../messages";

export default {
  "pairing.cancel": "취소",
  "pairing.join.title": "계정 만들기",
  "pairing.join.name": "표시 이름",
  "pairing.join.nameInvalid":
    "표시 이름은 제어 문자 없이 80바이트까지 쓸 수 있어요.",
  "pairing.join.username": "사용자 이름",
  "pairing.join.usernameExample": "@username",
  "pairing.join.usernameHint": "영문자(a~z), 숫자, 밑줄로 3~32자",
  "pairing.join.creating": "계정 만드는 중…",
  "pairing.join.create": "계정 만들기",
  "pairing.join.taken":
    "이미 쓰고 있는 사용자 이름이에요. 다른 이름을 골라 주세요.",
  "pairing.join.profile":
    "표시 이름과 사용자 이름을 확인하고 다시 시도해 주세요.",
  "pairing.join.limited":
    "연결을 너무 많이 시도했어요. 1분 뒤에 다시 시도해 주세요.",
  "pairing.join.unavailable":
    "계정이 만들어졌는지 확인하지 못했어요. 연결을 확인하고 다시 시도해 주세요.",
  "pairing.join.setup":
    "서버 운영자에게 멤버 계정을 켜 달라고 한 뒤 다시 시도해 주세요.",
  "pairing.opening.label": "링크 여는 중",
  "pairing.opening": "링크 여는 중…",
  "pairing.openFailed": "링크를 열지 못했어요",
  "pairing.notPaired": "연결되지 않은 기기예요",
  "pairing.enterLink": "연결 링크 입력",
  "pairing.openingSetup": "서버 설정 여는 중",
  "pairing.server": "서버",
  "pairing.server.current": "현재 서버",
  "pairing.server.change": "서버 변경…",
  "pairing.title": "Croffle 로그인",
  "pairing.appWaits": "앱에서 내 봇 하나에 연결하려고 해요.",
  "pairing.choose": "로그인한 기기에서 {path} 메뉴를 선택해 주세요.",
  "pairing.choose.path": "설정 → 기기 → 다른 기기 연결",
  "pairing.pasteLink": "링크 붙여넣기",
  "pairing.setup": "서버 설정",
  "pairing.setup.run": "엔진이 있는 컴퓨터에서 실행해 주세요.",
  "pairing.setup.address":
    "{placeholder} 자리에 여기 보이는 서버 주소를 넣어 주세요.",
  "pairing.setup.paste": "그다음 출력된 링크를 위에 붙여넣어 주세요.",
  "pairing.setup.open": "그다음 출력된 링크를 이 브라우저에서 열어 주세요.",
  "pairing.form.link": "연결 링크 또는 토큰",
  "pairing.form.missing": "먼저 연결 링크나 토큰을 붙여넣어 주세요.",
  "pairing.pair": "기기 연결",
  "pairing.scan": "QR 코드 스캔",
  "pairing.scan.photo": "QR 코드 사진",
  "pairing.scan.usePhoto": "사진 사용",
  "pairing.scan.reading": "사진 읽는 중…",
  "pairing.scan.camera": "카메라 미리보기",
  "pairing.scan.confirm": "이 기기를 연결할까요?",
  "pairing.scan.unreadable":
    "QR 코드를 읽지 못했어요. 더 선명한 사진을 쓰거나 링크를 붙여넣어 주세요.",
  "pairing.scan.wrongCode":
    "연결 코드가 아니에요. ‘다른 기기 연결’에 나오는 코드를 스캔해 주세요.",
  "pairing.scan.otherServer": "다른 서버의 코드예요.",
  "pairing.scan.denied":
    "카메라 접근 권한이 없어요. 권한을 허용하거나, 사진을 쓰거나, 링크를 붙여넣어 주세요.",
  "pairing.scan.unavailable":
    "카메라를 쓸 수 없어요. 사진을 쓰거나 링크를 붙여넣어 주세요.",
  "pairing.scan.expired":
    "만료된 코드예요. ‘다른 기기 연결’에서 새 코드를 받아 주세요.",
  "pairing.ended.suspended": "계정이 정지됐어요",
  "pairing.ended.replaced": "연결이 바뀌었어요",
  "pairing.ended.suspended.hint":
    "관리자에게 접근 권한 복원을 요청한 뒤 새로고침해 주세요.",
  "pairing.ended.replaced.hint":
    "새로고침해서 지금 연결을 쓰거나 다시 연결해 주세요.",
  "pairing.ended.link": "연결 링크",
  "pairing.ended.question": "방금 연 링크로 다시 연결할까요?",
  "pairing.ended.ignore": "무시",
  "pairing.ended.again": "다시 연결",
  "pairing.ended.reload": "새로고침",
} satisfies Area<"pairing">;
