import type { Area } from "../messages";

export default {
  "connection.takenBack": "엔진이 확인하기 전에 이 채팅의 메시지를 되돌렸어요.",
  "connection.badToken":
    "연결 링크가 잘못됐거나 만료됐어요. 새 링크를 받아 주세요.",
  "connection.pairLimited":
    "연결을 너무 많이 시도했어요. 1분 뒤에 다시 시도해 주세요.",
  "connection.pairUnavailable":
    "서버에서 이 링크를 확인하지 못했어요. 잠시 뒤에 다시 시도해 주세요.",
  "connection.saveFailed":
    "기기 키를 저장하지 못했어요. 키 저장소를 고친 뒤 다시 연결해 주세요.",
  "connection.storeFailed":
    "기기 키 저장소를 읽지 못했어요. 잠금을 풀고 다시 시도해 주세요.",
  "connection.androidStoreFailed":
    "기기 키를 읽지 못했어요. 기기 잠금을 풀고 Croffle을 다시 열어 주세요.",
  "connection.keychainFailed":
    "키체인을 읽지 못했어요. 잠금을 풀고 다시 시도해 주세요.",
  "connection.computerFailed":
    "저장된 기기 키를 읽지 못했어요. 앱을 다시 열어 주세요.",
  "connection.storeUnsupported":
    "쓸 수 있는 키 저장소가 없어요. 브라우저나 데스크톱 앱에서 링크를 열어 주세요.",
  "connection.clearFailed":
    "저장된 기기 키를 지우지 못했어요. 앱을 닫고 다시 시도해 주세요.",
  "connection.unauthorized":
    "이 기기는 이제 연결되어 있지 않아요. 다시 연결해 주세요.",
  "connection.unreachable": "엔진에 연결할 수 없어요. 다시 시도하는 중…",
  "connection.unanswered": "엔진이 응답하지 않았어요. 다시 시도하는 중…",
  "connection.requestFailed":
    "엔진에 연결할 수 없어요. 연결을 확인하고 다시 시도해 주세요.",
  "connection.notConnected":
    "엔진에 연결되어 있지 않아요. 온라인이 되면 다시 시도해 주세요.",
  "connection.unconfirmed": "엔진에서 확인하기 전에 연결이 끊겼어요.",
  "connection.attachmentsNotSent": "첨부 파일을 보내지 못했어요.",
  "connection.forbidden": "이 기기에는 권한이 없는 작업이에요.",
  "connection.conflict": "다른 기기에서 이미 처리했어요.",
  "connection.limited": "요청이 너무 많아요. 잠시 뒤에 다시 시도해 주세요.",
  "connection.invalid":
    "엔진이 요청을 거부했어요. 내용을 확인하고 다시 시도해 주세요.",
  "connection.unavailable":
    "엔진이 요청을 끝내지 못했어요. 다시 시도해 주세요.",
  "connection.stranded":
    "연결을 되돌리지 못했어요. 연결된 기기에서, 접속한 적이 없는 기기를 연결 해제해 주세요.",
  "connection.nodeName": "이름은 제어 문자 없이 1~{max}자로 써 주세요.",
  "connection.botSignedOut":
    "봇을 만들지 못했어요. AI 계정이 로그아웃됐어요. 로그인하거나 다른 계정을 골라 주세요.",
  "connection.botModel":
    "봇을 만들지 못했어요. AI 계정이나 모델이 없어졌어요. 다시 골라 주세요.",
  "connection.importRefused":
    "엔진이 가져오기를 거부했어요. 인증 정보나 긴 메시지가 든 항목의 선택을 해제해 주세요.",
  "connection.importTooLarge":
    "가져올 내용이 32 MiB를 넘어요. 큰 채팅이나 노트의 선택을 해제해 주세요.",
  "connection.importTextTooLarge":
    "가져올 내용이 1 MiB를 넘어요. 글을 줄이거나 스킬을 더 적게 골라 주세요.",
  "connection.importUnsupported":
    "이 엔진에서는 봇을 가져올 수 없어요. 업데이트한 뒤 다시 시도해 주세요.",
  "connection.importUnconfirmed":
    "가져왔는지 확인하지 못했어요. 다시 시도하기 전에 봇 목록을 확인해 주세요.",
  "connection.notALink": "연결 링크나 64자 토큰을 붙여넣어 주세요.",
  "connection.otherEngine":
    "다른 엔진 주소의 링크예요. 그 주소에서 열어 주세요.",
  "connection.noToken": "올바른 연결 토큰이 없는 링크예요.",
} satisfies Area<"connection">;
