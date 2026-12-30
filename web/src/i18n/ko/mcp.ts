import type { Area } from "../messages";

export default {
  "mcp.title": "MCP 서버",
  "mcp.list": "서버",
  "mcp.server": "MCP 서버",
  "mcp.serverOf": "{name} 서버",
  "mcp.engine": "엔진",
  "mcp.empty": "아직 MCP 서버가 없어요.",
  "mcp.loading": "MCP 서버 불러오는 중…",
  "mcp.loadFailed": "MCP 서버를 불러오지 못했어요.",
  "mcp.refreshFailed": "MCP 서버를 새로고침하지 못했어요.",
  "mcp.checkConnection": "엔진 연결을 확인해 주세요.",
  "mcp.full":
    "서버 {max}개를 모두 쓰고 있어요. 더 추가하려면 하나를 제거해 주세요.",
  "mcp.nameTaken": "이름이 같은 서버가 이미 있어요.",
  "mcp.cancel": "취소",
  "mcp.keep": "유지",
  "mcp.save": "저장",
  "mcp.saving": "저장 중…",
  "mcp.saved": "저장했어요.",
  "mcp.moreActions": "더 보기",
  "mcp.remove": "제거",
  "mcp.remove.of": "{name} 제거",
  "mcp.remove.question": "{name} 서버를 제거할까요?",
  "mcp.remove.confirm": "서버 제거",
  "mcp.removing": "제거 중…",

  "mcp.sections": "연결 항목",
  "mcp.section.signIn": "로그인",
  "mcp.section.edit": "편집",

  "mcp.access.title": "봇 접근 권한",
  "mcp.access": "접근 권한",
  "mcp.access.of": "{name} 접근 권한",
  "mcp.access.button": "{users}, {name} 접근 권한",
  "mcp.access.all": "모두",
  "mcp.access.all.hint": "나중에 만드는 봇도 포함",
  "mcp.access.locked": "봇을 하나씩 고르려면 먼저 ‘모두’ 선택을 해제해 주세요.",
  "mcp.bots": "봇",
  "mcp.bots.of": "{name} 서버를 쓸 봇",
  "mcp.bots.empty": "아직 봇이 없어요.",
  "mcp.bots.all": "모든 봇",
  "mcp.bots.every": "모든 봇, 새로 만드는 봇 포함",
  "mcp.bots.none": "봇 없음",
  "mcp.bots.count": "봇 {count}개",

  "mcp.form.title": "MCP 서버 추가",
  "mcp.form.add": "서버 추가",
  "mcp.form.name": "서버 이름",
  "mcp.form.name.example": "문서 검색",
  "mcp.form.from": "연결 위치",
  "mcp.form.type": "연결 방식",
  "mcp.form.command": "명령",
  "mcp.form.args": "인수",
  "mcp.form.args.hint": "따옴표 없이 한 줄에 하나씩 적어 주세요.",
  "mcp.form.shell": "설정 → 노드에서 이 노드에 셸을 허용해 주세요.",
  "mcp.form.url": "엔드포인트 URL",
  "mcp.form.endsSignIn": "저장하면 이 서버에서 로그아웃돼요.",

  "mcp.invalid.name.empty": "이름을 입력해 주세요.",
  "mcp.invalid.name.long": "이름을 64바이트 이하로 줄여 주세요.",
  "mcp.invalid.url.empty": "서버의 엔드포인트 URL을 입력해 주세요.",
  "mcp.invalid.url.long": "URL을 1024바이트 이하로 줄여 주세요.",
  "mcp.invalid.url.partial":
    "https://mcp.example.com/mcp처럼 전체 URL을 입력해 주세요.",
  "mcp.invalid.url.protocol": "https:// URL을 입력해 주세요.",
  "mcp.invalid.url.user": "사용자 이름과 비밀번호는 빼 주세요.",
  "mcp.invalid.url.query": "쿼리(?…)는 빼 주세요.",
  "mcp.invalid.url.fragment": "프래그먼트(#…)는 빼 주세요.",
  "mcp.invalid.url.spaces": "공백은 빼 주세요.",
  "mcp.invalid.url.scheme": "http:// 또는 https://로 시작하는 URL이어야 해요.",
  "mcp.invalid.command.empty": "실행할 프로그램을 입력해 주세요.",
  "mcp.invalid.command.hidden": "줄바꿈, 탭, 숨은 문자는 빼 주세요.",
  "mcp.invalid.command.spaces": "끝의 공백은 빼 주세요.",
  "mcp.invalid.command.args":
    "여기에는 프로그램만 입력하고, 인수는 아래에 적어 주세요.",
  "mcp.invalid.command.name":
    "npx 같은 프로그램 이름이나 전체 경로를 입력해 주세요.",
  "mcp.invalid.args.many": "인수는 64개까지 쓸 수 있어요.",
  "mcp.invalid.args.hidden": "탭과 숨은 문자는 빼 주세요.",
  "mcp.invalid.args.long":
    "명령을 인수까지 합쳐 2048바이트 이하로 줄여 주세요.",
  "mcp.invalid.clientId": "영문, 숫자, 기호(ASCII)만 쓸 수 있어요.",
  "mcp.invalid.scopes":
    "권한 범위는 따옴표나 백슬래시 없이 공백으로 구분해 주세요.",

  "mcp.node.missing": "없어진 노드",
  "mcp.node.unknown": "찾을 수 없음",
  "mcp.node.unknown.text": "노드를 찾을 수 없어요.",
  "mcp.node.unapproved": "승인 안 됨",
  "mcp.node.unapproved.text":
    "아직 승인하지 않은 노드예요. 노드 설정에서 승인하고 MCP를 허용해 주세요.",
  "mcp.node.mcpNotAllowed": "MCP 허용 안 함",
  "mcp.node.mcpNotAllowed.text":
    "이 노드에는 MCP가 허용되어 있지 않아요. 노드 설정에서 허용해 주세요.",
  "mcp.node.offline": "오프라인",
  "mcp.node.offline.text": "노드가 오프라인이에요.",
  "mcp.node.mcpNotOffered": "MCP 제공 안 함",
  "mcp.node.mcpNotOffered.text":
    "이 노드는 MCP를 제공하지 않아요. 노드를 업데이트하거나 CROFFLE_NODE_SCOPES를 확인해 주세요.",
  "mcp.node.shellNotAllowed": "셸 허용 안 함",
  "mcp.node.shellNotAllowed.text":
    "이 노드에는 셸이 허용되어 있지 않아요. 노드 설정에서 허용해 주세요.",
  "mcp.node.shellNotOffered": "셸 제공 안 함",
  "mcp.node.shellNotOffered.text":
    "이 노드는 셸을 제공하지 않아요. CROFFLE_NODE_SCOPES를 확인해 주세요.",

  "mcp.failed.endpoint":
    "공개된 https:// URL이나 엔진의 CROFFLE_MCP_ENDPOINTS에 있는 URL을 입력해 주세요.",
  "mcp.failed.conflict": "그사이 다른 변경이 있었어요. 다시 시도해 주세요.",
  "mcp.failed.full":
    "엔진에 MCP 서버가 이미 32개 있어요. 먼저 하나를 제거해 주세요.",
  "mcp.failed.limited": "요청이 너무 많아요. 잠시 뒤 다시 시도해 주세요.",
  "mcp.failed.refused":
    "엔진이 변경을 받아들이지 않았어요. 다시 시도해 주세요.",
  "mcp.failed.forbidden": "이 기기에서는 더 이상 MCP 서버를 바꿀 수 없어요.",
  "mcp.failed.add": "서버를 추가하지 못했어요. 다시 시도해 주세요.",
  "mcp.failed.assign": "접근 권한을 저장하지 못했어요. 다시 시도해 주세요.",
  "mcp.failed.update": "서버를 저장하지 못했어요. 다시 시도해 주세요.",
  "mcp.failed.remove": "서버를 제거하지 못했어요. 다시 시도해 주세요.",
  "mcp.failed.nodeScopes":
    "이 노드에 MCP와 셸이 모두 필요해요. 노드 설정에서 허용해 주세요.",
  "mcp.failed.nodeCommand":
    "엔진이 이 명령을 받아들이지 않았어요. 비밀번호, 토큰, 키는 빼 주세요.",
  "mcp.failed.nodeServer":
    "엔진이 이 서버를 받아들이지 않았어요. 노드가 아직 연결되어 있는지 확인해 주세요.",

  "mcp.signIn.failed.browser":
    "웹 브라우저를 열지 못했어요. 다시 시도해 주세요.",
  "mcp.signIn.failed.unreachable":
    "서버의 로그인 페이지에 연결하지 못했어요. 로그인을 지원하지 않는 서버일 수도 있어요.",
  "mcp.signIn.failed.unavailable":
    "지금은 엔진이 처리하지 못했어요. 다시 시도해 주세요.",
  "mcp.signIn.failed.endpoints":
    "엔진의 CROFFLE_MCP_ENDPOINTS에 이 서버의 로그인 주소를 추가해 주세요.",
  "mcp.signIn.failed.refused":
    "로그인이 거부됐어요. 클라이언트 ID와 권한 범위를 확인하거나 비워 두세요.",
  "mcp.signIn.failed.changed": "다른 기기에서 서버가 바뀌었어요.",
  "mcp.signIn.failed.start": "로그인을 시작하지 못했어요. 다시 시도해 주세요.",
  "mcp.signIn.failed.cancel": "로그인을 취소하지 못했어요. 다시 시도해 주세요.",
  "mcp.signIn.failed.disconnect": "연결을 끊지 못했어요. 다시 시도해 주세요.",

  "mcp.signIn.off": "로그인을 쓸 수 없어요. 엔진의 암호화 키를 확인해 주세요.",
  "mcp.signIn.insecure":
    "로그인하려면 이 앱을 https:// 주소나 localhost에서 열어 주세요.",
  "mcp.signIn.inBrowser": "로그인하려면 웹 브라우저에서 Croffle을 열어 주세요.",
  "mcp.signIn.loading": "로그인 상태 불러오는 중…",
  "mcp.signIn.loadFailed": "로그인 상태를 불러오지 못했어요.",

  "mcp.signIn.row.running": "로그인 중…",
  "mcp.signIn.row.done": "로그인됨",
  "mcp.signIn.row.expired": "로그인이 만료됐어요. 다시 연결해 주세요.",
  "mcp.signIn.row.unfinished": "로그인을 마치지 못했어요",
  "mcp.signIn.state.app":
    "웹 브라우저에서 로그인을 마쳐 주세요. 이 앱은 열어 두세요.",
  "mcp.signIn.state.waiting": "로그인이 끝나기를 기다리고 있어요.",
  "mcp.signIn.state.page": "제공자 페이지에서 로그인을 마쳐 주세요.",
  "mcp.signIn.state.previous":
    "로그인을 마치지 못했어요. 이전 로그인을 계속 사용해요.",
  "mcp.signIn.state.unfinished":
    "로그인을 마치지 못했어요. 다시 시도해 주세요.",
  "mcp.signIn.state.done": "로그인되어 있어요.",
  "mcp.signIn.state.expired": "로그인이 만료됐어요. 다시 로그인해 주세요.",

  "mcp.signIn.start": "로그인 시작",
  "mcp.signIn.continue": "{host}에서 계속",
  "mcp.signIn.cancel": "로그인 취소",
  "mcp.signIn.restart": "다시 시작",
  "mcp.signIn.again": "다시 로그인",
  "mcp.signIn.disconnect": "연결 끊기",
  "mcp.signIn.disconnect.question": "{name} 서버의 연결을 끊을까요?",
  "mcp.signIn.advanced": "고급",
  "mcp.signIn.clientId": "클라이언트 ID(선택 사항)",
  "mcp.signIn.clientId.typed": "클라이언트 ID: {id}",
  "mcp.signIn.scopes": "권한 범위(선택 사항)",
  "mcp.signIn.scopes.hint": "공백으로 구분해요.",
  "mcp.signIn.scopes.typed": "권한 범위: {scopes}",
  "mcp.signIn.callback": "콜백 URL",
  "mcp.signIn.callback.hint":
    "직접 만든 클라이언트 ID를 쓰면 제공자에서 이 URL을 허용해 주세요.",
  "mcp.signIn.callback.anyPort":
    "직접 만든 클라이언트 ID를 쓰면 제공자에서 이 URL을 포트에 상관없이 허용해 주세요.",

  "mcp.note.added": "추가했어요: {name}",
  "mcp.note.saved": "저장했어요: {name}",
  "mcp.note.removed": "제거했어요: {name}",
  "mcp.note.signInApp": "웹 브라우저에서 {name} 서버에 로그인해 주세요.",
  "mcp.note.signInPage": "{host}에서 계속해 {name} 서버에 로그인해 주세요.",
  "mcp.note.canceled": "{name} 서버 로그인을 취소했어요.",
  "mcp.note.disconnected": "{name} 서버의 연결을 끊었어요.",
} satisfies Area<"mcp">;
